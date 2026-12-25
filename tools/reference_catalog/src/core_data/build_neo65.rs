use std::{fmt::Write, fs, path::Path};

pub fn write_catalog(target: &Path) {
    let path = "../HallJoyProject/HallJoy/neo65_protocol.h";
    println!("cargo:rerun-if-changed={path}");
    let source = fs::read_to_string(path).expect("read Neo65 factory maps");
    let mut output = String::new();
    for (symbol, source_name) in [("ANSI", "kAnsiMap"), ("ISO", "kIsoMap")] {
        let declaration = format!("Matrix {source_name}={{");
        let (_, values) = source.split_once(declaration.as_str()).unwrap();
        let (values, _) = values.split_once("};").unwrap();
        let keys: Vec<u16> = values
            .split(',')
            .map(|value| value.trim().parse().unwrap())
            .collect();
        assert_eq!(keys.len(), 80);
        assert!(keys.iter().all(|&key| key < 0x484));
        writeln!(output, "static {symbol}: [u16; SLOTS] = {keys:?};").unwrap();
    }
    fs::write(target.join("neo65_catalog.rs"), output).expect("write Neo65 Rust catalog");
}
