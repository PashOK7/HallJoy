#![cfg_attr(all(halljoy_windows, not(test), feature = "desktop"), windows_subsystem = "windows")]
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(any(target_os = "linux", target_os = "macos", halljoy_windows, test))]
use halljoy_mapping::descriptor;
#[cfg(all(any(target_os = "linux", target_os = "macos", halljoy_windows), feature = "desktop"))]
#[cfg_attr(target_os = "macos", path = "../../HallJoyMac/src/autostart.rs")]
#[cfg_attr(target_os = "linux", path = "../../HallJoyLinux/src/autostart.rs")]
#[cfg_attr(windows, path = "../../HallJoyWindows/src/autostart.rs")]
mod autostart;
#[cfg(halljoy_windows)]
#[path = "../../HallJoyWindows/src/os.rs"]
mod os;
#[cfg(all(any(target_os = "linux", target_os = "macos", halljoy_windows), feature = "desktop"))]
mod desktop;
#[cfg(all(any(target_os = "linux", target_os = "macos", halljoy_windows), feature = "desktop"))]
mod layouts;
#[cfg(any(target_os = "linux", target_os = "macos", halljoy_windows))]
mod platform;
#[cfg(all(target_os = "macos", feature = "desktop"))]
#[path = "../../HallJoyMac/src/key_codes.rs"]
mod key_codes;
#[cfg(any(target_os = "linux", target_os = "macos", halljoy_windows))]
mod profiles;
#[cfg(any(target_os = "linux", target_os = "macos", halljoy_windows, test))]
use halljoy_mapping::rongyuan_stream as rongyuan;
#[cfg(any(target_os = "linux", target_os = "macos", halljoy_windows, test))]
use halljoy_mapping::route;
#[cfg(all(any(target_os = "linux", target_os = "macos", halljoy_windows), feature = "desktop"))]
mod store;

#[cfg(all(any(target_os = "macos", halljoy_windows), feature = "desktop"))]
fn native_wayland() -> bool { false }

#[cfg(target_os = "linux")]
fn native_wayland() -> bool {
    // Match winit's backend selection when DISPLAY is also set (XWayland).
    ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"].iter()
        .any(|key| std::env::var(key).is_ok_and(|value| !value.is_empty()))
}

#[cfg(target_os = "linux")]
const OS_NAME: &str = "Linux";
#[cfg(target_os = "macos")]
const OS_NAME: &str = "macOS";
#[cfg(halljoy_windows)]
const OS_NAME: &str = "Windows";

#[cfg(any(target_os = "linux", target_os = "macos", halljoy_windows))]
fn main() -> std::process::ExitCode {
    let result = run();
    // run() has released the single-instance lock before starting a replacement.
    #[cfg(feature = "desktop")]
    let result = result.and_then(|_| desktop::restart_if_requested());
    if let Err(error) = result {
        eprintln!("HallJoy {OS_NAME}: {error}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(any(target_os = "linux", target_os = "macos", halljoy_windows))]
fn run() -> std::io::Result<()> {
    use platform::Source;
    if std::env::args_os().len()==2 {
        match std::env::args_os().nth(1).as_deref().and_then(std::ffi::OsStr::to_str) {
            Some("--halljoy-typing-guard")=>return platform::typing_child(),
            Some("--halljoy-test-typing-peer")=>return platform::typing_fixture_peer(),
            Some("--halljoy-test-typing-guard")=>{
                platform::qualify_typing_guard()?;
                println!("TYPING_GUARD=PASS cases=8 hardware_opened=0");
                return Ok(());
            }
            _=>{}
        }
    }
    #[cfg(windows)]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--halljoy-pad-output")) {
        return platform::pad_child();
    }
    #[cfg(windows)]
    crate::os::attach_console();
    let mut args = std::env::args_os().skip(1);
    #[cfg(all(windows, feature = "desktop"))]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--halljoy-test-data-root")) {
        return desktop::isolated::startup(args.collect());
    }
    if args.len() == 1 && let Some(flag) = std::env::args_os().nth(1)
        && let Some(check) = flag.to_str().and_then(halljoy_mapping::qualification::run)
    {
        #[cfg(all(feature="desktop",any(windows,target_os="linux")))]
        if flag == "--halljoy-require-k4-onboard" {
            platform::release_catalog::onboard()?;
        }
        println!("{}", check?);
        return Ok(());
    }
    #[cfg(feature = "desktop")]
    if args.len()==1 && std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new("--halljoy-require-full-catalog")) {
        platform::release_catalog::full()?;
        println!("HALLJOY_CATALOG=PASS");
        return Ok(());
    }
    #[cfg(feature = "desktop")]
    if args.len() == 1 && std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new("--halljoy-test-midi-rust")) {
        desktop::midi::verify()?;
        println!("HALLJOY_MIDI=PASS");
        return Ok(());
    }
    #[cfg(feature = "desktop")]
    if args.len() == 1 && std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new("--halljoy-support-self-test")) {
        desktop::support_checks::check()?;
        println!("HALLJOY_SUPPORT=PASS");
        return Ok(());
    }
    #[cfg(all(windows, feature = "desktop"))]
    if args.len() == 1 && std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new("--halljoy-require-no-uap")) {
        crate::os::resources::require_native_image()?;
        println!("NATIVE_IMAGE=PASS");
        return Ok(());
    }
    #[cfg(all(windows,feature="desktop"))]
    if args.len()==1 && std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new("--halljoy-verify-embedded-vigem-installer")) {
        crate::os::resources::verify()?;
        println!("EMBEDDED_VIGEM=PASS");
        return Ok(());
    }
    #[cfg(feature = "desktop")]
    if args.len()==1 && std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new("--halljoy-test-rust-licenses")) {
        desktop::legal::verify()?;
        println!("HALLJOY_LEGAL_VIEWER=PASS");
        return Ok(());
    }
    #[cfg(feature = "desktop")]
    if args.len()==1 && std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new("--halljoy-test-crash-report")) {
        return desktop::crash::verify();
    }
    #[cfg(feature = "desktop")]
    if args.len()==1 && std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new("--halljoy-test-profile-transactions")) {
        return desktop::transactions::verify();
    }
    #[cfg(feature = "desktop")]
    if args.len() == 1 {
        match std::env::args_os().nth(1).as_deref().and_then(std::ffi::OsStr::to_str) {
            Some("--halljoy-test-rust-resize") => return desktop::isolated::verify_resize(),
            Some("--halljoy-test-rust-page-cache") => return desktop::isolated::verify_page_cache(),
            _ => {}
        }
    }
    #[cfg(feature = "desktop")]
    if args.len()==1 && std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new("--halljoy-test-rust-ui")) {
        desktop::isolated::verify()?;
        println!("HALLJOY_UI=PASS");
        return Ok(());
    }
    #[cfg(all(windows,feature="desktop"))]
    if args.len()==2 && std::env::args_os().nth(1).as_deref()
        ==Some(std::ffi::OsStr::new("--halljoy-test-rust-overlay-server")){
        let port=args.nth(1).and_then(|v|v.to_str()?.parse::<u16>().ok())
            .ok_or(std::io::ErrorKind::InvalidInput)?;
        return desktop::isolated::verify_overlay(port);
    }
    #[cfg(feature="desktop")]
    if args.len()==1 && std::env::args_os().nth(1).as_deref()
        ==Some(std::ffi::OsStr::new("--halljoy-test-layout-catalog")){
        use std::io::Write;
        let mut out=std::io::BufWriter::new(std::io::stdout().lock());
        layouts::inventory(&mut out)?;
        return out.flush();
    }
    let mut source = Source::Auto;
    let mut startup = false;
    let mut profile = None;
    let mut headless = !cfg!(feature = "desktop");
    let mut bindings = None;
    let usage = || {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            #[cfg(halljoy_windows)]
            "Usage: HallJoy.exe [--help | --version | --diagnose]\n       HallJoy.exe [--headless | --startup] [--profile <settings.ini>] [--bindings <bindings.ini>] [--k4 | --k4-onboard | --hator65]",
            #[cfg(target_os = "macos")]
            "Usage: HallJoy [--help | --version | --diagnose]\n       HallJoy [--headless | --startup] [--profile <settings.ini>] [--bindings <bindings.ini>] [--k4 | --hator65]",
            #[cfg(target_os = "linux")]
            "Usage: halljoy-linux [--help | --version | --diagnose | --print-hid-rule VVVV:PPPP:II]\n       halljoy-linux [--headless | --startup] [--profile <settings.ini>] [--bindings <bindings.ini>] [--k4 | --k4-onboard | --hator65]",
        )
    };
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--headless") if !startup => headless = true,
            Some("--startup") if !headless => startup = true,
            #[cfg(windows)]
            Some("--windows-startup") if !headless => startup = true,
            #[cfg(any(target_os = "linux", windows))]
            Some("--k4-onboard") if matches!(source, Source::Auto) => source = Source::K4Onboard,
            Some("--k4") if matches!(source, Source::Auto) => source = Source::K4,
            Some("--hator65") if matches!(source, Source::Auto) => source = Source::Hator,
            Some("--profile") if profile.is_none() => {
                profile = Some(args.next().ok_or_else(usage)?.into())
            }
            Some("--bindings") if bindings.is_none() => {
                bindings = Some(args.next().ok_or_else(usage)?.into())
            }
            Some("--version") => {
                println!("HallJoy {} ({OS_NAME} {})", env!("HALLJOY_VERSION"), std::env::consts::ARCH);
                return Ok(());
            }
            Some("--diagnose") => return platform::diagnose(),
            #[cfg(target_os = "linux")]
            Some("--print-hid-rule") => {
                let selector = args.next().ok_or_else(usage)?;
                if args.next().is_some() { return Err(usage()); }
                return platform::print_rule(selector.to_str().ok_or_else(usage)?);
            }
            Some("--help") => {
                println!("{}", usage());
                return Ok(());
            }
            _ => return Err(usage()),
        }
    }
    #[cfg(windows)]
    let Some(_instance) = halljoy_mapping::windows_host::Instance::acquire().inspect_err(|_e| {
        #[cfg(feature = "desktop")]
        if !headless { crate::os::actions::fatal(&_e.to_string()); }
    })? else {
        #[cfg(feature = "desktop")]
        if !startup && !headless { desktop::activate_existing(); }
        return Ok(());
    };
    if !headless {
        #[cfg(feature = "desktop")]
        return desktop::run(source, profile, bindings, startup).inspect_err(|_error| {
            #[cfg(windows)]
            crate::os::actions::fatal(&_error.to_string());
        });
    }
    platform::run(source, profiles::load(profile, bindings)?)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", halljoy_windows)))]
fn main() {
    eprintln!("This desktop runner requires Linux or macOS.");
    std::process::exit(1);
}
