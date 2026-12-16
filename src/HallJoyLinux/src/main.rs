#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(any(target_os = "linux", test))]
mod descriptor;
#[cfg(all(target_os = "linux", feature = "desktop"))]
mod autostart;
#[cfg(all(target_os = "linux", feature = "desktop"))]
mod desktop;
#[cfg(all(target_os = "linux", feature = "desktop"))]
mod layouts;
#[cfg(target_os = "linux")]
mod platform;
#[cfg(target_os = "linux")]
mod profiles;
#[cfg(any(target_os = "linux", test))]
mod rongyuan;
#[cfg(any(target_os = "linux", test))]
mod route;
#[cfg(all(target_os = "linux", feature = "desktop"))]
mod store;

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    if let Err(error) = run() {
        eprintln!("HallJoy Linux: {error}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(target_os = "linux")]
fn run() -> std::io::Result<()> {
    use platform::Source;
    let mut args = std::env::args_os().skip(1);
    let mut source = Source::Auto;
    let mut startup = false;
    let mut profile = None;
    let mut headless = !cfg!(feature = "desktop");
    let mut bindings = None;
    let usage = || {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Usage: halljoy-linux [--headless | --startup] [--profile <settings.ini>] [--bindings <bindings.ini>] [--k4 | --k4-onboard | --hator65]",
        )
    };
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--headless") if !startup => headless = true,
            Some("--startup") if !headless => startup = true,
            Some("--k4-onboard") if matches!(source, Source::Auto) => source = Source::K4Onboard,
            Some("--k4") if matches!(source, Source::Auto) => source = Source::K4,
            Some("--hator65") if matches!(source, Source::Auto) => source = Source::Hator,
            Some("--profile") if profile.is_none() => {
                profile = Some(args.next().ok_or_else(usage)?.into())
            }
            Some("--bindings") if bindings.is_none() => {
                bindings = Some(args.next().ok_or_else(usage)?.into())
            }
            Some("--help") => {
                println!("{}", usage());
                return Ok(());
            }
            _ => return Err(usage()),
        }
    }
    if !headless {
        #[cfg(feature = "desktop")]
        return desktop::run(source, profile, bindings, startup);
    }
    platform::run(source, profiles::load(profile, bindings)?)
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("This internal HallJoy runner requires Linux.");
    std::process::exit(1);
}
