use std::{collections::BTreeMap, fmt::Write, fs, path::Path};

pub fn write_catalog(target: &Path) {
    let path = "../HallJoyProject/HallJoy/rongyuan_snapshot_protocol.h";
    println!("cargo:rerun-if-changed={path}");
    let header = fs::read_to_string(path).expect("read RongYuan Snapshot catalog");
    let (tables, _) = header.split_once("struct Model {").unwrap();
    let mut maps = BTreeMap::new();
    for declaration in tables.split("inline constexpr Matrix kMatrix").skip(1) {
        let (name, body) = declaration.split_once(" = {").unwrap();
        let body = body.split_once("};").unwrap().0;
        let bytes: Vec<u8> = body
            .split(|c: char| c.is_whitespace() || matches!(c, '{' | '}' | ','))
            .filter(|value| !value.is_empty())
            .map(|value| value.parse().unwrap())
            .collect();
        assert_eq!(bytes.len(), 512);
        let mut keys = [0u16; 128];
        for (key, entry) in keys.iter_mut().zip(bytes.chunks_exact(4)) {
            *key = match entry {
                [0, 0, hid, 0] => u16::from(*hid),
                [10, 1, ..] => 0x409,
                _ => 0,
            };
        }
        assert!(keys.contains(&4) && keys.contains(&7));
        maps.insert(name, keys);
    }
    let mut output = String::from("static MODELS: &[Model] = &[\n");
    let mut count = 0;
    for row in super::rows(&header, "Model kModels[] = {").lines() {
        let Some(row) = row.trim().strip_prefix('{') else {
            continue;
        };
        let row = row.trim_end_matches(',').trim_end_matches('}');
        let [board, _layout, _, _name, rest]: [&str; 5] =
            row.split('"').collect::<Vec<_>>().try_into().unwrap();
        let board: u32 = board.trim().trim_end_matches(',').parse().unwrap();
        let mut rest = rest.trim_start_matches(',').split(',').map(str::trim);
        let range: u32 = rest.next().unwrap().parse().unwrap();
        let map_name = rest.next().unwrap().strip_prefix("&kMatrix").unwrap();
        let pid = rest.next().map_or(0x5030, |field| {
            u16::from_str_radix(field.strip_prefix("0x").unwrap(), 16).unwrap()
        });
        assert!(rest.next().is_none());
        let keys = maps[map_name];
        if board == 1674 {
            assert!(keys[115..].iter().all(|&key| key == 0));
        }
        writeln!(
            output,
            "Model {{ board: {board}, pid: {pid}, range_um: {range}, factory: &{keys:?} }},"
        )
        .unwrap();
        count += 1;
    }
    assert_eq!(count, 8);
    output.push_str("];\n");
    fs::write(target.join("rongyuan_snapshot_catalog.rs"), output).expect("write Snapshot catalog");
}
