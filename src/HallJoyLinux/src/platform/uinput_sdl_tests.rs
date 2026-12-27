//! Consumer-side integration test. Only run inside a disposable Linux guest.
//! Neither the release binary nor normal tests require SDL to be installed.
use super::{Frame, Pad};
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::time::{Duration, Instant};

#[test]
#[ignore = "isolated guest with uinput, evdev, libSDL2 and no real controllers"]
fn sdl2_receives_xbox_controls() {
    let mut pad = Pad::new(0).expect("create virtual controller");
    let deadline = Instant::now() + Duration::from_secs(3);
    let path = loop {
        let path = pad.0.enumerate_dev_nodes_blocking().unwrap().flatten()
            .find(|path| std::fs::File::open(path).is_ok());
        if let Some(path) = path { break path; }
        assert!(Instant::now() < deadline, "evdev node did not become readable");
        std::thread::sleep(Duration::from_millis(10));
    };
    let path = CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
    // SAFETY: all functions use the public SDL2 C ABI. The handle is kept
    // alive until the controller is closed and the subsystem has stopped.
    unsafe {
        let lib = libc::dlopen(c"libSDL2-2.0.so.0".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
        if lib.is_null() {
            panic!("SDL2 load error {:?}", CStr::from_ptr(libc::dlerror()));
        }
        macro_rules! symbol {
            ($name:literal, $kind:ty) => {{
                let ptr = libc::dlsym(lib, $name.as_ptr());
                assert!(!ptr.is_null(), "missing {:?}", $name);
                std::mem::transmute::<*mut c_void, $kind>(ptr)
            }};
        }
        type Handle = *mut c_void;
        let hint = symbol!(c"SDL_SetHint", extern "C" fn(*const c_char, *const c_char) -> c_int);
        let init = symbol!(c"SDL_InitSubSystem", extern "C" fn(u32) -> c_int);
        let quit = symbol!(c"SDL_QuitSubSystem", extern "C" fn(u32));
        let error = symbol!(c"SDL_GetError", extern "C" fn() -> *const c_char);
        let count = symbol!(c"SDL_NumJoysticks", extern "C" fn() -> c_int);
        let name = symbol!(c"SDL_JoystickNameForIndex", extern "C" fn(c_int) -> *const c_char);
        let open = symbol!(c"SDL_GameControllerOpen", extern "C" fn(c_int) -> Handle);
        let close = symbol!(c"SDL_GameControllerClose", extern "C" fn(Handle));
        let update = symbol!(c"SDL_GameControllerUpdate", extern "C" fn());
        let button = symbol!(c"SDL_GameControllerGetButton", extern "C" fn(Handle, c_int) -> u8);
        let axis = symbol!(c"SDL_GameControllerGetAxis", extern "C" fn(Handle, c_int) -> i16);
        let flush = symbol!(c"SDL_FlushEvent", extern "C" fn(u32));
        let queued = symbol!(c"SDL_HasEvent", extern "C" fn(u32) -> c_int);
        const CONTROLLER: u32 = 0x2000;
        const CONTROLLER_AXIS: u32 = 0x650;
        hint(c"SDL_JOYSTICK_DEVICE".as_ptr(), path.as_ptr());
        hint(c"SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS".as_ptr(), c"1".as_ptr());
        assert_eq!(init(CONTROLLER), 0, "{:?}", CStr::from_ptr(error()));
        let index = (0..count()).find(|&index| {
            let raw = name(index);
            !raw.is_null() && CStr::from_ptr(raw).to_bytes() == b"HallJoy Virtual Gamepad"
        }).unwrap_or_else(|| panic!("no HallJoy controller, {} joystick(s), {:?}", count(), CStr::from_ptr(error())));
        let controller = open(index);
        assert!(!controller.is_null(), "SDL could not open controller {:?}", CStr::from_ptr(error()));
        let mapping = symbol!(c"SDL_GameControllerMapping", extern "C" fn(Handle) -> *mut c_char);
        let free = symbol!(c"SDL_free", extern "C" fn(*mut c_void));
        let map = mapping(controller);
        if !map.is_null() {
            eprintln!("SDL2 mapping {:?}", CStr::from_ptr(map));
            free(map.cast());
        }
        let scaled = |v: u8| (i32::from(v) * 32767 / 255) as i16;
        // A button in the same report confirms SDL consumed this first
        // sample even on versions that discard it as startup jitter.
        let mut previous = Frame { buttons: 1, triggers: [1, 0], ..Default::default() };
        pad.deliver(&Frame::default(), &previous, None).unwrap();
        let deadline = Instant::now() + Duration::from_secs(1);
        while button(controller, 0) == 0 {
            update();
            assert!(Instant::now() < deadline, "initial controller button missing");
            std::thread::sleep(Duration::from_millis(1));
        }
        let initial_tiny = axis(controller, 4);
        assert!(initial_tiny == 0 || initial_tiny.abs_diff(scaled(1)) <= 1);
        let mut check = |frame: Frame, pressed: Option<usize>, sticks: [i16; 6]| {
            pad.deliver(&previous, &frame, None).unwrap();
            previous = frame.clone();
            let end = Instant::now() + Duration::from_secs(1);
            let expected: [u8; 15] = std::array::from_fn(|i| u8::from(pressed == Some(i)));
            loop {
                update();
                let buttons: [u8; 15] = std::array::from_fn(|i| button(controller, i as c_int));
                let axes: [i16; 6] = std::array::from_fn(|i| axis(controller, i as c_int));
                if buttons == expected && axes.iter().zip(sticks).all(|(&x, y)| x.abs_diff(y) <= 1) { break; }
                assert!(Instant::now() < end, "{frame:?} expected {expected:?}/{sticks:?}, got {buttons:?}/{axes:?}");
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        check(Frame::default(), None, [0; 6]);
        // HallJoy bit order -> SDL_GameControllerButton (A B X Y Back Guide
        // Start L3 R3 LB RB Up Down Left Right).
        for (i, dst) in [0, 1, 2, 3, 9, 10, 4, 6, 5, 7, 8, 11, 12, 13, 14].into_iter().enumerate() {
            check(Frame { buttons: 1 << i, ..Frame::default() }, Some(dst), [0; 6]);
            check(Frame::default(), None, [0; 6]);
        }
        // Poll state independently of the SDL event queue. Some versions
        // accept a first mid-range sample as the axis calibration point
        // without posting SDL_CONTROLLERAXISMOTION to event-only clients.
        flush(CONTROLLER_AXIS);
        check(Frame { triggers: [0, 128], ..Default::default() }, None, [0, 0, 0, 0, 0, scaled(128)]);
        let first = queued(CONTROLLER_AXIS);
        flush(CONTROLLER_AXIS);
        check(Frame { triggers: [0, 255], ..Default::default() }, None, [0, 0, 0, 0, 0, 32767]);
        assert_ne!(queued(CONTROLLER_AXIS), 0);
        check(Frame::default(), None, [0; 6]);
        check(Frame { triggers: [255, 0], ..Default::default() }, None, [0, 0, 0, 0, 32767, 0]);
        check(Frame::default(), None, [0; 6]);
        for level in 0..=u8::MAX {
            let other = u8::MAX - level;
            check(Frame { triggers: [level, other], ..Default::default() },
                None, [0, 0, 0, 0, scaled(level), scaled(other)]);
        }
        check(Frame::default(), None, [0; 6]);
        eprintln!("SDL_TRIGGER_CHECK=PASS levels=256 first_half_event={first} first_tiny={initial_tiny}");
        check(Frame { buttons: 0, axes: [i16::MIN, i16::MAX, i16::MAX, i16::MIN], triggers: [255, 0] },
            None, [-32768, -32768, 32767, 32767, 32767, 0]);
        check(Frame { buttons: 0, axes: [14321, -12121, -18101, 7432], triggers: [0, 255] },
            None, [14321, 12121, -18101, -7432, 0, 32767]);
        check(Frame::default(), None, [0; 6]);
        close(controller);
        quit(CONTROLLER);
        libc::dlclose(lib);
    }
}
