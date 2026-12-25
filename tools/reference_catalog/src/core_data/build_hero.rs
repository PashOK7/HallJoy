use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    fs,
    path::Path,
};

fn load(name: &str) -> String {
    let path = format!("../HallJoyProject/HallJoy/{name}");
    println!("cargo:rerun-if-changed={path}");
    fs::read_to_string(path).expect("AULA HERO source catalog")
}

fn array<'a>(source: &'a str, marker: &str) -> &'a str {
    source
        .split_once(marker)
        .unwrap()
        .1
        .split_once("};")
        .unwrap()
        .0
}

fn number(text: &str) -> u64 {
    let text = text.trim().trim_end_matches("ull");
    if let Some(hex) = text.strip_prefix("0x") {
        u64::from_str_radix(hex, 16).unwrap()
    } else {
        text.parse().unwrap()
    }
}

pub fn write_catalog(target: &Path) {
    let family = load("aula_hero_family.h");
    let factory = load("aula_hero84he_factory.h");
    let mut keys_per_model = BTreeMap::new();
    let mut output = String::new();
    for (symbol, rows, expected) in [
        ("HERO84", array(&factory, "factory{{"), 84),
        ("HERO68", array(&family, "keys68[] = {"), 68),
        ("HERO99", array(&family, "keys99[] = {"), 101),
    ] {
        let positions: BTreeMap<_, _> = rows
            .lines()
            .filter_map(|line| {
                let fields = line.trim().strip_prefix('{')?.strip_suffix("},").unwrap();
                let (position, hid) = fields.split_once(',').unwrap();
                Some((number(position), number(hid)))
            })
            .collect();
        assert_eq!(positions.len(), expected);
        assert!(
            positions
                .keys()
                .all(|&position| (1..=255).contains(&position))
        );
        assert!(
            positions
                .values()
                .all(|&key| (4..=0xe7).contains(&key) || key == 0x409)
        );
        let positions: Vec<_> = positions.into_iter().collect();
        keys_per_model.insert(symbol, positions);
        writeln!(
            output,
            "static {symbol}: &[(u8, u16)] = &{:?};",
            keys_per_model[symbol]
        )
        .unwrap();
    }
    output.push_str("static MODELS: &[Model] = &[\n");
    let mut uuids = BTreeSet::new();
    for row in array(&family, "models[] = {")
        .lines()
        .filter(|line| !line.trim().is_empty())
    {
        let row = row
            .trim()
            .strip_prefix('{')
            .unwrap()
            .strip_suffix("},")
            .unwrap();
        let (prefix, rest) = row.split_once(", L\"").unwrap();
        let (uuid, _) = prefix.split_once(',').unwrap();
        let uuid = number(uuid);
        let (name, keys) = rest.split_once("\", ").unwrap();
        let symbol = match keys {
            "hero84::factory" => "HERO84",
            "keys68" => "HERO68",
            "keys99" => "HERO99",
            _ => panic!("unknown AULA HERO matrix {keys}"),
        };
        assert!(uuids.insert(uuid));
        writeln!(
            output,
            "Model {{ uuid: {uuid}, name: {name:?}, keys: {symbol} }},"
        )
        .unwrap();
    }
    assert!(uuids.contains(&0x110000000005));
    output.push_str("];\n");
    fs::write(target.join("hero_catalog.rs"), output).expect("write HERO catalog");
}
