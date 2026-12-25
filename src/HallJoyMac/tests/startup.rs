//! Native CLI test. No display, input capture, HID open or virtual output.
#![cfg(target_os = "macos")]

use std::process::Command;

fn run(arg: &str) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_HallJoy"))
        .arg(arg)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{arg} failed with {}",
        output.status
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn native_version_help_and_passive_metadata() {
    let version = env!("HALLJOY_VERSION");
    let arch = std::env::consts::ARCH;
    assert_eq!(
        run("--version").trim(),
        format!("HallJoy {version} (macOS {arch})")
    );
    let help = run("--help");
    assert!(help.contains("--diagnose") && !help.contains("--k4-onboard"));
    let report = run("--diagnose");
    assert!(report.starts_with(&format!("HallJoy {version} macOS {arch} metadata_only=1")));
    assert!(report.contains("virtual_hid=unchecked"));
    assert!(report.contains(&format!("desktop={} ", cfg!(feature = "desktop") as u8)));
    assert!(
        report
            .lines()
            .filter(|line| line.starts_with("vid="))
            .count()
            <= 256
    );
    for line in report.lines().filter(|line| line.starts_with("vid=")) {
        let names = line
            .split_ascii_whitespace()
            .map(|field| field.split_once('=').unwrap().0)
            .collect::<Vec<_>>();
        assert_eq!(names, ["vid", "pid", "interface", "iokit", "descriptor"]);
    }
}
