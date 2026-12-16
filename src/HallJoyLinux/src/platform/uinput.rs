use std::io;

use evdev::{
    AbsInfo, AbsoluteAxisCode as Abs, AttributeSet, BusType, EventType, InputEvent, InputId,
    KeyCode as Key, UinputAbsSetup, uinput::VirtualDevice,
};
use halljoy_mapping::Frame;

const BUTTONS: [Key; 11] = [
    Key::BTN_SOUTH,
    Key::BTN_EAST,
    Key::BTN_WEST,
    Key::BTN_NORTH,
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

fn button(frame: &Frame, bit: usize) -> i32 {
    ((frame.buttons >> bit) & 1) as i32
}

fn axes(frame: &Frame) -> [i32; AXES.len()] {
    let [lx, ly, rx, ry] = frame.axes;
    let [lt, rt] = frame.triggers;
    [
        i32::from(lx),
        i32::from(ly.saturating_neg()),
        i32::from(rx),
        i32::from(ry.saturating_neg()),
        i32::from(lt),
        i32::from(rt),
        button(frame, 14) - button(frame, 13),
        button(frame, 12) - button(frame, 11),
    ]
}

fn events(frame: &Frame) -> [InputEvent; AXES.len() + BUTTONS.len()] {
    let positions = axes(frame);
    std::array::from_fn(|index| {
        if index < AXES.len() {
            InputEvent::new(EventType::ABSOLUTE.0, AXES[index].0, positions[index])
        } else {
            let bit = index - AXES.len();
            InputEvent::new(EventType::KEY.0, BUTTONS[bit].0, button(frame, bit))
        }
    })
}

pub struct Pad(VirtualDevice);

impl Pad {
    pub fn new(index: usize) -> io::Result<Self> {
        let keys: AttributeSet<_> = BUTTONS.into_iter().collect();
        let name = if index == 0 { "HallJoy Virtual Gamepad".into() }
            else { format!("HallJoy Virtual Gamepad {}", index + 1) };
        let mut builder = VirtualDevice::builder()?
            .name(&name)
            .input_id(InputId::new(BusType::BUS_VIRTUAL, 0, 0, 1))
            .with_keys(&keys)?;
        for (code, (min, max)) in AXES.into_iter().zip(RANGES) {
            builder = builder.with_absolute_axis(&UinputAbsSetup::new(
                code,
                AbsInfo::new(0, min, max, 0, 0, 0),
            ))?;
        }
        builder.build().map(Self)
    }

    pub fn submit(&mut self, frame: &Frame) -> io::Result<()> {
        self.0.emit(&events(frame))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        thread,
        time::{Duration, Instant},
    };

    fn press() -> Frame {
        Frame {
            buttons: (1 << 14) | (1 << 11) | 1,
            axes: [120, 45, -27, -32768],
            triggers: [30, 200],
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
        assert_eq!(
            events[AXES.len()],
            InputEvent::new(EventType::KEY.0, Key::BTN_SOUTH.0, 1)
        );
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
                    for expected in events(&sample).iter().filter(|event| {
                        event.code() == Abs::ABS_X.0 && event.event_type() == EventType::ABSOLUTE
                            || event.code() == Key::BTN_SOUTH.0
                                && event.event_type() == EventType::KEY
                    }) {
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
            Ok(PadOutput { device: Pad::new(index)?, last: Frame::default() })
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
        let mut first_reader = open_reader(&mut mixer.pads[0].device)?;
        let mut second_reader = open_reader(&mut mixer.pads[1].device)?;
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
        assert_eq!(mixer.pads[1].last.axes[0], -24576);
        mixer.clear()?;
        expect(&mut second_reader, Frame::default())
    }
}
