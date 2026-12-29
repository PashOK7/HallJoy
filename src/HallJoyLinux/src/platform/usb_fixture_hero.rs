//! End-to-end test for the fixed-range scanner using only the Linux dummy UDC.
//! The process that exercises the real engine runs without root privileges.
use super::super::{Engine, Frame, GamepadProfile, Source, diagnostics};
use std::{
    fs,
    io::{self, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
    thread,
    time::{Duration, Instant},
};

fn write_reply(device: &mut fs::File, mut packet: [u8; 64]) -> io::Result<()> {
    packet[63] = 255u8.wrapping_sub(packet[..63].iter().copied().fold(0, u8::wrapping_add));
    let end = Instant::now() + Duration::from_secs(2);
    loop {
        match device.write(&packet) {
            Ok(64) => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < end => {
                thread::sleep(Duration::from_millis(1))
            }
            other => panic!("HERO device write: {other:?}"),
        }
    }
}

#[test]
#[ignore = "requires the isolated dummy_hcd guest and virtual HERO scanner"]
fn usb_fixture_hero84_saved_adc_in_regular_log() -> io::Result<()> {
    assert_eq!(
        std::env::var("HALLJOY_VIRTUAL_USB_TEST").as_deref(),
        Ok("1")
    );
    let root = Path::new("/sys/kernel/config/usb_gadget/halljoy");
    assert!(
        fs::read_to_string(root.join("UDC"))?
            .trim()
            .starts_with("dummy_udc.")
    );
    assert_eq!(
        fs::read_to_string(root.join("strings/0x409/product"))?.trim(),
        "HallJoy-test-HERO84"
    );
    let mut device = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open("/dev/hidg1")?;
    let settings = b"[Main]\nVirtualGamepads=1\nVirtualGamepadsEnabled=1\n\
        [Input]\nDeadzoneLow=0\nDeadzoneHigh=1000\nCp1X=0\nCp1Y=0\nCp2X=1000\nCp2Y=1000\n\
        [Pad1_Axes]\nLX_Plus=4\n[Pad1_Triggers]\nRT=7";
    let profile = GamepadProfile::from_ini(settings, None).map_err(io::Error::other)?;
    let engine = Engine::start(Source::Auto, profile)?;
    let folder = Path::new("/tmp/hero-report");
    fs::create_dir(folder)?;
    let mut log = diagnostics::Log::new(folder, false, engine.evidence.clone())?;
    let mut sensors = std::collections::BTreeSet::new();
    let mut assigned = std::collections::BTreeSet::new();
    let end = Instant::now() + Duration::from_secs(15);
    let mut stale = false;
    let mut phase = 0;
    let mut moved = 0;
    let mut surveyed = std::collections::BTreeSet::new();
    let mut seen = [false; 2];
    let mut pad = None;
    // Replay a missing ADC during a hold, change just one key, then unplug
    // while both are down. One unbound neighbour has no saved range.
    let samples: [(u16, u16, i16, i32); 6] = [
        (9960, 10000, 0, 0),
        (0x8000 | 7500, 5000, 16384, 255),
        (0x8000, 5000, 16384, 255),
        (5000, 7500, 32767, 128),
        (10000, 10000, 0, 0),
        (7500, 5000, 16384, 255),
    ];
    loop {
        let state = engine.snapshot()?;
        assert!(
            Instant::now() < end,
            "HERO stage {phase}, scans {moved}, sensors {}: {:?} {:?}",
            sensors.len(),
            state.notice,
            state.frames[0]
        );
        if pad.is_none() {
            pad = evdev::enumerate()
                .find(|(_, d)| d.name() == Some("HallJoy Virtual Gamepad"))
                .map(|(_, d)| d);
        }
        let mut req = [0; 64];
        match device.read(&mut req) {
            Ok(64) => {}
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(1));
                continue;
            }
            other => panic!("HERO device read: {other:?}"),
        }
        // The next query means that the driver already processed the
        // preceding sensor group, including the ignored ADC.
        if req[1..3] == [0x94, 2]
            && seen == [true, true]
            && moved > 0
            && surveyed.len() == sensors.len()
            && let Some(gamepad) = &pad
        {
            let current = engine.snapshot()?;
            let axes = gamepad.get_abs_state()?;
            let (_, _, x, rt) = samples[phase];
            let logical = &current.frames[0];
            assert_eq!(current.layout, Some("Aula HERO84 HE ANSI"));
            assert_eq!(current.depths.as_ref().unwrap()[26], 0.);
            assert_eq!(
                (logical.axes[0], logical.triggers[1]),
                (x, rt as u8),
                "phase {phase}"
            );
            assert_eq!(
                (axes[0].value, axes[5].value),
                (i32::from(x), rt),
                "phase {phase}"
            );
            phase += 1;
            if phase == samples.len() {
                break;
            }
            seen = [false; 2];
        }
        assert_eq!(req[0], 9);
        assert_eq!(req.iter().copied().fold(0, u8::wrapping_add), 255);
        assert_eq!(req[3..6], [0, 1, 0]);
        let mut reply = [0; 64];
        reply[..6].copy_from_slice(&req[..6]);
        if req[1..3] == [0x82, 1] {
            assert_eq!(req[6], 6);
            reply[6] = 6;
            reply[7..13].copy_from_slice(&[0x11, 0, 0, 0, 0, 5]);
        } else {
            assert!(req[6] > 0 && req[6] <= 18 && req[6] % 2 == 0);
            let count = usize::from(req[6] / 2);
            reply[6] = (6 * count) as u8;
            for (pair, out) in req[7..]
                .chunks_exact(2)
                .take(count)
                .zip(reply[7..].chunks_exact_mut(6))
            {
                let slot = pair[1];
                assert_eq!(pair[0], 0);
                out[..2].copy_from_slice(pair);
                match (req[1], req[2]) {
                    (0x83, 0) => {
                        assert!(assigned.insert(slot));
                        out[5] = match slot {
                            43 => 4,
                            45 => 7,
                            30 => 26,
                            _ => 0,
                        };
                    }
                    (0x94, 5) => {
                        assert!(sensors.insert(slot));
                        if slot != 30 {
                            out[2..4].copy_from_slice(&10000u16.to_be_bytes());
                            out[4..6].copy_from_slice(&5000u16.to_be_bytes());
                        }
                    }
                    (0x94, 2) => {
                        assert!(sensors.contains(&slot));
                        surveyed.insert(slot);
                        let adc = match slot {
                            43 => {
                                seen[0] = true;
                                samples[phase].0
                            }
                            45 => {
                                seen[1] = true;
                                samples[phase].1
                            }
                            30 => 5100,
                            _ => 10000,
                        };
                        out[2..4].copy_from_slice(&adc.to_be_bytes());
                        // A second raw channel must never replace calibrated travel.
                        out[4..6].copy_from_slice(&3141u16.to_be_bytes());
                    }
                    _ => panic!("unexpected command pair {:02x?}", &req[1..3]),
                }
            }
            if req[1..3] == [0x94, 2] {
                moved += 1;
                if !stale {
                    let mut wrong = reply;
                    wrong[8] = 250;
                    wrong[9..11].copy_from_slice(&5555u16.to_be_bytes());
                    write_reply(&mut device, wrong)?;
                    stale = true;
                }
            }
        }
        write_reply(&mut device, reply)?;
    }
    assert!(stale);
    assert_eq!(assigned, sensors);
    assert_eq!(sensors.len(), 84);
    fs::File::create_new("/tmp/disconnect")?;
    let deadline = Instant::now() + Duration::from_secs(6);
    while engine.snapshot()?.depths.is_some() {
        assert!(Instant::now() < deadline, "HERO active after unplug");
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(engine.snapshot()?.frames[0], Frame::default());
    let axes = pad.unwrap().get_abs_state()?;
    assert_eq!((axes[0].value, axes[5].value), (0, 0));
    engine.flush_pad_trace();
    log.update(diagnostics::Status::default(), crate::platform::diagnostics::LogAction::Open)?;
    drop(log);
    let text = fs::read_to_string(folder.join("HallJoy.log"))?;
    assert!(
        text.contains("hero84_travel_trace=1") && text.contains("privacy=hero84_sensor_positions_")
    );
    assert!(
        !text.contains("HJ-TEST")
            && !text.contains("raw_adc=5555 ")
            && !text.contains("raw_adc=3141 ")
    );
    for row in [
        "position=43 raw_adc=9960 saved_released=10000 saved_bottom=5000 depth=0 published=1 scanner_lock=0",
        "position=43 raw_adc=7500 saved_released=10000 saved_bottom=5000 depth=0.5 published=1 scanner_lock=1",
        "position=43 raw_adc=0 saved_released=10000 saved_bottom=5000 depth=0 published=0 scanner_lock=1",
        "position=43 raw_adc=5000 saved_released=10000 saved_bottom=5000 depth=1 published=1 scanner_lock=0",
        "position=45 raw_adc=7500 saved_released=10000 saved_bottom=5000 depth=0.5 published=1 scanner_lock=0",
        "position=30 raw_adc=5100 saved_released=0 saved_bottom=0 depth=0 published=1 scanner_lock=0",
    ] {
        assert!(text.contains(row), "missing {row}");
    }
    println!("\nGUEST_HERO_LOG_CHECK=PASS");
    Ok(())
}
