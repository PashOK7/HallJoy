use std::{collections::BTreeMap, fmt::Write, fs, path::Path};

fn matrix(text: &str) -> Vec<u16> {
    let result: Vec<_> = text
        .split(',')
        .map(|value| value.trim().parse().expect("JingTai factory action"))
        .collect();
    assert_eq!(result.len(), 126);
    assert!(result.iter().all(|&value| value <= 255 || value == 0xf001));
    result
}

fn load(name: &str) -> String {
    let path = format!("../HallJoyProject/HallJoy/{name}");
    println!("cargo:rerun-if-changed={path}");
    fs::read_to_string(path).expect("JingTai catalog")
}

pub fn write_catalog(target: &Path) {
    let mut output = String::new();
    for (name, symbol, label, range, lenient) in [
        ("mg75_pro_protocol.h", "MG75", "IROK MG75 PRO", 3500, false),
        ("slice75_protocol.h", "SLICE75", "SLICE75 HE", 3300, false),
        (
            "wlmouse_ying75_protocol.h",
            "YING75",
            "WLKB YING 75",
            3300,
            true,
        ),
    ] {
        let source = load(name);
        let keys = if lenient {
            source
                .split_once("kModel{")
                .unwrap()
                .1
                .split_once("{{")
                .unwrap()
                .1
                .split_once("}}")
                .unwrap()
                .0
        } else {
            source
                .split_once("kFactoryActions")
                .unwrap()
                .1
                .split_once('{')
                .unwrap()
                .1
                .split_once('{')
                .unwrap()
                .1
                .split_once('}')
                .unwrap()
                .0
        };
        let product = match symbol {
            "MG75" => "MG75PRO-1CA5-0807",
            "SLICE75" => "SLICE75-1CA3-0701",
            "YING75" => "YING75-36A7-F887",
            _ => unreachable!(),
        };
        writeln!(output,"static {symbol}: Profile = Profile {{ product: {product:?}, name: {label:?}, actions: &{:?}, range: {range}, factory_proof: true, lenient: {lenient} }};",matrix(keys)).unwrap();
    }
    let catalog = load("jingtai_v1_profiles.h");
    let mut models = BTreeMap::new();
    for definition in catalog.split("inline constexpr Model ").skip(1) {
        let (symbol, rest) = definition.split_once('{').unwrap();
        let (fields, _) = rest.split_once("};").unwrap();
        let rust_symbol = symbol.to_ascii_uppercase();
        let product = fields.split_once(',').unwrap().0;
        assert!(product.starts_with("\"JT1-") && product.ends_with('"'));
        if let Some((head, block)) = fields.split_once("{{") {
            let (keys, tail) = block.split_once("}},").unwrap();
            let (count, range) = tail.split_once(',').unwrap();
            let keys = matrix(keys);
            assert_eq!(
                keys.iter().filter(|&&key| key != 0).count(),
                count.trim().parse::<usize>().unwrap()
            );
            let (_, name) = head.split_once(",L").unwrap();
            let name = name.trim_end_matches(',');
            writeln!(output,"static {rust_symbol}: Profile = Profile {{ product: {product}, name: {name}, actions: &{keys:?}, range: {range}, factory_proof: false, lenient: false }};").unwrap();
        } else {
            let fields: Vec<_> = fields.split(',').collect();
            let [_, name, actions, _, range] = fields.as_slice() else {
                panic!("JingTai profile alias")
            };
            let reference = |value: &str| {
                let (base, member) = value.split_once('.').expect("profile alias field");
                format!("{}.{member}", base.to_ascii_uppercase())
            };
            let (name, actions) = (reference(name), reference(actions));
            writeln!(output,"static {rust_symbol}: Profile = Profile {{ product: {product}, name: {name}, actions: {actions}, range: {range}, factory_proof: false, lenient: false }};").unwrap();
        }
        assert!(models.insert(symbol, 0).is_none());
    }
    let (_, entries) = catalog.split_once("Identity identities[] = {").unwrap();
    let (entries, _) = entries.split_once("};").unwrap();
    output.push_str("static IDENTITIES: &[(u16, u16, &str, &Profile)] = &[\n");
    for row in entries.lines().filter(|line| !line.trim().is_empty()) {
        let row = row
            .trim()
            .strip_prefix('{')
            .and_then(|row| row.strip_suffix("},"))
            .unwrap();
        let fields: Vec<_> = row.split(',').collect();
        let [vid, pid, text, model] = fields.as_slice() else {
            panic!("JingTai identity")
        };
        let model_symbol = model.strip_prefix('&').unwrap();
        *models.get_mut(model_symbol).unwrap() += 1;
        let model = model.to_ascii_uppercase();
        let text = text.strip_prefix('L').unwrap();
        writeln!(output, "({vid}, {pid}, {text}, {model}),").unwrap();
    }
    assert!(models.values().all(|&count| count != 0));
    output.push_str("];\n");
    fs::write(target.join("jingtai_catalog.rs"), output).expect("write JingTai Rust catalog");
}
