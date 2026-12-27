use std::io;

use evdev::{
    AbsInfo, AbsoluteAxisCode as Abs, AttributeSet, BusType, EventType, InputEvent, InputId,
    KeyCode as Key, UinputAbsSetup, uinput::VirtualDevice,
};
use halljoy_mapping::Frame;

const BUTTONS: [Key; 11] = [
    Key::BTN_SOUTH,
    Key::BTN_EAST,
    // Match xpad and SDL's non-Sony mapping. Linux BTN_X (0x133) is
    // BTN_NORTH, BTN_Y (0x134) is BTN_WEST, despite Xbox cap positions.
    Key::BTN_NORTH,
    Key::BTN_WEST,
    Key::BTN_TL,
    Key::BTN_TR,
    Key::BTN_SELECT,
    Key::BTN_START,
    Key::BTN_MODE,
    Key::BTN_THUMBL,
    Key::BTN_THUMBR,
];
const AXES: [Abs; 8] = [
    Abs::ABS_X,
    Abs::ABS_Y,
    Abs::ABS_RX,
    Abs::ABS_RY,
    Abs::ABS_Z,
    Abs::ABS_RZ,
    Abs::ABS_HAT0X,
    Abs::ABS_HAT0Y,
];
const RANGES: [(i32, i32); AXES.len()] = [
    (-32768, 32767),
    (-32768, 32767),
    (-32768, 32767),
    (-32768, 32767),
    (0, 255),
    (0, 255),
    (-1, 1),
    (-1, 1),
];

use halljoy_mapping::output_plan::hid::{axes, button};
#[cfg(test)]
use halljoy_mapping::output_plan::hid::invert_y;

const MAX_EVENTS: usize = AXES.len() + BUTTONS.len();

fn changes<'a>(previous: &Frame, frame: &Frame, events: &'a mut [InputEvent]) -> &'a [InputEvent] {
    let mut count = 0;
    for ((code, old), new) in AXES.into_iter().zip(axes(previous)).zip(axes(frame)) {
        if old != new {
            events[count] = InputEvent::new(EventType::ABSOLUTE.0, code.0, new);
            count += 1;
        }
    }
    let edges = previous.buttons ^ frame.buttons;
    for (bit, key) in BUTTONS.into_iter().enumerate() {
        if edges & (1 << bit) != 0 {
            events[count] = InputEvent::new(EventType::KEY.0, key.0, button(frame, bit));
            count += 1;
        }
    }
    &events[..count]
}

pub struct Pad(VirtualDevice);

impl Pad {
    pub fn new(index: usize) -> io::Result<Self> {
        let keys: AttributeSet<_> = BUTTONS.into_iter().collect();
        let name = if index == 0 { "HallJoy Virtual Gamepad".into() }
            else { format!("HallJoy Virtual Gamepad {}", index + 1) };
        let mut builder = VirtualDevice::builder()?
            .name(&name)
            // Bus-local "HJ" model 1. Zero IDs cause SDL2 to copy the name into
            // the GUID. The 'r' in "Vir" then selects the Raw Input layout.
            .input_id(InputId::new(BusType::BUS_VIRTUAL, 0x484a, 1, 1))
            .with_keys(&keys)?;
        for (code, (min, max)) in AXES.into_iter().zip(RANGES) {
            builder = builder.with_absolute_axis(&UinputAbsSetup::new(
                code,
                AbsInfo::new(0, min, max, 0, 0, 0),
            ))?;
        }
        builder.build().map(Self)
    }

    pub(super) fn deliver(&mut self, previous: &Frame, frame: &Frame, _sample: Option<std::time::Instant>) -> io::Result<()> {
        use std::os::fd::AsRawFd;
        let mut batch = [InputEvent::new(0, 0, 0); MAX_EVENTS + 1];
        let packet = report(previous, frame, &mut batch);
        if packet.is_empty() { return Ok(()); }
        #[cfg(all(test, feature = "desktop"))]
        super::usb_fixture_timing::submitting();
        #[cfg(feature = "desktop")]
        let start = std::time::Instant::now();
        write_packet(packet, |events| {
            // SAFETY: evdev's InputEvent is repr(transparent) over input_event.
            // These initialized events and the owned fd live across this call.
            let written = unsafe {
                libc::write(self.0.as_raw_fd(), events.as_ptr().cast(), std::mem::size_of_val(events))
            };
            if written < 0 { Err(io::Error::last_os_error()) } else { Ok(written as usize) }
        })?;
        #[cfg(feature = "desktop")]
        timing::sample(start, _sample);
        Ok(())
    }
}

// One write for changed events AND the terminal sync. An empty diff must
// never produce a standalone sync, even if a different slot just changed.
fn report<'a>(previous: &Frame, frame: &Frame, batch: &'a mut [InputEvent; MAX_EVENTS + 1]) -> &'a [InputEvent] {
    let n = changes(previous, frame, batch).len();
    if n == 0 { return &[]; }
    batch[n] = InputEvent::new(EventType::SYNCHRONIZATION.0, evdev::SynchronizationCode::SYN_REPORT.0, 0);
    &batch[..=n]
}

fn write_packet(mut events: &[InputEvent], mut send: impl FnMut(&[InputEvent]) -> io::Result<usize>) -> io::Result<()> {
    while !events.is_empty() {
        let n = match send(events) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            other => other?,
        };
        if n == 0 { return Err(io::ErrorKind::WriteZero.into()); }
        let size = std::mem::size_of::<InputEvent>();
        if n > std::mem::size_of_val(events) || n % size != 0 { return Err(io::ErrorKind::InvalidData.into()); }
        events = &events[n / size..];
    }
    Ok(())
}

#[cfg(feature = "desktop")]
pub(super) use timing::write_timing;

#[cfg(feature = "desktop")]
mod timing {
    use std::{io::Write, sync::atomic::{AtomicU64, Ordering::Relaxed}, time::Instant};

    static WRITES: AtomicU64 = AtomicU64::new(0);
    static MAX_WRITE: AtomicU64 = AtomicU64::new(0);
    static LATE_WRITE: AtomicU64 = AtomicU64::new(0);
    static SENSOR: AtomicU64 = AtomicU64::new(0);
    static MAX_SENSOR: AtomicU64 = AtomicU64::new(0);
    static LATE_SENSOR: AtomicU64 = AtomicU64::new(0);

    fn record(total: &AtomicU64, peak: &AtomicU64, late: &AtomicU64, us: u64) {
        total.fetch_add(1, Relaxed);
        if us > peak.load(Relaxed) { peak.fetch_max(us, Relaxed); }
        if us >= 8_000 { late.fetch_add(1, Relaxed); }
    }

    pub(super) fn sample(start: Instant, sensor: Option<Instant>) {
        let end = Instant::now();
        record(&WRITES, &MAX_WRITE, &LATE_WRITE, end.duration_since(start).as_micros() as u64);
        if let Some(t) = sensor {
            record(&SENSOR, &MAX_SENSOR, &LATE_SENSOR, end.saturating_duration_since(t).as_micros() as u64);
        }
    }

    pub(in crate::platform) fn write_timing(out: &mut Vec<u8>, time: u128) {
        writeln!(out, "uptime_ms={time} output.uinput reports={} max_delivery_us={} late_delivery={} sensor_updates={} max_sensor_to_driver_us={} late_sensor={} late_us=8000",
            WRITES.load(Relaxed), MAX_WRITE.load(Relaxed), LATE_WRITE.load(Relaxed),
            SENSOR.load(Relaxed), MAX_SENSOR.load(Relaxed), LATE_SENSOR.load(Relaxed)).unwrap();
    }

}

#[cfg(test)]
#[path = "uinput_sdl_tests.rs"]
mod sdl_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        thread,
        time::{Duration, Instant},
    };

    #[test]
    fn one_packet_per_change_with_one_final_sync_and_bounded_short_writes() {
        let mut batch = [InputEvent::new(1, 1, 1); MAX_EVENTS + 1];
        let zero = Frame::default();
        assert!(report(&zero, &zero, &mut batch).is_empty());
        for (old, new) in [(zero.clone(), press()), (press(), zero)] {
            let frame = report(&old, &new, &mut batch);
            assert_eq!(frame.last(), Some(&InputEvent::new(0, 0, 0)));
            assert_eq!(frame.iter().filter(|e| e.event_type() == EventType::SYNCHRONIZATION).count(), 1);
            let mut count = 0;
            write_packet(frame, |part| { count += 1; Ok(std::mem::size_of_val(part)) }).unwrap();
            assert_eq!(count, 1);
            let mut copy = Vec::new();
            write_packet(frame, |part| {
                count += 1;
                if count == 2 { return Err(io::ErrorKind::Interrupted.into()); }
                copy.push(part[0]);
                Ok(std::mem::size_of::<InputEvent>())
            }).unwrap();
            assert_eq!(copy, frame);
            for bad in [0, 1, usize::MAX] { assert!(write_packet(frame, |_| Ok(bad)).is_err()); }
        }
    }

    fn events(frame: &Frame) -> Vec<InputEvent> {
        let mut batch = [InputEvent::new(0, 0, 0); MAX_EVENTS];
        changes(&Frame::default(), frame, &mut batch).to_vec()
    }

    fn press() -> Frame {
        Frame {
            buttons: (1 << 14) | (1 << 11) | 1,
            axes: [120, 45, -27, -32768],
            triggers: [30, 200],
        }
    }

    #[test]
    fn xpad_button_numbers_are_independent_of_evdev_alias_names() {
        // This is the receiving side contract, not another use of BUTTONS.
        for (bit, expected) in [0x130, 0x131, 0x133, 0x134, 0x136, 0x137,
                                0x13a, 0x13b, 0x13c, 0x13d, 0x13e].into_iter().enumerate() {
            let frame = Frame { buttons: 1 << bit, ..Frame::default() };
            let pressed: Vec<_> = events(&frame).into_iter()
                .filter(|e| e.event_type() == EventType::KEY && e.value() == 1)
                .map(|e| e.code()).collect();
            assert_eq!(pressed, [expected]);
        }
        for (i, hat) in [[0,-1], [0,1], [-1,0], [1,0]].into_iter().enumerate() {
            let frame = Frame { buttons: 1 << (11+i), ..Frame::default() };
            assert_eq!(axes(&frame)[6..], hat);
        }
        assert_eq!([invert_y(i16::MIN), invert_y(0), invert_y(i16::MAX)], [32767, 0, -32768]);
        for x in i16::MIN..i16::MAX {
            assert!(invert_y(x) >= invert_y(x + 1));
        }
    }

    #[test]
    fn maps_sticks_triggers_hat_and_buttons_to_linux_gamepad_codes() {
        assert_eq!(axes(&press()), [120, -45, -27, 32767, 30, 200, 1, -1]);
        let dpad_pairs = Frame {
            buttons: 0b1111 << 11,
            ..Frame::default()
        };
        assert_eq!(axes(&dpad_pairs), [0; AXES.len()]);
        let events = events(&press());
        assert_eq!(
            events[0],
            InputEvent::new(EventType::ABSOLUTE.0, Abs::ABS_X.0, 120)
        );
        assert!(events.contains(&InputEvent::new(EventType::KEY.0, Key::BTN_SOUTH.0, 1)));
    }

    #[test]
    fn only_edges_cross_the_kernel_boundary_and_releases_are_explicit() {
        let mut batch = [InputEvent::new(0, 0, 0); MAX_EVENTS];
        let tiny = Frame { triggers: [1, 0], ..Default::default() };
        assert_eq!(changes(&Frame::default(), &tiny, &mut batch),
            [InputEvent::new(EventType::ABSOLUTE.0, Abs::ABS_Z.0, 1)]);
        let held = press();
        assert!(changes(&held, &held, &mut batch).is_empty());
        let next = Frame { triggers: [30, 199], ..held.clone() };
        assert_eq!(changes(&held, &next, &mut batch),
            [InputEvent::new(EventType::ABSOLUTE.0, Abs::ABS_RZ.0, 199)]);
        let releases = changes(&next, &Frame::default(), &mut batch);
        assert_eq!(releases.len(), 9);
        assert!(releases.iter().all(|e| e.value() == 0));
        let full = Frame { buttons: (1 << 11) - 1 | (1 << 11) | (1 << 13), ..held };
        assert_eq!(changes(&Frame::default(), &full, &mut batch).len(), MAX_EVENTS);
    }

    #[test]
    #[ignore = "requires write access to /dev/uinput and read access to the resulting event nodes"]
    fn two_kernel_devices_deliver_changes_and_neutral_to_evdev() -> io::Result<()> {
        fn open_reader(pad: &mut Pad) -> io::Result<evdev::Device> {
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                for path in pad.0.enumerate_dev_nodes_blocking()? {
                    if let Ok(device) = evdev::Device::open(path?) {
                        device.set_nonblocking(true)?;
                        return Ok(device);
                    }
                }
                if Instant::now() >= deadline {
                    return Err(io::Error::other(
                        "could not open the virtual gamepad event node",
                    ));
                }
                thread::sleep(Duration::from_millis(10));
            }
        }

        fn expect(device: &mut evdev::Device, sample: Frame) -> io::Result<()> {
            let deadline = Instant::now() + Duration::from_secs(2);
            let mut observed = Vec::new();
            while Instant::now() < deadline {
                match device.fetch_events() {
                    Ok(events) => observed.extend(events),
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                    Err(error) => return Err(error),
                }
                if observed
                    .iter()
                    .any(|event| event.event_type() == EventType::SYNCHRONIZATION)
                {
                    for expected in [
                        InputEvent::new(EventType::ABSOLUTE.0, 0, i32::from(sample.axes[0])),
                        InputEvent::new(EventType::KEY.0, 0x130, (sample.buttons & 1) as i32),
                    ] {
                        assert!(
                            observed
                                .iter()
                                .any(|event| event.event_type() == expected.event_type()
                                    && event.code() == expected.code()
                                    && event.value() == expected.value())
                        );
                    }
                    return Ok(());
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(io::Error::other("missing virtual gamepad events"))
        }

        use std::{collections::BTreeMap, path::PathBuf};
        use crate::platform::{Mixer, PadOutput};
        use halljoy_mapping::{KEY_COUNT, gamepad_profile::GamepadProfile};

        let profile = GamepadProfile::from_ini(b"\
[Main]\nVirtualGamepads=2\n\
[Input]\nDeadzoneLow=0\nDeadzoneHigh=1000\nCp1X=0\nCp1Y=0\nCp2X=1000\nCp2Y=1000\n\
[Pad1_Axes]\nLX_Plus=7\n[Pad1_Buttons]\nA=7\n\
[Pad2_Axes]\nLX_Minus=4\n[Pad2_Buttons]\nA=4", None)
            .map_err(io::Error::other)?;
        let first = PathBuf::from("first");
        let second = PathBuf::from("second");
        let pads = (0..profile.pad_count()).map(|index| {
            Ok(Some(PadOutput { device: Pad::new(index)?, last: Frame::default() }))
        }).collect::<io::Result<Vec<_>>>()?;
        let mut mixer = Mixer {
            onboard: Default::default(),
            inputs: BTreeMap::from([(first.clone(), None), (second.clone(), None)]),
            pads,
            profile,
            output_error: None,
            #[cfg(feature = "desktop")]
            desktop: None,
        };
        let mut first_reader = open_reader(&mut mixer.pads[0].as_mut().unwrap().device)?;
        let mut second_reader = open_reader(&mut mixer.pads[1].as_mut().unwrap().device)?;
        let mut depths = [0.0; KEY_COUNT];
        depths[7] = 0.5;
        mixer.update(&first, &depths)?;
        expect(&mut first_reader, Frame { axes: [16384, 0, 0, 0], buttons: 1, ..Frame::default() })?;
        depths[7] = 0.0;
        depths[4] = 0.75;
        mixer.update(&second, &depths)?;
        expect(&mut second_reader, Frame { axes: [-24576, 0, 0, 0], buttons: 1, ..Frame::default() })?;
        mixer.remove(&first)?;
        expect(&mut first_reader, Frame::default())?;
        assert_eq!(mixer.pads[1].as_ref().unwrap().last.axes[0], -24576);
        mixer.clear()?;
        expect(&mut second_reader, Frame::default())
    }
}
