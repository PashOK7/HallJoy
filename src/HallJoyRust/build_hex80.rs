use std::{collections::BTreeMap, fmt::Write, fs, path::Path};

fn number(text: &str) -> u16 {
    let text = text.trim();
    match text.strip_prefix("0x") {
        Some(hex) => u16::from_str_radix(hex, 16),
        None => text.parse(),
    }
    .expect("Hex80 catalog numeric value")
}

pub fn write_catalog(target: &Path) {
    let base = "../HallJoyProject/HallJoy";
    let sources = ["hex80_protocol.h", "generated/atk_hex80_family.h"].map(|name| {
        let path = format!("{base}/{name}");
        println!("cargo:rerun-if-changed={path}");
        fs::read_to_string(path).expect("read Hex80 catalog")
    });
    let mut arrays = BTreeMap::new();
    let mut output = String::new();
    let mut products = BTreeMap::new();
    for source in &sources {
        for array in source.split("std::array<std::uint16_t,").skip(1) {
            let Some((_, rest)) = array.split_once('>') else {
                continue;
            };
            let Some((name, values)) = rest.split_once("{{") else {
                continue;
            };
            let name = name.trim();
            if !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
                continue;
            }
            let (values, _) = values.split_once("}}").expect("Hex80 array terminator");
            let values = values
                .lines()
                .map(|line| line.split("//").next().unwrap())
                .collect::<Vec<_>>()
                .join("\n");
            let values: Vec<_> = values
                .trim()
                .trim_end_matches(',')
                .split(',')
                .map(number)
                .collect();
            assert!(arrays.insert(name, values).is_none());
        }
        for model in source.split("constexpr Model ").skip(1) {
            let (_, rest) = model.split_once('{').expect("Hex80 model declaration");
            let (rest, _) = rest.split_once("};").expect("Hex80 model terminator");
            let fields: Vec<_> = rest.split(',').map(str::trim).collect();
            let [_, label, pids, _, slots, map, maximum, zone, recover, fallback @ ..] = fields.as_slice() else {
                panic!("Hex80 model field count")
            };
            let pids = &arrays[pids.strip_suffix(".data()").unwrap()];
            let keys = &arrays[map.strip_suffix(".data()").unwrap()];
            let slots = match *slots {
                "kTotalSlots" => 104,
                "kMad68V2Slots" => 75,
                numeric => number(numeric) as usize,
            };
            assert_eq!(keys.len(), slots);
            assert!(keys.iter().all(|&hid| hid < 0x484));
            let zone = if *zone == "kRawDeadzone" {
                8
            } else {
                number(zone)
            };
            let maximum = number(maximum);
            let recover: bool = recover.parse().unwrap();
            assert!(fallback.len() <= 1);
            let fallback = fallback.first().map_or(0, |value| number(value));
            let index = products.len();
            writeln!(output,"static MODEL_{index}: HexModel = HexModel {{ keys: &{keys:?}, maximum: {maximum}, zone: {zone}, fallback: {fallback}, recover: {recover}, layout: {label} }};").unwrap();
            for &pid in pids {
                assert!(
                    products.insert(pid, index).is_none(),
                    "duplicate Hex80 PID {pid:04x}"
                );
            }
        }
    }
    assert_eq!(
        products
            .values()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        18
    );
    output.push_str("static HEX_MODELS: &[(u16, &HexModel)] = &[\n");
    for (pid, index) in products {
        writeln!(output, "({pid}, &MODEL_{index}),").unwrap();
    }
    output.push_str("];\n");
    fs::write(target.join("hex80_catalog.rs"), output).expect("write Hex80 Rust catalog");
}
