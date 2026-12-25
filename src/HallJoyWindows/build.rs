#[path = "../HallJoyApp/build.rs"]
mod common;
mod build_resources;
#[cfg(all(windows, feature = "desktop"))]
mod build_shaders;

fn main() {
    common::main();
    #[cfg(all(windows, feature = "desktop"))]
    build_shaders::build();
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=build_resources.rs");
    let number = std::fs::read_to_string("../HallJoyApp/VERSION").expect("read HallJoy version");
    build_resources::link(number.trim());
}
