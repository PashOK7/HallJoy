//! Opt-in end-to-end fixture. Runs only on the dummy USB controller in a
//! disposable Linux guest. No real keyboard or external USB host is involved.
#[path = "usb_fixture_hero.rs"]
mod hero;
#[path = "usb_fixture_dual.rs"]
mod dual;

use super::{Engine, Frame, GamepadProfile, Source};
use std::{
    fs, io::{self, Write},
    path::Path,
    thread, time::{Duration, Instant},
};

// A test-only third HID interface on the same USB device. It is not
// assumed to be present on a real CritHit keyboard.
fn combined_relay(engine: &mut Engine, settings: &[u8]) -> io::Result<()> {
    use super::{MouseSettings, filter};
    use evdev::{KeyCode as Key, RelativeAxisCode as Rel};
    use halljoy_mapping::{gamepad_profile::ProfileDocument, mouse_preview::FIRST_HID, remap_index::ActionIndex};
    let mut gadget = fs::OpenOptions::new().write(true).open("/dev/hidg2")?;
    let deadline = || Instant::now() + Duration::from_secs(8);
    let until = deadline();
    let source = loop {
        if let Some((_, d)) = evdev::enumerate().find(|(_, d)|
            filter::pointer_node(d) && !filter::own_pointer(d)
            && d.supported_keys().is_some_and(|k| k.contains(Key::KEY_A))
            && d.input_id().vendor() == 0x19f5)
        { break d; }
        assert!(Instant::now() < until, "missing composite HID node");
        thread::sleep(Duration::from_millis(20));
    };
    let physical = filter::Physical::for_device(&source)?;
    let mut doc = ProfileDocument::parse(settings).unwrap();
    doc.set("Input", "BlockBoundKeys", 1);
    let policy = |doc: &ProfileDocument| {
        let config = doc.configurations().unwrap().into_iter().next().unwrap();
        filter::Plan::from_profile(doc, &[ActionIndex::new(&config)], None, [true;3])
    };
    // First, check keyboard-only filtering with both mouse tools off.
    engine.set_mouse_settings(MouseSettings { visible: false, ..Default::default() })?;
    engine.set_filter(policy(&doc), false)?;
    let until = deadline();
    let mut sink = loop {
        if physical.snapshot().is_some()
            && let Some((_, d)) = evdev::enumerate().find(|(_, d)| filter::own_pointer(d))
        { break d; }
        assert!(Instant::now() < until, "no combined relay: {:?}", engine.snapshot()?.notice);
        thread::sleep(Duration::from_millis(20));
    };
    sink.set_nonblocking(true)?;
    let mut emit = |down: bool| -> io::Result<()> {
        let mut bytes = [0;12];
        if down {
            bytes[2] = 4;
            bytes[3] = 5;
            bytes[8] = 3;
            bytes[9] = 9;
        }
        assert_eq!(gadget.write(&bytes)?, bytes.len());
        Ok(())
    };
    for pointer in [false, true] {
        if pointer {
            doc.set("Input","BlockBoundMouseButtons", 1);
            doc.drop_binding(0, 11, 0, FIRST_HID + 1, false, false).unwrap();
            let with_mouse = GamepadProfile::from_ini(&doc.bundle().unwrap(),None).unwrap();
            engine.replace_profile(with_mouse, true)?;
            let p = policy(&doc);
            assert_eq!(filter::first_slot_mouse(&p), 2);
            engine.set_filter(p, false)?;
            // Cross a real focus boundary and wait for the physical grab
            // before sending a report. A stale copy must not eat the release.
            engine.set_filter(p, true)?;
            let until = deadline();
            while physical.snapshot().is_some() {
                assert!(Instant::now() < until, "focus did not release composite grab");
                thread::sleep(Duration::from_millis(10));
            }
            engine.set_filter(p, false)?;
            let until = deadline();
            while physical.snapshot().is_none() {
                assert!(Instant::now() < until, "could not rearm the composite grab");
                thread::sleep(Duration::from_millis(10));
            }
        }
        for down in [true, false] {
            emit(down)?;
            let until = deadline();
            let mut dx = 0;
            loop {
                if let Ok(events) = sink.fetch_events() {
                    for event in events {
                        if event.event_type() == evdev::EventType::RELATIVE && event.code() == Rel::REL_X.0 {
                            dx += event.value();
                        }
                    }
                }
                let keys = sink.get_key_state()?;
                let state = engine.snapshot()?;
                if physical.snapshot().is_some_and(|v| v[0] == if down {48} else {0})
                    && !keys.contains(Key::KEY_A) && keys.contains(Key::KEY_B) == down
                    && keys.contains(Key::BTN_LEFT) == down
                    && keys.contains(Key::BTN_RIGHT) == (down && !pointer)
                    && dx == if down {9} else {0}
                    && (state.frames[0].buttons & 2 != 0) == (down && pointer)
                { break; }
                assert!(Instant::now() < until, "mixed mode {pointer} down {down} dx {dx} physical {:?}, keys {keys:?}, gamepad {:?}, notice {:?}",
                    physical.snapshot(), state.frames[0], state.notice);
                thread::sleep(Duration::from_millis(10));
            }
        }
    }
    engine.set_filter(Default::default(), true)?;
    let until = deadline();
    while physical.snapshot().is_some() {
        assert!(Instant::now() < until, "grab survived disabling");
        thread::sleep(Duration::from_millis(10));
    }
    engine.replace_profile(GamepadProfile::from_ini(settings, None).unwrap(), true)?;
    Ok(())
}

pub(super) fn travel(gadget: &mut fs::File, code: u8, value: u16) -> io::Result<()> {
    // Reconstructed CritHit A0 input. Physical stroke 365, calibrated span 360.
    let mut report = [0u8; 64];
    report[..6].copy_from_slice(&[0xa0, 0x10, 0, code, 0xff, 0xff]);
    report[6..8].copy_from_slice(&value.to_be_bytes());
    report[14..16].copy_from_slice(&365u16.to_be_bytes());
    if gadget.write(&report)? != report.len() {
        return Err(io::Error::other("partial gadget report"));
    }
    Ok(())
}

#[test]
#[ignore = "requires an isolated dummy_hcd guest with HallJoy test gadget and uinput"]
fn usb_fixture_analog_input_to_kernel_gamepad_and_unplug() -> io::Result<()> {
    assert_eq!(std::env::var("HALLJOY_VIRTUAL_USB_TEST").as_deref(), Ok("1"));
    let root = Path::new("/sys/kernel/config/usb_gadget/halljoy");
    assert!(fs::read_to_string(root.join("UDC"))?.trim().starts_with("dummy_udc."));
    assert_eq!(fs::read_to_string(root.join("strings/0x409/product"))?.trim(), "HallJoy-test-CritHit");
    let mut gadget = fs::OpenOptions::new().write(true).open("/dev/hidg1")?;
    let settings = b"\
[Main]\nVirtualGamepads=1\nVirtualGamepadsEnabled=1\n\
[Input]\nDeadzoneLow=0\nDeadzoneHigh=1000\nCp1X=0\nCp1Y=0\nCp2X=1000\nCp2Y=1000\n\
[Pad1_Axes]\nLX_Plus=7\n[Pad1_Triggers]\nRT=8\n[Pad1_Buttons]\nA=4";
    let profile = GamepadProfile::from_ini(settings, None).map_err(io::Error::other)?;
    let mut engine = Engine::start(Source::Auto, profile)?;
    let folder = Path::new("/tmp/pad-report");
    fs::create_dir(folder)?;
    let mut log = super::diagnostics::Log::new(folder, false, engine.evidence.clone())?;
    let deadline = Instant::now() + Duration::from_secs(8);
    let gamepad = loop {
        if let Some((_, device)) = evdev::enumerate()
            .find(|(_, d)| d.name() == Some("HallJoy Virtual Gamepad"))
        {
            break device;
        }
        assert!(Instant::now() < deadline, "gamepad unavailable: {:?}", engine.snapshot()?.notice);
        thread::sleep(Duration::from_millis(20));
    };
    let ready = || Instant::now() + Duration::from_secs(5);
    let deadline = ready();
    while engine.snapshot()?.depths.is_none() {
        assert!(Instant::now() < deadline, "HID missing: {:?}", engine.snapshot()?.notice);
        travel(&mut gadget, 7, 0)?;
        thread::sleep(Duration::from_millis(25));
    }
    combined_relay(&mut engine, settings)?;
    let check = |x: i16, a: bool, connected: bool| -> io::Result<()> {
        let deadline = ready();
        loop {
            let state = engine.snapshot()?;
            let axes = gamepad.get_abs_state()?;
            let pressed = gamepad.get_key_state()?.contains(evdev::KeyCode::BTN_SOUTH);
            if state.depths.is_some() == connected && state.frames[0].axes[0] == x
                && (state.frames[0].buttons & 1 != 0) == a
                && axes[0].value == i32::from(x) && pressed == a
            {
                assert_eq!(state.layout, connected.then_some("CritHit C-LAVA 81 PRO ANSI"));
                break;
            }
            assert!(Instant::now() < deadline,
                "want x={x} a={a} connected={connected}, received {:?}, {} {pressed}, {:?}, {:?}",
                state.frames[0], axes[0].value, state.layout, state.notice);
            thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    };
    check(0, false, true)?;
    if Path::new("/qa/input-timing").exists() {
        super::usb_fixture_timing::run(&mut gadget)?;
        check(0, false, true)?;
    }
    travel(&mut gadget, 7, 180)?;
    travel(&mut gadget, 4, 365)?;
    check(16384, true, true)?;
    // Independently verify an unbound key and the 0/half/full trigger path.
    travel(&mut gadget, 15, 320)?;
    for (depth, expected) in [(180, 128), (360, 255), (0, 0)] {
        travel(&mut gadget, 8, depth)?;
        let deadline = ready();
        loop {
            let state = engine.snapshot()?;
            let axes = gamepad.get_abs_state()?;
            let rt = axes[evdev::AbsoluteAxisCode::ABS_RZ.0 as usize].value;
            if state.frames[0].triggers == [0, expected] && rt == i32::from(expected)
                && state.depths.as_ref().is_some_and(|d| d[15] > 0.8)
            {
                break;
            }
            assert!(Instant::now() < deadline, "RT expected={expected} actual={rt}, {:?}", state.frames[0]);
            thread::sleep(Duration::from_millis(10));
        }
        check(16384, true, true)?;
        // Equivalent to Open log while the trigger and the chord are held.
        engine.flush_pad_trace();
    }
    travel(&mut gadget, 15, 0)?;
    let mut details = String::new();
    let catalog = crate::layouts::Catalog::load(&folder.join("Layouts"))?;
    let mut tester = super::diagnostics::Tester::default();
    engine.snapshot_for_ui(true, Some(&mut tester))?;
    tester.append_sources(&mut details, &catalog);
    assert!(details.contains("MI_01 | HID 0001:0000 IN/OUT/F 64/0/0 B"), "{details}");
    assert!(!details.contains("MI_00") && !details.contains("/sys/"));
    let count = || super::diagnostics::live_report_count(
        (0x19f5, 0x9054), halljoy_mapping::report_rates::Kind::HidInput,
    );
    let initial = count();
    assert!(initial >= 2);
    // Repeated identical packets advance USB activity without changing axes.
    for _ in 0..8 { travel(&mut gadget, 7, 180)?; }
    let deadline = ready();
    while count() < initial + 8 {
        assert!(Instant::now() < deadline, "HID activity lost {} -> {}", initial, count());
        thread::sleep(Duration::from_millis(10));
    }
    thread::sleep(Duration::from_millis(450));
    check(16384, true, true)?;
    if Path::new("/qa/suspend-cycle").exists() {
        // Only the guest init script can request suspend. The application and
        // the independent controller reader both run as an unprivileged user.
        let offset = super::sleep_offset_ms().expect("initial suspend clock");
        fs::File::create_new("/tmp/request-suspend")?;
        let limit = Instant::now() + Duration::from_secs(8);
        while !Path::new("/tmp/woke").exists() {
            assert!(Instant::now() < limit, "guest did not report wakeup");
            thread::sleep(Duration::from_millis(20));
        }
        let slept = super::sleep_offset_ms().expect("resume clock") - offset;
        assert!(slept > 500, "suspend did not advance boottime ({slept}ms)");
        check(0, false, false)?;
        // The passive stream has no report until the next movement. A held key
        // from before suspend must not reappear with the first post-wake key.
        let until = ready();
        loop {
            travel(&mut gadget, 7, 180)?;
            if engine.snapshot()?.depths.is_some() {
                break;
            }
            assert!(Instant::now() < until, "no input after guest wakeup");
            thread::sleep(Duration::from_millis(40));
        }
        check(16384, false, true)?;
        travel(&mut gadget, 4, 365)?;
        check(16384, true, true)?;
        println!("GUEST_SLEEP_CHECK=PASS");
    }
    travel(&mut gadget, 7, 360)?;
    check(i16::MAX, true, true)?;
    travel(&mut gadget, 4, 0)?;
    check(i16::MAX, false, true)?;
    travel(&mut gadget, 7, 0)?;
    check(0, false, true)?;
    travel(&mut gadget, 4, 360)?;
    check(0, true, true)?;
    fs::File::create_new("/tmp/disconnect")?;
    check(0, false, false)?;
    let deadline = ready();
    while count() != 0 {
        assert!(Instant::now() < deadline, "unplug did not detach the HID session");
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(engine.snapshot()?.frames[0], Frame::default());
    engine.flush_pad_trace();
    log.update(super::diagnostics::Status::default(), crate::platform::diagnostics::LogAction::Open)?;
    drop(log);
    let text = fs::read_to_string(folder.join("HallJoy.log"))?;
    assert!(text.contains("bound_key_trace=1 midi_velocity_trace=0"));
    let lines: Vec<_> = text.lines().filter(|l| l.contains("trace.pad p=0 ")).collect();
    for (rt, depth) in [(128, 500), (255, 1000), (0, 0)] {
        assert!(lines.iter().any(|l| l.contains("lx=16384 ") &&
            l.contains(&format!("rt={rt} buttons=1000 keys 7=500/500 8={depth}/{depth} 4=1000/1000"))));
    }
    assert!(lines.iter().all(|l| !l.contains(" f=")));
    assert!(lines.last().unwrap().ends_with("buttons=0000 keys 7=0/0 8=0/0"));
    println!("\nGUEST_PAD_LOG_CHECK=PASS");
    Ok(())
}

#[test]
#[ignore = "requires an isolated dummy_hcd guest with HallJoy test NuPhy gadget"]
fn usb_fixture_nuphy_gamepad_wrong_interface_zero_positive_and_unplug() -> io::Result<()> {
    assert_eq!(std::env::var("HALLJOY_VIRTUAL_USB_TEST").as_deref(), Ok("1"));
    let root = Path::new("/sys/kernel/config/usb_gadget/halljoy");
    assert!(fs::read_to_string(root.join("UDC"))?.trim().starts_with("dummy_udc."));
    assert_eq!(fs::read_to_string(root.join("strings/0x409/product"))?.trim(), "HallJoy-test-NuPhy");
    let send = |interface: u8, bytes: &[u8]| -> io::Result<()> {
        let path = format!("/dev/hidg{interface}");
        assert_eq!(fs::OpenOptions::new().write(true).open(path)?.write(bytes)?, bytes.len());
        Ok(())
    };
    let profile = GamepadProfile::from_ini(b"[Main]\nVirtualGamepadsEnabled=0\n", None)
        .map_err(io::Error::other)?;
    let engine = Engine::start(Source::Auto, profile)?;
    let analog = |raw: u16| {
        let mut sample = [0; 64];
        sample[..4].copy_from_slice(&[0xa0, 0x10, 0, 4]);
        sample[4..6].copy_from_slice(&raw.to_be_bytes());
        send(2, &sample)
    };
    let deadline = Instant::now() + Duration::from_secs(8);
    while engine.snapshot()?.depths.is_none() {
        assert!(Instant::now() < deadline, "A0 collection missing: {:?}", engine.snapshot()?.notice);
        analog(0)?;
        thread::sleep(Duration::from_millis(40));
    }
    let check = |depth: Option<f32>, warning: Option<&str>| -> io::Result<()> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let state = engine.snapshot()?;
            let actual = state.depths.map(|frame| frame[4]);
            if actual == depth && state.notice.map(|n| n.key()) == warning { return Ok(()); }
            assert!(Instant::now() < deadline, "wanted {depth:?} {warning:?}, got {actual:?} {:?}", state.notice);
            thread::sleep(Duration::from_millis(25));
        }
    };
    // MI_00 controller activity alone must never trigger the warning.
    send(0, &[1])?;
    send(0, &[0])?;
    thread::sleep(Duration::from_millis(650));
    assert!(engine.snapshot()?.notice.is_none());
    // MI_01 keyboard activity plus zero-only MI_02 reports is actionable.
    send(1, &[0, 0, 4, 0, 0, 0, 0, 0])?;
    send(1, &[0; 8])?;
    analog(0)?;
    check(Some(0.0), Some(super::waiting::GAMEPAD))?;
    analog(400)?;
    check(Some(0.5), None)?;
    analog(0)?;
    check(Some(0.0), None)?;
    fs::File::create_new("/tmp/disconnect")?;
    check(None, None)
}

#[test]
#[ignore = "requires an isolated dummy_hcd guest with HallJoy test HID++ gadget"]
fn usb_fixture_logitech_v2_learns_only_from_local_keyboard_motion() -> io::Result<()> {
    use std::{io::Read, os::unix::fs::OpenOptionsExt};
    assert_eq!(std::env::var("HALLJOY_VIRTUAL_USB_TEST").as_deref(), Ok("1"));
    let root = Path::new("/sys/kernel/config/usb_gadget/halljoy");
    assert!(fs::read_to_string(root.join("UDC"))?.trim().starts_with("dummy_udc."));
    assert_eq!(fs::read_to_string(root.join("strings/0x409/product"))?.trim(), "HallJoy-test-Rapid");
    let mut keys = fs::OpenOptions::new().write(true).open("/dev/hidg0")?;
    let mut control = fs::OpenOptions::new().read(true).write(true)
        .custom_flags(libc::O_NONBLOCK).open("/dev/hidg1")?;
    let profile = GamepadProfile::from_ini(b"[Main]\nVirtualGamepadsEnabled=0\n", None)
        .map_err(io::Error::other)?;
    let engine = Engine::start(Source::Auto, profile)?;
    let until = || Instant::now() + Duration::from_secs(5);
    let send = |fd: &mut fs::File, data: &[u8]| -> io::Result<()> {
        let deadline = until();
        loop {
            match fd.write(data) {
                Ok(n) => { assert_eq!(n, data.len()); return Ok(()); }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                    thread::sleep(Duration::from_millis(2)),
                Err(e) => return Err(e),
            }
        }
    };
    for (request, reply) in [
        ([0, 0x0b, 0x1b, 8], [7, 0, 2, 0, 0]),
        ([7, 0x0b, 0, 0], [2, 5, 0x80, 1, 0x90]),
        ([7, 0x3b, 1, 0], [0; 5]),
    ] {
        let deadline = until();
        let mut bytes = [0; 20];
        loop {
            match control.read(&mut bytes) {
                Ok(20) => break,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                other => panic!("unexpected HID++ output {other:?}"),
            }
            assert!(Instant::now() < deadline, "HID++ request {request:?} missing: {:?}", engine.snapshot()?.notice);
            thread::sleep(Duration::from_millis(3));
        }
        assert_eq!(bytes[..2], [0x11, 0xff]);
        assert_eq!(bytes[2..6], request);
        bytes[4..].fill(0);
        bytes[4..9].copy_from_slice(&reply);
        send(&mut control, &bytes)?;
    }
    let report = |raw: u16| {
        let mut bytes = [0; 20];
        bytes[..4].copy_from_slice(&[0x11, 0xff, 7, 0]);
        for slot in bytes[5..].chunks_exact_mut(3) { slot[0] = 0xff; }
        if raw != 0 {
            bytes[5] = 0x19;
            bytes[6..8].copy_from_slice(&raw.to_be_bytes());
        }
        bytes
    };
    let check = |expected: Option<f32>| -> io::Result<()> {
        let deadline = until();
        loop {
            let state = engine.snapshot()?;
            assert!(state.layout.is_none());
            assert!(state.depths.is_none_or(|d| d[4] == 0.0), "borrowed a static X2 mapping");
            if state.depths.map(|d| d[7]) == expected {
                if expected.is_some() {
                    assert!(state.advisory & halljoy_mapping::support_advisory::GenericProtocol != 0);
                }
                return Ok(());
            }
            assert!(Instant::now() < deadline, "expected {expected:?}, hint {:?}", state.notice);
            thread::sleep(Duration::from_millis(10));
        }
    };
    send(&mut control, &report(200))?;
    thread::sleep(Duration::from_millis(45));
    check(None)?;
    send(&mut keys, &[0, 0, 7, 0, 0, 0, 0, 0])?;
    check(Some(0.5))?;
    send(&mut keys, &[0; 8])?;
    thread::sleep(Duration::from_millis(100));
    check(Some(0.5))?;
    send(&mut control, &report(0))?;
    send(&mut control, &report(0))?;
    check(Some(0.0))?;
    send(&mut control, &report(400))?;
    check(Some(1.0))?;
    fs::File::create_new("/tmp/disconnect")?;
    check(None)
}

#[test]
#[ignore = "requires an isolated dummy_hcd guest with HallJoy test K4"]
fn usb_fixture_k4_sparse_chord_profile_preflight_and_refused_lease() -> io::Result<()> {
    use std::{io::Read, os::unix::fs::OpenOptionsExt};
    assert_eq!(std::env::var("HALLJOY_VIRTUAL_USB_TEST").as_deref(), Ok("1"));
    let root = Path::new("/sys/kernel/config/usb_gadget/halljoy");
    assert!(fs::read_to_string(root.join("UDC"))?.trim().starts_with("dummy_udc."));
    assert_eq!(fs::read_to_string(root.join("strings/0x409/product"))?.trim(), "HallJoy-test-K4");
    let mut device = fs::OpenOptions::new().read(true).write(true)
        .custom_flags(libc::O_NONBLOCK).open("/dev/hidg1")?;
    let profile = |threshold: u32| {
        let ini = format!("[Main]\nVirtualGamepads=1\nVirtualGamepadsEnabled=1\n\
            [Input]\nButtonPressThreshold={threshold}\nDeadzoneLow=0\nDeadzoneHigh=1000\n\
            Cp1X=0\nCp1Y=0\nCp2X=1000\nCp2Y=1000\n[Pad1_Axes]\nLX_Plus=7\n[Pad1_Buttons]\nA=4");
        GamepadProfile::from_ini(ini.as_bytes(), None).map_err(io::Error::other)
    };
    let gamepad = Engine::start(Source::Auto, profile(900)?)?;
    let timeout = || Instant::now() + Duration::from_secs(8);
    if Path::new("/tmp/test-permissions").exists() {
        for (expected, grant) in [
            (super::access::UINPUT_DENIED, "/tmp/grant-uinput"),
            (super::access::INPUT_DENIED, "/tmp/grant-hidraw1"),
        ] {
            let end = timeout();
            loop {
                let snapshot = gamepad.snapshot()?;
                assert!(snapshot.depths.is_none(), "input during denied access");
                if snapshot.notice.map(|n| n.key()) == Some(expected) { break; }
                assert!(Instant::now() < end, "expected {expected}, got {:?}", snapshot.notice);
                thread::sleep(Duration::from_millis(10));
            }
            fs::File::create_new(grant)?;
        }
        eprintln!("ACCESS_RECOVERY_CHECK=grants");
    }
    let mut sequence = 0u32;
    let mut attempts = 0;
    let mut proofs = 0;
    let mut native = None;
    let mut stage = 0;
    let mut deadline = timeout();
    let write = |packet: &[u8;32], device: &mut fs::File| -> io::Result<()> {
        let end = timeout();
        loop {
            match device.write(packet) {
                Ok(32) => return Ok(()),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < end =>
                    thread::sleep(Duration::from_millis(1)),
                other => panic!("K4 gadget write failed: {other:?}"),
            }
        }
    };
    loop {
        let state = gamepad.snapshot()?;
        assert!(Instant::now() < deadline, "K4 stage {stage}, reports {sequence}, attempts {attempts}, proofs {proofs}: {:?}, {:?}, {:?}",
            state.onboard, state.notice, state.frames[0]);
        let mut req = [0; 32];
        match device.read(&mut req) {
            Ok(32) => {}
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(1));
                continue;
            }
            other => panic!("K4 gadget read failed: {other:?}"),
        }
        let mut reply = [0u8; 32];
        reply[..2].copy_from_slice(&req[..2]);
        match req[..2] {
            [0xa9, 0x70] => {
                if req[8] == 0 { proofs += 1; }
                else { assert_eq!(req[8], 4); assert_eq!(stage, 2); }
                reply[8..12].copy_from_slice(b"HJO1");
                reply[17] = 2;
                reply[18..20].copy_from_slice(&5044u16.to_le_bytes()); // HJP1
                write(&reply, &mut device)?;
            }
            [0xa9, 0x71] => {
                // Refuse the first lease. The firmware retains its original
                // descriptor. There must be no upload or automatic retry.
                attempts += 1;
                assert_eq!(stage, 2);
                assert_eq!(attempts, 1);
                reply[2] = 1;
                reply[8..12].copy_from_slice(b"HJO1");
                write(&reply, &mut device)?;
                native = None;
            }
            [0xa9, 0x7e] => {
                sequence += 1;
                // Two genuine sparse pages, then a smaller frame. Test the
                // upper bits and a non-round number below 50% travel.
                let mut values: Vec<_> = match stage {
                    1 => vec![(7, 31121u16)],
                    _ => vec![(4, 62258u16), (7, 31121), (8, 8209),
                              (9, 9), (10, 11243), (26, 65535)],
                }.into_iter().map(|(hid, depth)| {
                    (crate::route::K4_SLOTS.iter().position(|&id| id == hid).unwrap() as u8, depth)
                }).collect();
                values.sort_unstable();
                for (i, chunk) in values.chunks(5).enumerate() {
                    let mut page = reply;
                    page[2] = 1;
                    page[3] = if (i+1)*5 >= values.len() { 3 } else { 1 };
                    page[4..8].copy_from_slice(&5u32.to_le_bytes());
                    page[8..12].copy_from_slice(&sequence.to_le_bytes());
                    page[12] = i as u8;
                    page[13] = chunk.len() as u8;
                    for (dst, &(slot, depth)) in page[14..29].chunks_exact_mut(3).zip(chunk) {
                        dst[0] = slot;
                        dst[1..3].copy_from_slice(&depth.to_le_bytes());
                    }
                    let mut crc = 0xffffu16;
                    for &byte in &page[..30] {
                        crc ^= u16::from(byte) << 8;
                        for _ in 0..8 {
                            crc = crc << 1 ^ if crc & 0x8000 == 0 { 0 } else { 0x1021 };
                        }
                    }
                    page[30..].copy_from_slice(&crc.to_le_bytes());
                    write(&page, &mut device)?;
                }
            }
            _ => panic!("unexpected K4 command {:02x}", req[1]),
        }
        let Some(depths) = state.depths else { continue };
        assert_eq!(state.layout, Some("Keychron K4 HE ANSI - Imported"));
        if native.is_none() {
            native = evdev::enumerate().find(|(_,d)| d.name() == Some("HallJoy Virtual Gamepad"))
                .map(|(_,d)| d);
        }
        let Some(pad) = native.as_ref() else { continue };
        let held = pad.get_key_state()?.contains(evdev::KeyCode::BTN_SOUTH);
        let x = pad.get_abs_state()?[0].value;
        if x == 0 || state.frames[0].axes[0] == 0 { continue; }
        assert_eq!(x, i32::from(state.frames[0].axes[0]));
        assert_eq!(depths[7], 31121. / 65535.);
        if stage == 0 && held {
            assert_eq!(depths[26], 1.);
            assert_eq!(depths[9], 9. / 65535.);
            assert_eq!(state.onboard.unwrap().firmware, None); // not requested yet
            gamepad.set_onboard(true, true)?;
            stage = 1;
            deadline = timeout();
        } else if stage == 1 && !held && depths[4] == 0. && state.onboard.is_some_and(|s| s.warning.is_some()) {
            assert_eq!(state.onboard.unwrap().warning, Some("K4 HE: button threshold requires HJP3 firmware"));
            assert_eq!(proofs, 1);
            assert_eq!(attempts, 0);
            assert_eq!(depths[26], 0.);
            gamepad.replace_profile(profile(100)?, false)?;
            stage = 2;
            deadline = timeout();
        } else if stage == 2 && attempts == 1 && proofs == 2 && held {
            assert_eq!(state.notice, Some(super::RuntimeNotice::Onboard(super::onboard::Failure::Protocol)));
            assert!(state.onboard.unwrap().status.is_none());
            stage = 3;
            deadline = timeout();
        } else if stage == 3 && deadline.saturating_duration_since(Instant::now()) < Duration::from_secs(7) {
            assert!(held);
            assert_eq!(attempts, 1);
            assert_eq!(proofs, 2);
            break;
        }
    }
    fs::File::create_new("/tmp/disconnect")?;
    let end = timeout();
    while gamepad.snapshot()?.onboard.is_some() || gamepad.snapshot()?.depths.is_some() {
        assert!(Instant::now() < end, "stale K4 status after unplug");
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(gamepad.snapshot()?.frames[0], Frame::default());
    Ok(())
}

// The unreviewed bcdDevice on this dummy gadget must remain read-only.
// Exercise the same physical keyboard through evdev and the A0 stream
// through hidraw. The two event sources cannot share a synthetic value.
#[test]
#[ignore = "requires an isolated dummy_hcd guest with HallJoy test MAD68ProR"]
fn usb_fixture_mad68pr_silent_hold_missed_release_and_recovery() -> io::Result<()> {
    use std::{io::Read, os::unix::fs::OpenOptionsExt};
    assert_eq!(std::env::var("HALLJOY_VIRTUAL_USB_TEST").as_deref(), Ok("1"));
    let root = Path::new("/sys/kernel/config/usb_gadget/halljoy");
    assert!(fs::read_to_string(root.join("UDC"))?.trim().starts_with("dummy_udc."));
    assert_eq!(fs::read_to_string(root.join("strings/0x409/product"))?.trim(), "HallJoy-test-MAD68ProR");
    let mut keys = fs::OpenOptions::new().write(true).open("/dev/hidg0")?;
    let mut stream = fs::OpenOptions::new().write(true).open("/dev/hidg1")?;
    let mut writes = fs::OpenOptions::new().read(true)
        .custom_flags(libc::O_NONBLOCK).open("/dev/hidg1")?;
    let mut depth = |hid: u8, raw: u16| -> io::Result<()> {
        let mut p = [0; 64];
        p[..4].copy_from_slice(&[0xa0, 0x10, 0, hid]);
        p[4..6].copy_from_slice(&raw.to_be_bytes());
        p[14..16].copy_from_slice(&400u16.to_be_bytes());
        stream.write_all(&p)
    };
    let ready = || Instant::now() + Duration::from_secs(6);
    let deadline = ready();
    while !evdev::enumerate().any(|(_,d)| d.input_id().vendor()==0x373b &&
        d.input_id().product()==0x1109 && d.supported_keys().is_some_and(|k| k.contains(evdev::KeyCode::KEY_A)))
    {
        assert!(Instant::now() < deadline, "guest keyboard event node missing");
        thread::sleep(Duration::from_millis(10));
    }
    let profile = GamepadProfile::from_ini(b"[Main]\nVirtualGamepadsEnabled=0\n", None)
        .map_err(io::Error::other)?;
    let engine = Engine::start(Source::Auto, profile)?;
    let deadline = ready();
    while engine.snapshot()?.depths.is_none() {
        for hid in [4, 7, 0x16, 0x1a] { depth(hid, 0)?; }
        assert!(Instant::now() < deadline, "A0 unavailable: {:?}", engine.snapshot()?.notice);
        thread::sleep(Duration::from_millis(20));
    }
    let expect = |raw: Option<[u16;2]>| -> io::Result<()> {
        let deadline = ready();
        loop {
            let state = engine.snapshot()?;
            let actual = state.depths.map(|v| [v[26],v[4]]);
            if actual == raw.map(|p| p.map(|v| f32::from(v)/1600.0)) {
                if raw.is_some() {
                    assert_eq!(state.layout, Some("MADLIONS MAD 68 Pro R ANSI"));
                }
                return Ok(());
            }
            assert!(Instant::now() < deadline,
                "wanted {raw:?}, received {actual:?}, {:?}", state.notice);
            thread::sleep(Duration::from_millis(8));
        }
    };
    expect(Some([0,0]))?;
    keys.write_all(&[0,0,4,0x1a,0,0,0,0])?;
    thread::sleep(Duration::from_millis(60));
    expect(Some([0,0]))?;
    depth(0x1a,1001)?;
    depth(4,771)?;
    expect(Some([1001,771]))?;
    // Long enough to cross both the ordinary per-key watchdog deadline
    // and the initial activation window. Silence alone is not a release.
    thread::sleep(Duration::from_millis(2100));
    expect(Some([1001,771]))?;
    keys.write_all(&[0,0,4,0,0,0,0,0])?;
    expect(Some([0,771]))?;
    depth(0x1a,1601)?;
    depth(4,982)?;
    expect(Some([0,982]))?;
    depth(0x1a,79)?;
    expect(Some([79,982]))?;
    depth(0x1a,0)?;
    expect(Some([0,982]))?;
    assert_eq!(writes.read(&mut [0;64]).unwrap_err().kind(), io::ErrorKind::WouldBlock);
    fs::File::create_new("/tmp/disconnect")?;
    expect(None)
}

/// A disposable guest supplies one HJO1 gadget plus an inaccessible HID++
/// receiver and changes the USB revision when it receives a firmware lease.
/// Exercise the normal desktop source and its monitor, without root access.
#[test]
#[ignore = "requires the isolated dual dummy_hcd HJO1 / xpad guest"]
fn usb_fixture_onboard_with_inaccessible_receiver() -> io::Result<()> {
    use super::Device;
    assert_eq!(std::env::var("HALLJOY_VIRTUAL_USB_TEST").as_deref(), Ok("1"));
    assert!(Path::new("/run/halljoy-virtual-k4").is_file());
    let devices = Device::discover(Source::Auto, &mut Default::default())?.0;
    assert_eq!(devices.len(), 2);
    for (path, device) in &devices {
        assert!(path.canonicalize()?.starts_with("/sys/devices/platform"));
        assert!(path.canonicalize()?.to_string_lossy().contains("/dummy_hcd."));
        match device {
            Device::K4(_) => assert_eq!(fs::read_to_string(path.join("serial"))?.trim(), "HJ-TEST-HJO1"),
            Device::Vendor(d) => assert!(d.optional_logitech() && d.probe_still_denied()),
            _ => panic!("unexpected USB fixture"),
        }
    }
    let profile = GamepadProfile::from_ini(b"[Main]\nVirtualGamepads=1\nVirtualGamepadsEnabled=1\n\
        [Input]\nDeadzoneLow=0\nDeadzoneHigh=1000\nCp1X=0\nCp1Y=0\nCp2X=1000\nCp2Y=1000\n\
        [Pad1_Axes]\nLX_Plus=7\n", None).map_err(io::Error::other)?;
    let engine = Engine::start(Source::Auto, profile)?;
    engine.set_onboard(true, true)?;
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut active = None;
    let mut returning = false;
    let mut pressed = false;
    let mut released = false;
    let mut previous = None;
    let live_edit = Path::new("/run/halljoy-virtual-k4-update").is_file();
    let handoff = Path::new("/run/halljoy-virtual-k4-mouse").is_file();
    let denied = Path::new("/run/halljoy-virtual-k4-denied").is_file();
    let mouse_warning = "K4 onboard mode cannot process mouse input.";
    let mut software = false;
    let mut edited = false;
    let mut confirmed_edit = false;
    let mut inverted_press = false;
    loop {
        let s = engine.snapshot()?;
        let status = s.onboard.and_then(|m| m.status);
        if let Some(info) = s.onboard {
            if software { assert_eq!(status, Some(mouse_warning), "spurious native restart"); }
            if let Some(warning) = info.warning {
                software = true;
                assert!(handoff && returning && warning == mouse_warning, "unexpected K4 warning: {warning}");
            }
            if !denied { assert!(s.notice.is_none(), "spurious input failure during handoff: {:?}", s.notice); }
        }
        if previous != status {
            eprintln!("K4 fixture: {status:?} {:?}", s.notice);
            previous = status;
        }
        let x = s.frames[0].axes[0];
        let d = s.depths.as_ref().map(|keys| keys[7]);
        assert!(Instant::now() < deadline,
            "K4 timeout: {:?}, {:?}, {x}, {d:?}, {pressed}, {released}, {returning}", s.onboard, s.notice);
        if denied {
            assert_ne!(status, Some("K4 HE onboard: active"));
            if let Some(super::RuntimeNotice::Onboard(reason)) = s.notice {
                assert_eq!(reason, super::onboard::Failure::Controller);
                if x > 25000 && d.is_some_and(|v| v > 0.9) { break; }
            }
        } else if returning {
            if s.onboard.is_some() && status == handoff.then_some(mouse_warning) {
                if live_edit {
                    if d.is_some_and(|v| v > 0.9) && x == 0 { inverted_press = true; }
                    if inverted_press && d == Some(0.) && x > 25000 { break; }
                } else if d.is_some_and(|v| v > 0.9) && x > 25000 {
                    break;
                }
            }
        } else if status == Some("K4 HE onboard: active") {
            let since = active.get_or_insert_with(Instant::now);
            if d.is_some_and(|v| v > 0.9) && x == 17111 { pressed = true; }
            if live_edit && pressed && !edited {
                let inverted = GamepadProfile::from_ini(b"[Main]\nVirtualGamepads=1\nVirtualGamepadsEnabled=1\n\
                    [Input]\nInvert=1\nDeadzoneLow=0\nDeadzoneHigh=1000\nCp1X=0\nCp1Y=0\nCp2X=1000\nCp2Y=1000\n\
                    [Pad1_Axes]\nLX_Plus=7\n", None).map_err(io::Error::other)?;
                engine.replace_profile(inverted, false)?;
                edited = true;
            }
            if live_edit && edited && !confirmed_edit {
                // A zero-filled 7A following COMMIT must not become a release.
                assert_ne!(x, 0, "unconfirmed mirror published as a neutral report");
                confirmed_edit = x == 11222;
            }
            if pressed && d == Some(0.) && x == 0 { released = true; }
            // Cross a real inventory monitor tick with the denied receiver still connected.
            if released && since.elapsed() >= Duration::from_millis(1550) {
                assert!(!live_edit || confirmed_edit);
                if handoff {
                    let mouse = GamepadProfile::from_ini(b"[Main]\nVirtualGamepads=1\nMouseToStickEnabled=1\nMouseToStickTarget=1\n\
                        [Input]\nInvert=1\nDeadzoneLow=0\nDeadzoneHigh=1000\nCp1X=0\nCp1Y=0\nCp2X=1000\nCp2Y=1000\n\
                        [Pad1_Axes]\nLX_Plus=7\n", None).map_err(io::Error::other)?;
                    engine.replace_profile(mouse, false)?;
                } else {
                    engine.set_onboard(false, true)?;
                }
                returning = true;
            }
        } else {
            assert!(active.is_none(), "native controller dropped during monitoring: {:?}", s.notice);
        }
        thread::sleep(Duration::from_millis(10));
    }
    let log = super::diagnostics::onboard_test_records();
    eprintln!("{log}");
    assert_eq!(log.lines().count(), 1);
    assert!(log.contains("restore_ms=") && log.contains("restored=1"));
    if denied {
        assert!(log.contains("result=error stage=open_pad"));
    } else if handoff {
        assert!(log.contains("result=handoff stage=profile") && log.contains("commits=1 empty=3 "));
    } else {
        assert!(log.contains("result=cancel"));
    }
    Ok(())
}

/// A real, isolated Xorg session owns the mouse. The desktop user may create
/// a uinput device but has no read access to its mouse event node.
#[test]
#[ignore = "requires an isolated non-root Xorg and uinput guest"]
fn x11_stick_without_evdev_access() -> io::Result<()> {
    use evdev::{AttributeSet, EventType, InputEvent, KeyCode, RelativeAxisCode as Rel, uinput::VirtualDevice};
    use halljoy_mapping::gamepad_profile::ProfileDocument;
    assert_eq!(std::env::var("HALLJOY_VIRTUAL_USB_TEST").as_deref(), Ok("1"));
    assert!(Path::new("/run/halljoy-virtual-x11").is_file());
    let keys: AttributeSet<_> = [KeyCode::BTN_LEFT, KeyCode::BTN_RIGHT, KeyCode::BTN_MIDDLE].into_iter().collect();
    let axes: AttributeSet<_> = [Rel::REL_X, Rel::REL_Y, Rel::REL_WHEEL].into_iter().collect();
    let mut device = VirtualDevice::builder()?.name("HallJoy XI2 motion fixture")
        .with_keys(&keys)?.with_relative_axes(&axes)?.build()?;
    let node = device.enumerate_dev_nodes_blocking()?.next().expect("mouse event node")?;
    assert_eq!(fs::File::open(&node).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    let mut doc = ProfileDocument::default();
    doc.set("Main", "ShowMouseBindings", 0);
    doc.set("Main", "VirtualGamepads", 1);
    doc.set("Main", "MouseToStickEnabled", 1);
    doc.set("Main", "MouseToStickTarget", 1);
    let compile = |doc: &ProfileDocument| GamepadProfile::from_ini(&doc.bundle().unwrap(), None).unwrap();
    let engine = Engine::start(Source::Auto, compile(&doc))?;
    let send = |d: &mut VirtualDevice| d.emit(&[
        InputEvent::new(EventType::RELATIVE.0, Rel::REL_X.0, 60),
        InputEvent::new(EventType::RELATIVE.0, Rel::REL_Y.0, -30),
    ]);
    let wait = |phase: &str, motion: bool, d: &mut VirtualDevice, check: &dyn Fn(&super::Snapshot) -> bool| -> io::Result<()> {
        let until = Instant::now() + Duration::from_secs(8);
        loop {
            if motion { send(d)?; }
            thread::sleep(Duration::from_millis(6));
            let s = engine.snapshot()?;
            if check(&s) { return Ok(()); }
            assert!(Instant::now() < until, "{phase} source={} denied={} frame={:?} notice={:?}",
                super::mouse::motion_path(), s.mouse_denied, s.frames[0], s.notice);
        }
    };
    let right = |s: &super::Snapshot| {
        let [lx, ly, rx, ry] = s.frames[0].axes;
        lx == 0 && ly == 0 && rx > 0 && ry > 0 && !s.mouse_denied
    };
    let center = |s: &super::Snapshot| s.frames[0] == Frame::default();
    wait("hidden preview", true, &mut device, &right)?;
    assert_eq!(super::mouse::motion_path(), "xinput2");
    assert_eq!(fs::File::open(&node).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    wait("idle", false, &mut device, &center)?;
    doc.set("Main", "MouseStickHold", 1);
    doc.set("Main", "MouseToStickTarget", 0);
    engine.replace_profile(compile(&doc), true)?;
    let left = |s: &super::Snapshot| {
        let [lx, ly, rx, ry] = s.frames[0].axes;
        lx > 0 && ly > 0 && rx == 0 && ry == 0
    };
    wait("hold left", true, &mut device, &left)?;
    engine.set_paused(true);
    wait("paused", true, &mut device, &|s| center(s) && super::mouse::motion_path() == "inactive")?;
    engine.set_paused(false);
    wait("resume", false, &mut device, &|s| center(s) && super::mouse::motion_path() == "xinput2")?;
    wait("fresh motion", true, &mut device, &left)?;
    drop(device);
    let until = Instant::now() + Duration::from_secs(6);
    while !center(&engine.snapshot()?) {
        assert!(Instant::now() < until, "unplug left an axis held");
        thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}
