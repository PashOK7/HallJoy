use std::{collections::BTreeSet, fmt::Write, fs, path::Path};

fn matrix(line: &str) -> Vec<u16> {
    let line = line.trim();
    let line = line.strip_prefix('{').expect("Shark matrix");
    let values: Vec<u16> = line
        .trim_end_matches([',', '}'])
        .split(',')
        .map(|value| value.trim().parse().expect("Shark factory usage"))
        .collect();
    assert_eq!(values.len(), 128);
    assert!(values.iter().all(|&value| value <= 255 || value == 0x409));
    values
}

pub fn write_catalog(target: &Path) {
    let path = "../HallJoyProject/HallJoy/attackshark_pro_native_model.h";
    println!("cargo:rerun-if-changed={path}");
    let header = fs::read_to_string(path).expect("Shark model catalog");
    let models = header
        .split_once("inline constexpr Profile Profiles[]={")
        .unwrap()
        .1
        .split_once("};")
        .unwrap()
        .0;
    let mut rows = models
        .lines()
        .map(str::trim)
        .filter(|row| !row.is_empty() && !row.starts_with("//"));
    let mut boards = BTreeSet::new();
    let mut output = String::from("static MODELS: &[Model] = &[\n");
    while let Some(row) = rows.next() {
        let row = row.strip_prefix('{').unwrap();
        let (fields, name) = row.split_once(",L\"").unwrap();
        let name = name.strip_suffix("\",").unwrap();
        let mut fields = fields.split(',');
        let board: u32 = fields.next().unwrap().parse().unwrap();
        let product =
            u16::from_str_radix(fields.next().unwrap().strip_prefix("0x").unwrap(), 16).unwrap();
        let fn_slot: usize = fields.next().unwrap().parse().unwrap();
        assert!(fields.next().is_none() && boards.insert(board));
        let factory = matrix(rows.next().unwrap());
        let layer = matrix(rows.next().unwrap());
        assert_eq!(factory[fn_slot], 0x409);
        let fourth_page = factory[96..]
            .iter()
            .chain(&layer[96..])
            .any(|&key| key != 0);
        writeln!(output, "Model {{ board: {board}, product: {product}, name: {name:?}, fn_slot: {fn_slot}, factory: {factory:?}, layer: {layer:?}, fourth_page: {fourth_page} }},").unwrap();
    }
    assert!(boards.contains(&2308) && boards.contains(&3743));
    output.push_str("];\n");
    fs::write(target.join("shark_catalog.rs"), output).expect("write Shark catalog");
}
