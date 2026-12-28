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
        write_languages(&target);
    }
}

/// Turn each `catalog/languages/<code>.json` into a table sorted by its key.
#[cfg(feature = "portable-hid-catalog")]
fn write_languages(target: &std::path::Path) {
    const SOURCE: &str = "catalog/languages";
    // The pack list is explicit in language.rs. Watch regular files only (Linux staging).
    let target = target.join("languages");
    std::fs::create_dir_all(&target).unwrap();
    for entry in std::fs::read_dir(SOURCE).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|kind| kind != "json") { continue; }
        println!("cargo:rerun-if-changed={}", path.display());
        let text = std::fs::read_to_string(&path).unwrap();
        let pack: std::collections::BTreeMap<String, String> = serde_json::from_str(&text)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let rows: Vec<_> = pack.iter().collect();
        let name = path.with_extension("rs");
        std::fs::write(target.join(name.file_name().unwrap()), format!("&{rows:?}")).unwrap();
    }
}
