use std::{env, fs};

pub fn main() {
    println!("cargo:rerun-if-changed=../HallJoyApp/build.rs");
    println!("cargo:rustc-check-cfg=cfg(halljoy_windows)");
    if env::var("CARGO_PKG_NAME").as_deref() == Ok("halljoy-windows") {
        assert_eq!(env::var("CARGO_CFG_TARGET_OS").as_deref(), Ok("windows"));
        println!("cargo:rustc-cfg=halljoy_windows");
    }
    const VERSION: &str = "../HallJoyApp/VERSION";
    println!("cargo:rerun-if-changed={VERSION}");
    let version = fs::read_to_string(VERSION).expect("read HallJoy version");
    let full = version.trim();
    assert!(full.split('.').count() == 4 && full.split('.').all(|part| part.parse::<u16>().is_ok()));
    println!("cargo:rustc-env=HALLJOY_VERSION={full}");
}
