use regex::Regex;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

fn read(root: &Path, file: &str) -> String {
    let path = root.join(file);
    println!("cargo:rerun-if-changed={}", path.display());
    fs::read_to_string(path).unwrap_or_else(|error| panic!("{file}: {error}"))
}

fn wide(text: &str) -> String {
    let mut chars = text.chars();
    let mut value = String::new();
    while let Some(c) = chars.next() {
        if c != '\\' {
            value.push(c);
            continue;
        }
        let escaped = chars.next().expect("broken string escape");
        if escaped == 'u' || escaped == 'U' {
            let digits: String = chars
                .by_ref()
                .take(if escaped == 'u' { 4 } else { 8 })
                .collect();
            let code = u32::from_str_radix(&digits, 16).expect("invalid C++ Unicode escape");
            value.push(char::from_u32(code).expect("invalid Unicode scalar"));
            continue;
        }
        value.push(match escaped {
            '\\' | '"' | '\'' => escaped,
            't' => '\t',
            'n' => '\n',
            _ => panic!("unsupported key label escape: {text}"),
        });
    }
    value
}

fn int(value: &str) -> i32 {
    let value = value.trim();
    if let Some(hex) = value.strip_prefix("0x") {
        i32::from_str_radix(hex, 16).expect("hex number")
    } else {
        value
            .parse()
            .unwrap_or_else(|_| panic!("invalid geometry number: {value}"))
    }
}

pub fn extract(out: &Path) {
    use std::fmt::Write;
    let root = Path::new("../HallJoyProject/HallJoy");
    let source = read(root, "keyboard_layout.cpp");
    let icon = root.join("HallJoy.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let icon = fs::read(icon).expect("read HallJoy icon");
    let icon_count = usize::from(u16::from_le_bytes(icon[4..6].try_into().unwrap()));
    let png = (0..icon_count)
        .find_map(|index| {
            let start = 6 + index * 16;
            let size = u32::from_le_bytes(icon[start + 8..start + 12].try_into().unwrap()) as usize;
            let offset =
                u32::from_le_bytes(icon[start + 12..start + 16].try_into().unwrap()) as usize;
            let image = icon.get(offset..offset + size)?;
            image.starts_with(b"\x89PNG\r\n\x1a\n").then_some(image)
        })
        .expect("HallJoy icon must include a PNG frame");
    fs::write(out.join("desktop_icon.png"), png).expect("copy HallJoy window icon");
    let includes = Regex::new(r#"(?m)^#include "([^"]+\.h)""#).unwrap();
    let headers: Vec<_> = includes
        .captures_iter(&source)
        .map(|entry| read(root, &entry[1]))
        .collect();
    let table = source
        .split_once("static const PresetDef g_builtinPresets[]")
        .unwrap()
        .1
        .split_once("};")
        .unwrap()
        .0;
    let catalog = table
        .replace(
            "HALLJOY_KEYCHRON_CATALOG_PRESETS",
            &read(root, "keychron_catalog_presets.h"),
        )
        .replace(
            "#include \"generated/layout_pipeline/presets.inc\"",
            &read(root, "generated/layout_pipeline/presets.inc"),
        );
    let names = Regex::new(r#"\b(\w+)(?:\[\])?\s*=\s*L"((?:\\.|[^"\\])*)""#).unwrap();
    let mut constants = BTreeMap::new();
    for file in &headers {
        for entry in names.captures_iter(file) {
            constants.insert(entry[1].to_owned(), wide(&entry[2]));
        }
    }
    let presets = Regex::new(
        r#"\{\s*(?:L"((?:\\.|[^"\\])*)"|([\w:]+))\s*,\s*(\w+)\s*,[^{}]+?,\s*L"([^"]+)"\s*\}"#,
    )
    .unwrap();
    let mut rows = Vec::new();
    for entry in presets.captures_iter(&catalog) {
        let name = match entry.get(1) {
            Some(m) => wide(m.as_str()),
            None => constants
                .get(entry[2].rsplit("::").next().unwrap())
                .unwrap_or_else(|| panic!("missing layout name {}", &entry[2]))
                .clone(),
        };
        rows.push((name, entry[3].to_owned(), entry[4].to_owned()));
    }
    // Fail on a skipped Windows catalog row instead of silently dropping a model.
    let row_count = Regex::new(r#"\{\s*(?:L"|[\w]+::)"#)
        .unwrap()
        .find_iter(&catalog)
        .count();
    assert_eq!(
        rows.len(),
        row_count,
        "Windows catalog entries were skipped"
    );

    let merges = source
        .split_once("static constexpr LayoutMerge g_layoutMerges[]")
        .unwrap()
        .1
        .split_once("};")
        .unwrap()
        .0;
    let strings = Regex::new(r#"L"((?:\\.|[^"\\])*)"|nullptr"#).unwrap();
    let mut aliases = BTreeMap::new();
    for entry in merges
        .split('{')
        .skip(2)
        .filter_map(|s| s.split_once('}').map(|x| x.0))
    {
        let fields: Vec<_> = strings
            .captures_iter(entry)
            .map(|cap| cap.get(1).map(|m| wide(m.as_str())))
            .collect();
        if fields.len() < 3 {
            continue;
        }
        let merged = fields[2].as_ref().expect("merge name");
        let display = fields.get(4).and_then(Option::as_ref).unwrap_or(merged);
        for index in [0, 1, 3, 5] {
            if let Some(Some(member)) = fields.get(index) {
                aliases.insert(member.clone(), (merged.clone(), display.clone()));
            }
        }
        aliases.insert(display.clone(), (merged.clone(), display.clone()));
    }

    let arrays = Regex::new(r"(?s)\bKeyDef\s+(\w+)\s*\[\]\s*=\s*\{(.*?)\n\s*\};").unwrap();
    let keys = Regex::new(r#"\{\s*L"((?:\\.|[^"\\])*)"\s*,([^}]+)\}"#).unwrap();
    // Matching the first canonical row below avoids emitting full duplicate
    // key tables for aliases of a shared physical keyboard.
    let mut canonical = BTreeSet::new();
    let used: BTreeSet<_> = rows.iter().filter_map(|(name, array, _)| {
        let primary = aliases.get(name).map_or(name, |(merged, _)| merged);
        canonical.insert(primary).then_some(array.as_str())
    }).collect();
    let key_start = Regex::new(r#"\{\s*L\""#).unwrap();
    let mut found = BTreeMap::new();
    let mut rust = String::new();
    let all: BTreeSet<_> = rows.iter().map(|(_,array,_)|array.as_str()).collect();
    for file in std::iter::once(&source).chain(&headers) {
        for entry in arrays.captures_iter(file) {
            let name = &entry[1];
            if !all.contains(name) || found.contains_key(name) {
                continue;
            }
            let mut array = String::new();
            let mut count = 0;
            for key in keys.captures_iter(&entry[2]) {
                let fields: Vec<_> = key[2].split(',').map(int).collect();
                assert!((4..=8).contains(&fields.len()), "unsupported key in {name}");
                let [hid, row, x, w] = fields[..4] else {
                    unreachable!()
                };
                let h = fields.get(4).copied().unwrap_or(40);
                let explicit_y = fields.get(5).copied().unwrap_or(-1);
                let y = if explicit_y < 0 { row * 46 } else { explicit_y };
                let nw = fields.get(6).copied().unwrap_or(0);
                let ny = fields.get(7).copied().unwrap_or(0);
                let label = wide(&key[1]);
                writeln!(array, "BuiltinKey {{ label: {label:?}, hid: {hid}, row: {row}, rect: [{x},{y},{w},{h}], notch: [{nw},{ny}] }},").unwrap();
                count += 1;
            }
            assert!(
                count > 0 && count == key_start.find_iter(&entry[2]).count(),
                "geometry rows skipped for {name}"
            );
            if used.contains(name) {
                writeln!(rust, "static {}: &[BuiltinKey] = &[\n{array}];",name.to_ascii_uppercase()).unwrap();
            }
            found.insert(name.to_owned(),array);
        }
    }
    assert_eq!(found.len(), all.len(), "missing layout geometry");
    // All historical source names must survive merging. Share exact geometry,
    // but preserve distinct key labels or ordering for migration of old INIs.
    let mut variants=String::new();
    let mut table=String::new();
    let mut primary=BTreeMap::new();
    let mut emitted=BTreeSet::new();
    for (name,array,brand) in &rows {
        let group = aliases.get(name).map_or(name, |(merged,_)|merged);
        let (source,owner)=primary.entry(group).or_insert((array,brand));
        assert_eq!(*owner,brand,"cross-brand layout merge");
        let target=if found[array]==found[source.as_str()] {
            source.to_ascii_uppercase()
        } else {
            if !used.contains(array.as_str()) && emitted.insert(array) {
                writeln!(variants,"static {}: &[BuiltinKey] = &[\n{}];",array.to_ascii_uppercase(),found[array]).unwrap();
            }
            array.to_ascii_uppercase()
        };
        writeln!(table,"({name:?}, {brand:?}, {target}),").unwrap();
    }
    writeln!(variants,"static VARIANTS: &[(&str, &str, &[BuiltinKey])] = &[\n{table}];").unwrap();
    fs::write(out.join("desktop_variants.rs"),variants).expect("write source layout variants");
    rust.push_str("static BUILTINS: &[Builtin] = &[\n");
    // Label-only entries do not introduce new aliases or merge preset keys.
    let labels = source
        .split_once("static constexpr LayoutLabel g_layoutLabels[]")
        .and_then(|(_, tail)| tail.split_once("};"))
        .expect("Windows layout labels")
        .0;
    let mut labels: BTreeMap<_, _> = labels
        .lines()
        .filter(|line| line.trim_start().starts_with('{'))
        .map(|line| {
            let mut fields = strings.captures_iter(line).map(|cap| wide(&cap[1]));
            (fields.next().expect("preset name"), fields.next().expect("preset label"))
        })
        .collect();
    let mut emitted = BTreeSet::new();
    for (name, array, brand) in rows {
        let (name, display) = aliases.get(&name).cloned().unwrap_or((name.clone(), name));
        if emitted.insert(name.clone()) {
            let display = labels.remove(&name).unwrap_or(display);
            writeln!(
                rust,
                "Builtin {{ name: {name:?}, label: {display:?}, brand: {brand:?}, keys: {} }},",
                array.to_ascii_uppercase()
            )
            .unwrap();
        }
    }
    rust.push_str("];\nstatic ALIASES: &[(&str, &str)] = &[\n");
    assert!(labels.is_empty(), "unknown layout names: {labels:?}");
    for (alias, (name, _)) in aliases {
        writeln!(rust, "({alias:?}, {name:?}),").unwrap();
    }
    rust.push_str("];\n");
    fs::write(out.join("desktop_layouts.rs"), rust).expect("write common keyboard catalog");
}
