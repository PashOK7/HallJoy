use std::{collections::BTreeMap, fmt::Write, fs, path::Path};

const SLOTS: usize = 6 * 22;

fn number(text: &str) -> u8 {
    let text = text.trim();
    match text.strip_prefix("0x") {
        Some(hex) => u8::from_str_radix(hex, 16),
        None => text.parse(),
    }
    .expect("W669 factory usage")
}

pub fn write_catalog(target: &Path) {
    let source = "../HallJoyProject/HallJoy/aula_w669_protocol.cpp";
    println!("cargo:rerun-if-changed={source}");
    let source = fs::read_to_string(source)
        .expect("read W669 factory catalog")
        .replace("\r\n", "\n");
    let mut maps = BTreeMap::<&str, [u8; SLOTS]>::new();
    for function in source.split("PositionToHid ").skip(1) {
        let (name, body) = function.split_once("() noexcept\n{").unwrap_or(("", ""));
        if !name.ends_with("FactoryMap") {
            continue;
        }
        let (body, _) = body.split_once("\n}").expect("W669 map end");
        let lines: Vec<_> = body
            .lines()
            .map(|line| line.split_once("//").map_or(line, |(code, _)| code).trim())
            .filter(|line| !line.is_empty())
            .collect();
        let map = if let Some(base) = lines[0].strip_prefix("auto map = ") {
            let mut map = maps[base.strip_suffix("();").expect("W669 base map")];
            let (last, assignments) = lines[1..].split_last().unwrap();
            assert_eq!(*last, "return map;");
            for line in assignments {
                let (slot, hid) = line
                    .strip_prefix("map[")
                    .and_then(|line| line.strip_suffix(';'))
                    .and_then(|line| line.split_once("] = "))
                    .expect("W669 map override");
                map[slot.parse::<usize>().unwrap()] = number(hid);
            }
            map
        } else {
            let body = lines.join(" ");
            body.strip_prefix("return {")
                .and_then(|line| line.strip_suffix("};"))
                .expect("W669 factory array")
                .split(',')
                .map(number)
                .collect::<Vec<_>>()
                .try_into()
                .expect("132 W669 positions")
        };
        assert!(maps.insert(name, map).is_none());
    }

    let (_, profiles) = source
        .split_once("PositionToHid FactoryMap(FactoryLayoutProfile")
        .unwrap();
    let (profiles, _) = profiles.split_once("\n}").unwrap();
    let mut output = String::new();
    let mut profile_indexes = BTreeMap::new();
    for (index, line) in profiles
        .lines()
        .filter_map(|line| line.trim().strip_prefix("case FactoryLayoutProfile::"))
        .enumerate()
    {
        let (profile, factory) = line.split_once(": return ").expect("W669 profile map");
        let factory = factory.strip_suffix("();").unwrap();
        writeln!(output, "static MAP_{index}: Matrix = {:?};", maps[factory]).unwrap();
        assert!(profile_indexes.insert(profile, index).is_none());
    }
    assert_eq!(profile_indexes.len(), maps.len());

    let (_, rules) = source.split_once("    if (is(\"").unwrap();
    let (rules, _) = rules.split_once("\n}").unwrap();
    let rules = format!("    if (is(\"{rules}");
    let mut products = BTreeMap::new();
    for rule in rules.split(';') {
        let Some((identity, profile)) = rule.split_once("return FactoryLayoutProfile::") else {
            assert!(rule.trim().is_empty());
            continue;
        };
        if identity.trim().is_empty() && profile == "Unknown" {
            continue;
        }
        let index = profile_indexes[profile];
        let products_in_rule = identity.split("is(\"").skip(1);
        assert!(products_in_rule.clone().next().is_some());
        for token in products_in_rule {
            let (product, _) = token.split_once("\")").unwrap();
            assert!(products.insert(product, index).is_none());
        }
    }
    assert!(products.len() >= maps.len());
    output.push_str("static PRODUCTS: &[(&str, Profile)] = &[\n");
    for (product, index) in products {
        let profile = profile_indexes
            .iter()
            .find(|(_, value)| **value == index)
            .unwrap()
            .0;
        writeln!(
            output,
            "({product:?}, Profile {{ matrix: &MAP_{index}, win68: {} }}),",
            *profile == "Si2828Win68"
        )
        .unwrap();
    }
    output.push_str("];\n");
    fs::write(target.join("w669_catalog.rs"), output).expect("write W669 catalog");
}
