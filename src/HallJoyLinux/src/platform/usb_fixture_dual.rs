//! Exercise the real Linux binary, including the subprocess that restores
//! typing. The emulated keyboard and gamepad live entirely in the QEMU guest.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::{fs::OpenOptionsExt, process::ExitStatusExt},
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const LIMIT: Duration = Duration::from_secs(8);
const PAUSE: Duration = Duration::from_millis(5);

struct Session(Child);

impl Drop for Session {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn next_packet(control: &mut File) -> io::Result<[u8; 64]> {
    let deadline = Instant::now() + LIMIT;
    let mut packet = [0; 64];
    loop {
        match control.read(&mut packet) {
            Ok(64) => break,
            Ok(n) => panic!("short control report: {n}"),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                assert!(
                    Instant::now() < deadline,
                    "timed out waiting for a control report"
                );
                thread::sleep(PAUSE);
            }
            Err(e) => return Err(e),
        }
    }
    assert_eq!(packet[0], 6);
    let sum = packet[1..5]
        .iter()
        .chain(&packet[7..])
        .map(|b| u16::from(*b))
        .sum::<u16>();
    assert_eq!(u16::from_le_bytes([packet[5], packet[6]]), sum);
    Ok(packet)
}

fn acknowledge(control: &mut File, mut packet: [u8; 64]) -> io::Result<()> {
    packet[7] = 0x55;
    control.write_all(&packet)
}

fn activate(control: &mut File) -> io::Result<()> {
    // Reply in the keyboard's native 56-byte chunks. Slot 3 maps to HID 7.
    let mut info = next_packet(control)?;
    assert_eq!(&info[1..5], &[0x12, 0, 0, 56]);
    info[12] = 68;
    acknowledge(control, info)?;
    let mapping: Vec<u8> = (4..72).flat_map(|hid| [0x10, 0, hid]).collect();
    for (index, bytes) in mapping.chunks(56).enumerate() {
        let mut read = next_packet(control)?;
        assert_eq!(
            &read[1..5],
            &[0x16, (index * 56) as u8, 0, bytes.len() as u8]
        );
        read[8..8 + bytes.len()].copy_from_slice(bytes);
        acknowledge(control, read)?;
    }
    let enter = next_packet(control)?;
    assert_eq!(&enter[1..9], &[0x36, 0, 0, 1, 0x38, 0, 0, 1]);
    acknowledge(control, enter)
}

fn depth(stream: &mut File, gamepad: &evdev::Device, raw: u16) -> io::Result<()> {
    stream.write_all(&[7, 3, 0x40 | (raw & 63) as u8])?;
    stream.write_all(&[7, 3, 0x40 | (raw >> 6) as u8])?;
    let expected = (f32::from(raw) * 32767.0 / 3250.0).round() as i32;
    let deadline = Instant::now() + LIMIT;
    loop {
        let x = gamepad.get_abs_state()?[evdev::AbsoluteAxisCode::ABS_X.0 as usize].value;
        if x.abs_diff(expected) <= 1 {
            return Ok(());
        }
        assert!(
            Instant::now() < deadline,
            "expected axis {expected}, got {x}"
        );
        thread::sleep(PAUSE);
    }
}

#[test]
#[ignore = "isolated dummy_hcd guest only"]
fn usb_fixture_mad68dual_executable_restores_typing_after_unexpected_exit() -> io::Result<()> {
    assert_eq!(
        std::env::var("HALLJOY_VIRTUAL_USB_TEST").as_deref(),
        Ok("1")
    );
    assert!(
        fs::read_to_string("/proc/cmdline")?
            .split_whitespace()
            .any(|v| v == "halljoy-dummy")
    );
    let root = Path::new("/sys/kernel/config/usb_gadget/halljoy");
    assert!(
        fs::read_to_string(root.join("UDC"))?
            .trim()
            .starts_with("dummy_udc.")
    );
    assert_eq!(
        fs::read_to_string(root.join("strings/0x409/product"))?.trim(),
        "HallJoy-test-MAD68Dual"
    );
    let mut control = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open("/dev/hidg1")?;
    let mut stream = OpenOptions::new().write(true).open("/dev/hidg2")?;
    let mut profile = File::create_new("/tmp/dual.ini")?;
    profile.write_all(
        b"\
[Main]\nVirtualGamepads=1\nVirtualGamepadsEnabled=1\n\
[Input]\nDeadzoneLow=0\nDeadzoneHigh=1000\nCp1X=0\nCp1Y=0\nCp2X=1000\nCp2Y=1000\n\
[Pad1_Axes]\nLX_Plus=7\n",
    )?;
    drop(profile);
    for orderly in [true, false] {
        let mut app = Session(
            Command::new("/qa/halljoy-linux")
                .env("LD_LIBRARY_PATH", "/qa/glibc")
                .args(["--headless", "--profile", "/tmp/dual.ini"])
                .stdin(Stdio::null())
                .spawn()?,
        );
        activate(&mut control)?;
        let deadline = Instant::now() + LIMIT;
        let pad = loop {
            if let Some((_, device)) =
                evdev::enumerate().find(|(_, d)| d.name() == Some("HallJoy Virtual Gamepad"))
            {
                break device;
            }
            assert!(Instant::now() < deadline, "missing uinput gamepad");
            thread::sleep(PAUSE);
        };
        for raw in [0, 1253, 3250, 0, 720] {
            depth(&mut stream, &pad, raw)?;
        }
        drop(pad);
        if orderly {
            // SAFETY: this PID belongs to the unreaped child we just spawned.
            assert_eq!(unsafe { libc::kill(app.0.id() as i32, libc::SIGTERM) }, 0);
        } else {
            app.0.kill()?;
        }
        let restore = next_packet(&mut control)?;
        assert_eq!(&restore[..9], &[6, 0x36, 0, 0, 1, 0x37, 0, 0, 0]);
        assert!(restore[9..].iter().all(|v| *v == 0));
        if orderly {
            acknowledge(&mut control, restore)?;
        }
        let deadline = Instant::now() + LIMIT;
        let status = loop {
            if let Some(status) = app.0.try_wait()? {
                break status;
            }
            assert!(Instant::now() < deadline, "app failed to exit");
            thread::sleep(PAUSE);
        };
        if orderly {
            assert!(status.success(), "{status}");
        } else {
            assert_eq!(status.signal(), Some(libc::SIGKILL));
        }
        // The child's guard must not issue a second restore after a clean ACK.
        thread::sleep(Duration::from_millis(100));
        assert_eq!(
            control.read(&mut [0; 64]).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
    }
    File::create_new("/tmp/disconnect")?;
    println!("\nGUEST_TYPING_RECOVERY=PASS orderly=1 killed=1");
    Ok(())
}
