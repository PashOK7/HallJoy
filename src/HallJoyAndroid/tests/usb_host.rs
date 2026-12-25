//! No host USB devices. The live test needs the isolated dummy_hcd guest
//! mounted by tools/linux_device_guest.sh and is ignored on developer systems.
#[path = "../src/usb.rs"]
mod usb;
#[cfg(target_os = "linux")]
#[path = "../src/usb_io.rs"]
mod usb_io;

#[cfg(target_os = "linux")]
#[test]
#[ignore = "only in the disposable HallJoy K4 USB gadget guest"]
fn android_usb_host_k4() -> std::io::Result<()> {
    use std::{
        fs,
        io::{self, Read, Write},
        thread,
        time::{Duration, Instant},
    };
    use usb_io::{Pipe, configuration};
    assert_eq!(
        std::env::var("HALLJOY_VIRTUAL_USB_TEST").as_deref(),
        Ok("1")
    );
    let root = std::path::Path::new("/sys/kernel/config/usb_gadget/halljoy");
    assert!(
        fs::read_to_string(root.join("UDC"))?
            .trim()
            .starts_with("dummy_udc.")
    );
    assert_eq!(
        fs::read_to_string(root.join("strings/0x409/product"))?.trim(),
        "HallJoy-test-K4"
    );
    let open = || {
        fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open("/tmp/approved-usb")
    };
    use std::os::unix::fs::OpenOptionsExt;
    let mut device = fs::OpenOptions::new()
        .custom_flags(libc::O_NONBLOCK)
        .read(true)
        .write(true)
        .open("/dev/hidg1")?;
    let mut file = open()?;
    let mut data = [0u8; 4096];
    let length = file.read(&mut data)?;
    let selection = configuration(&file)?;
    let d =
        usb::Device::from_raw(&data[..length], selection, (0x3434, 0x0e40)).expect("configuration");
    assert_eq!(d.revision, 0x1212);
    let primary = fs::canonicalize("/sys/class/hidraw/hidraw0/device")?;
    let descriptor = Pipe::probe(file, &d, 1)?;
    assert_eq!(descriptor, fs::read("/qa/desc1")?);
    assert_eq!(
        primary,
        fs::canonicalize("/sys/class/hidraw/hidraw0/device")?
    );
    let mut stale = descriptor.clone();
    stale[0] ^= 1;
    assert!(Pipe::open(open()?, &d, 1, &stale, true, 32).is_err());
    println!("descriptor verified and stale descriptor rejected");
    let reader = Pipe::open(open()?, &d, 1, &descriptor, false, 32)?;
    assert_eq!(
        reader.write(&[0, 0x7e]).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    assert!(reader.set(2, &[0, 0x7e]).is_err());
    assert!(reader.get_feature(&mut [0; 65]).is_err());
    assert!(!reader.ready(1)?);
    drop(reader);
    println!("read-only write guard and idle read verified");
    let pipe = Pipe::open(open()?, &d, 1, &descriptor, true, 32)?;
    assert!(Pipe::open(open()?, &d, 1, &descriptor, true, 32).is_err());
    let mut message = [0u8; 33];
    message[1..4].copy_from_slice(&[0x7e, 0x01, 0x42]);
    assert_eq!(pipe.write(&message)?, 33);
    let mut packet = [0u8; 32];
    let until = Instant::now() + Duration::from_secs(3);
    loop {
        match device.read(&mut packet) {
            Ok(32) => break,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < until => {
                thread::sleep(Duration::from_millis(1))
            }
            other => panic!("USB gadget output {other:?}"),
        }
    }
    assert_eq!(&packet, &message[1..]);
    println!("exclusive writer and output verified");
    let writer = thread::spawn(move || {
        let until = Instant::now() + Duration::from_secs(5);
        for i in 0..48u8 {
            packet[2] = i;
            loop {
                match device.write(&packet) {
                    Ok(32) => break,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < until => {
                        thread::sleep(Duration::from_millis(1))
                    }
                    other => panic!("USB gadget packet {i}: {other:?}"),
                }
            }
        }
        device
    });
    for j in 0..48u8 {
        assert!(pipe.ready(1000)?, "missing report {j}");
        assert!(pipe.ready(0)?);
        assert_eq!(pipe.read(&mut data)?, 32);
        assert_eq!(data[..3], [0x7e, 1, j]);
    }
    let _device = writer.join().unwrap();
    println!("48 inputs in order");
    assert!(pipe.read(&mut data).is_err());
    assert_eq!(
        primary,
        fs::canonicalize("/sys/class/hidraw/hidraw0/device")?
    );
    fs::write("/tmp/disconnect", b"unplug")?;
    let until = Instant::now() + Duration::from_secs(3);
    while pipe.ready(20).is_ok() {
        assert!(Instant::now() < until, "missing removal");
        thread::sleep(Duration::from_millis(2));
    }
    assert!(pipe.write(&message).is_err());
    drop(pipe);
    Ok(())
}
