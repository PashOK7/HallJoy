use std::{collections::BTreeMap, fmt::Write, fs, path::Path};

fn hex(s: &str) -> u16 {
    u16::from_str_radix(s.trim().strip_prefix("0x").expect("hex key"), 16).expect("USB or HID code")
}

pub fn write_catalog(target: &Path) {
    let path = "../HallJoyProject/HallJoy/keychron_far_maps.h";
    println!("cargo:rerun-if-changed={path}");
    let catalog = fs::read_to_string(path).expect("read Keychron FAR catalog");
    let (matrices, profiles) = catalog
        .split_once("inline constexpr Model models[] = {")
        .expect("Keychron profile table");
    let mut maps = BTreeMap::new();
    for array in matrices.split("inline constexpr std::uint16_t ").skip(1) {
        let (name, body) = array
            .split_once("[] = {")
            .expect("Keychron matrix declaration");
        let (body, _) = body.split_once("};").expect("Keychron matrix terminator");
        let keys: Vec<_> = body
            .trim()
            .trim_end_matches(',')
            .split(',')
            .map(hex)
            .collect();
        assert!(maps.insert(name, keys).is_none());
    }
    let (profiles, _) = profiles
        .split_once("};")
        .expect("Keychron catalog terminator");
    let identities_path = "../HallJoyProject/HallJoy/keychron_layout_identities.h";
    println!("cargo:rerun-if-changed={identities_path}");
    let identities = fs::read_to_string(identities_path).expect("read Keychron layout identities");
    let mut presets = BTreeMap::new();
    for row in identities.lines().map(str::trim).filter(|row| row.starts_with("{0x")) {
        let row = row.strip_prefix('{').and_then(|row| row.strip_suffix("},"))
            .expect("Keychron layout identity");
        let fields: Vec<_> = row.splitn(4, ',').collect();
        let [pid, rows, columns, name] = fields.as_slice() else {
            panic!("Invalid Keychron layout identity");
        };
        let name = name.strip_prefix("L\"").and_then(|s| s.strip_suffix('"'))
            .expect("Keychron layout preset name");
        let id = (0x3434, hex(pid));
        assert!(presets.insert(id, (rows.parse::<u8>().unwrap(), columns.parse::<u8>().unwrap(), name)).is_none());
    }
    // Same exact matches as first_run_layout.h for the separate Lemokey vendor.
    presets.insert((0x362d, 0x0610), (6, 15, "Lemokey P1 HE ANSI"));
    presets.insert((0x362d, 0x0611), (6, 15, "Lemokey P1 HE ISO"));

    let mut output = String::new();
    let mut models = BTreeMap::new();
    for (index, row) in profiles
        .lines()
        .filter(|row| !row.trim().is_empty())
        .enumerate()
    {
        let row = row
            .trim()
            .strip_prefix('{')
            .and_then(|row| row.strip_suffix("},"))
            .expect("Keychron profile entry");
        let fields: Vec<_> = row.split(',').map(str::trim).collect();
        let [vid, pid, rows, columns, far_only, map] = fields.as_slice() else {
            panic!("Invalid Keychron profile")
        };
        let (rows, columns): (u8, u8) = (rows.parse().unwrap(), columns.parse().unwrap());
        let id = (hex(vid), hex(pid));
        let far_only: bool = far_only.parse().unwrap();
        let keys = &maps[*map];
        assert_eq!(keys.len(), usize::from(rows) * usize::from(columns));
        assert!(keys.len() <= 132 && keys.iter().all(|&key| key < 0x484));
        writeln!(output, "static MAP_{index}: &[u16] = &{keys:?};").unwrap();
        let (layout_rows, layout_columns, layout) = presets[&id];
        assert_eq!((rows, columns), (layout_rows, layout_columns), "layout geometry for {id:x?}");
        assert!(models.insert(id, format!("Model {{ id: {id:?}, rows: {rows}, columns: {columns}, far_only: {far_only}, hids: MAP_{index}, layout: {layout:?} }}")).is_none());
    }
    assert!(!models.is_empty());
    output.push_str("static MODELS: &[Model] = &[\n");
    for model in models.values() {
        writeln!(output, "{model},").unwrap();
    }
    output.push_str("];\n");
    fs::write(target.join("keychron_catalog.rs"), output).expect("write Keychron Rust catalog");
}
