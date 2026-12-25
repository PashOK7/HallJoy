use std::{fmt::Write, fs, path::Path};

pub fn write_catalog(target: &Path) {
    let path = "../../third_party/UniversalAnalogPluginFixed/halljoy_drunkdeer_maps.h";
    println!("cargo:rerun-if-changed={path}");
    let header = fs::read_to_string(path).expect("read DrunkDeer position maps");
    let path = "../HallJoyProject/HallJoy/drunkdeer_rust_backend.cpp";
    println!("cargo:rerun-if-changed={path}");
    let backend = fs::read_to_string(path).expect("read DrunkDeer Antler position map");
    let mut output = String::new();
    for (name, source) in [
        ("A75Ansi", &header),
        ("A75Pro", &header),
        ("A75Iso", &header),
        ("G60", &header),
        ("G65", &header),
        ("G75Ansi", &header),
        ("G75Jis", &header),
        ("A75MasterMap", &backend),
    ] {
        let map = super::rows(source, &format!("k{name} = {{"));
        let keys = super::numbers(map.trim().trim_end_matches(','));
        assert_eq!(keys.len(), 126);
        assert!(keys.iter().all(|&key| key < 0x484));
        writeln!(
            output,
            "#[allow(non_upper_case_globals)]\nconst {name}: [u16; 126] = {keys:?};"
        )
        .unwrap();
    }
    fs::write(target.join("drunkdeer_catalog.rs"), output).expect("write DrunkDeer Rust catalog");
}
