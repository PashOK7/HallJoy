use std::{fmt::Write, fs, path::Path};

pub fn write_catalog(target: &Path) {
    let path = "../HallJoyProject/HallJoy/generated/ipi_models.h";
    println!("cargo:rerun-if-changed={path}");
    let header = fs::read_to_string(path).expect("read addressed BY model catalog");
    let mut output = String::new();
    for line in header
        .lines()
        .filter(|line| line.starts_with("inline constexpr std::uint8_t ids_"))
    {
        let (prefix, values) = line.split_once("[] = {").unwrap();
        let uuid = prefix.split_once("ids_").unwrap().1;
        let uuid = u64::from_str_radix(uuid, 16).unwrap();
        writeln!(
            output,
            "    (0x{uuid:012x}, &[{}]),",
            values.strip_suffix("};").unwrap()
        )
        .unwrap();
    }
    assert!(output.lines().count() >= 10);
    fs::write(target.join("ipi_catalog.rs"), format!("&[\n{output}]")).unwrap();

    let path = "../HallJoyProject/HallJoy/addressed_analog_backend.cpp";
    println!("cargo:rerun-if-changed={path}");
    let source = fs::read_to_string(path).expect("read legacy addressed map");
    let table = source
        .split_once("kCanonicalKeys = {{")
        .unwrap()
        .1
        .split_once("}};")
        .unwrap()
        .0;
    let mut keys = [0u16; 256];
    let mut ids = Vec::new();
    for entry in table.split('{').skip(1) {
        let fields = entry.split_once('}').unwrap().0;
        let (id, key) = fields.split_once(',').unwrap();
        let hex = |field: &str| {
            u16::from_str_radix(field.trim().strip_prefix("0x").unwrap(), 16).unwrap()
        };
        let id = hex(id);
        assert!(!ids.contains(&id));
        ids.push(id);
        keys[usize::from(id)] = hex(key);
    }
    assert_eq!(ids.len(), 82);
    fs::write(target.join("ipi_legacy.rs"), format!("({ids:?}, {keys:?})")).unwrap();

    let keys = header
        .split_once("factoryHids[] = {")
        .unwrap()
        .1
        .split_once("};")
        .unwrap()
        .0;
    fs::write(target.join("ipi_factory.rs"), format!("[{keys}]")).unwrap();
}
