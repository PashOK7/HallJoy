//! Compile the same hardware notice catalog used by support_notice_catalog.py.
//! No JSON, host filesystem or interpreter is needed by the application.
use serde_json::Value;
use std::{fmt::Write, fs, path::Path};

fn token(value: &Value) -> u64 {
    let text = value.as_str().expect("hex layout token");
    u64::from_str_radix(text.strip_prefix("0x").unwrap_or(text), 16).expect("valid token")
}

fn array<'a>(object: &'a Value, key: &str) -> &'a [Value] {
    object.get(key).map(|v| v.as_array().expect("array").as_slice()).unwrap_or_default()
}

pub fn write(target: &Path, tokens: Vec<(&str, u64)>) {
    let source = "../../docs/development/keyboard_support_notices.json";
    println!("cargo:rerun-if-changed={source}");
    let catalog: Value = serde_json::from_slice(&fs::read(source).expect("read notice catalog"))
        .expect("parse notice catalog");
    let mut code = format!("const TOKENS: &[(&str,u64)] = &{tokens:?};\n");
    let mut flags = std::collections::BTreeMap::new();
    let mut rules = String::new();
    for group in catalog["groups"].as_array().expect("notice groups") {
        let id = group["id"].as_str().expect("group id");
        assert!(id.chars().all(|c| c.is_ascii_alphanumeric()));
        let flag = group["flag"].as_u64().expect("notice bit");
        assert!(flag.is_power_of_two() && flag < (1 << 48));
        let id = *flags.entry(flag).or_insert(id);
        if let Some(runtime) = group.get("runtime") {
            assert!(matches!(runtime.as_str(), Some("generic-telemetry" | "backend-telemetry")));
            continue;
        }
        for route in std::iter::once(group).chain(array(group, "additional_routes")) {
            let protocol = route["protocol"].as_u64().expect("native protocol");
            let allow: Vec<_> = array(route, "tokens").iter().map(token).collect();
            let excluded = route.get("exclude").map(token);
            let confirmed: Vec<_> = array(route, "confirmed_devices").iter().map(|d| {
                let t = token(&d["token"]);
                assert!(allow.is_empty() || allow.contains(&t));
                (t, d["pid"].as_u64().expect("confirmed product"))
            }).collect();
            writeln!(rules, "Rule {{ flag: {id}, protocol: {protocol}, allow: &{allow:?}, excluded: {excluded:?}, confirmed: &{confirmed:?} }},").unwrap();
        }
    }
    assert!(!flags.is_empty());
    for (flag, id) in flags {
        assert!(flag < (1 << 48), "reserved for host advisories");
        writeln!(code, "pub const {id}: u64 = {flag};").unwrap();
    }
    writeln!(code, "const RULES: &[Rule] = &[\n{rules}];").unwrap();
    let models = "../../docs/development/unsupported_keyboards.json";
    println!("cargo:rerun-if-changed={models}");
    let catalog: Value = serde_json::from_slice(&fs::read(models).expect("read excluded keyboards"))
        .expect("parse excluded keyboards");
    assert_eq!(catalog["schema"], 1);
    // A single, exact catalog row can be displayed when there is no live source.
    let mut excluded = Vec::new();
    for board in array(&catalog, "models") {
        for usb in array(board,"usb") {
            let parse = |name:&str| u16::from_str_radix(usb[name].as_str().unwrap(),16).unwrap();
            let entry = ((parse("vid"),parse("pid")),usb["product"].as_str(),board["shown"].as_str().unwrap());
            assert!(entry.0.0!=0 && entry.0.1!=0 && !excluded.contains(&entry));
            excluded.push(entry);
        }
    }
    assert!(!excluded.is_empty() && excluded.len()<255);
    writeln!(code, "const EXCLUDED: &[Excluded] = &{excluded:?};").unwrap();
    fs::write(target.join("support_rules.rs"), code).expect("write shared notice rules");
}
