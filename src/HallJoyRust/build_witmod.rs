use std::{fmt::Write, fs, path::Path};

pub fn write_catalog(target: &Path) {
    let mut output = String::new();
    for (file, marker, name) in [
        ("irok_na87_factory.h", ">,6> rows{{", "NA87_FACTORY"),
        (
            "irok_hz94_profile.h",
            "PositionToHid kFactoryMap{",
            "HZ94_FACTORY",
        ),
        (
            "irok_viper_profile.h",
            "PositionToHid kFactoryMap{",
            "VIPER_FACTORY",
        ),
    ] {
        let path = format!("../HallJoyProject/HallJoy/{file}");
        println!("cargo:rerun-if-changed={path}");
        let header = fs::read_to_string(path).expect("read Witmod factory map");
        let body = super::rows(&header, marker);
        let keys: Vec<u8> = body
            .split(|c: char| c.is_whitespace() || matches!(c, '{' | '}' | ','))
            .filter(|value| !value.is_empty())
            .map(|value| u8::from_str_radix(value.strip_prefix("0x").unwrap(), 16).unwrap())
            .collect();
        assert_eq!(keys.len(), 132);
        assert!(keys.contains(&4) && keys.contains(&7) && keys.contains(&0xfa));
        writeln!(output, "const {name}: [u8; 132] = {keys:?};").unwrap();
    }
    fs::write(target.join("witmod_factory.rs"), output).expect("write Witmod catalog");
}
