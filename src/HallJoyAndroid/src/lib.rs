//! Android hosts the same Rust engine, profiles, editors and renderer as the desktop.
#![deny(unsafe_op_in_unsafe_fn)]
#![cfg(target_os = "android")]

mod callbacks;
use halljoy_mapping::descriptor;
#[path = "../../HallJoyApp/src/desktop.rs"]
mod desktop;
mod devices;
mod display_input;
mod documents;
mod egl;
mod events;
mod gles;
mod host;
mod ime;
#[path = "../../HallJoyApp/src/layouts.rs"]
mod layouts;
#[path = "../../HallJoyApp/src/platform/mod.rs"]
mod platform;
#[path = "../../HallJoyApp/src/profiles.rs"]
mod profiles;
use halljoy_mapping::rongyuan_stream as rongyuan;
use halljoy_mapping::route;
mod services;
#[path = "../../HallJoyApp/src/store.rs"]
mod store;
mod usb;
mod usb_io;
mod usb_manager;

const OS_NAME: &str = "Android";

#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    let Some(_session) = host::Session::new(app) else {
        return;
    };
    host::stage(concat!("activity begin ", env!("HALLJOY_VERSION")));
    if let Err(error) = desktop::run(platform::Source::Auto, None, None, false) {
        host::stage(&format!(
            "activity failed {:?} errno={}",
            error.kind(),
            error.raw_os_error().unwrap_or_default()
        ));
    }
    host::stage("activity end");
}
