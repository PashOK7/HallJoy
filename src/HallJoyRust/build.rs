//! Compile only the editable user-facing compatibility notices. All board
//! tables and layouts are Rust data shared by every target.
#[cfg(feature = "portable-hid-catalog")]
mod build_notices;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(feature = "portable-hid-catalog")]
    {
        println!("cargo:rerun-if-changed=build_notices.rs");
        println!("cargo:rerun-if-changed=catalog/layout_tokens.rs");
        let tokens: &[(&str, u64)] = &include!("catalog/layout_tokens.rs");
        let target = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        build_notices::write(&target, tokens.to_vec());
    }
}
