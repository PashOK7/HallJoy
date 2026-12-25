use std::{collections::BTreeMap, fmt::Write, fs, path::PathBuf};

mod build_drunkdeer;
mod build_hero;
mod build_hex80;
mod build_jingtai;
mod build_ipi;
mod build_k70;
mod build_mhub;
mod build_keychron;
mod build_neo65;
mod build_rongyuan_snapshot;
mod build_shark;
mod build_sparklink;
mod build_vanguard;
mod build_w669;
mod build_witmod;
#[path="../../../src/HallJoyRust/build_notices.rs"]
mod build_notices;

type Identity = (u32, u32, u32);

fn numbers(text: &str) -> Vec<u32> {
    text.split(',')
        .map(|value| value.trim().parse().expect("RongYuan numeric field"))
        .collect()
}

fn rows<'a>(header: &'a str, declaration: &str) -> &'a str {
    header
        .split_once(declaration)
        .expect("RongYuan catalog array")
        .1
        .split_once("};")
        .expect("RongYuan catalog terminator")
        .0
}

fn write_melgeek_map(target: &std::path::Path) {
    let path = "../HallJoyProject/HallJoy/melgeek_made68air_protocol.h";
    println!("cargo:rerun-if-changed={path}");
    let header = fs::read_to_string(path).expect("read MADE68 Air factory map");
    let table = rows(&header.split_once("MakePriorKeyMap()").unwrap().1, "pairs[][2] = {");
    let mut keys = [0u16; 68];
    for line in table.lines() {
        for entry in line.split("//").next().unwrap().split('{').skip(1) {
            let (field, _) = entry.split_once('}').expect("MADE68 Air map entry");
            let (index, key) = field.split_once(',').unwrap();
            let index: usize = index.trim().parse().unwrap();
            assert_eq!(keys[index], 0);
            keys[index] = match key.trim() {
                "halljoy::keycode::kFn" => 0x409,
                hex => u16::from_str_radix(hex.strip_prefix("0x").unwrap(), 16).unwrap(),
            };
        }
    }
    assert!(keys.iter().all(|&key| key != 0));
    fs::write(target.join("melgeek_map.rs"), format!("{keys:?}")).unwrap();
}

fn write_logitech_map(target: &std::path::Path) {
    let path = "../HallJoyProject/HallJoy/logitech_rapid_protocol.h";
    println!("cargo:rerun-if-changed={path}");
    let header = fs::read_to_string(path).expect("read Logitech RAPID factory map");
    let table = rows(&header.split_once("MakeKeyMapV2()").unwrap().1, "pairs[][2] = {");
    let mut keys = [0u16; 256];
    for line in table.lines() {
        for entry in line.split("//").next().unwrap().split('{').skip(1) {
            let (field, _) = entry.split_once('}').expect("RAPID map entry");
            let (index, key) = field.split_once(',').unwrap();
            let index = usize::from_str_radix(index.trim().strip_prefix("0x").unwrap(), 16).unwrap();
            assert_eq!(keys[index], 0);
            keys[index] = match key.trim() {
                "kFn" => 0x409,
                hex => u16::from_str_radix(hex.strip_prefix("0x").unwrap(), 16).unwrap(),
            };
        }
    }
    assert_eq!(keys.iter().filter(|&&key| key != 0).count(), 84);
    fs::write(target.join("logitech_rapid_map.rs"), format!("{keys:?}")).unwrap();
}

fn write_mad68pr_map(target: &std::path::Path) {
    let path = "../HallJoyProject/HallJoy/mad68pr_protocol.h";
    println!("cargo:rerun-if-changed={path}");
    let header = fs::read_to_string(path).expect("read MAD68 Pro R factory descriptors");
    let table = header.split_once("kKeyDescriptors = {{").unwrap().1.split_once("}};").unwrap().0;
    let mut keys = String::new();
    for line in table.lines().map(str::trim).filter(|line| line.starts_with('{')) {
        let fields: Vec<_> = line.trim_start_matches('{').splitn(4, ',').collect();
        let descriptor = fields[3].split_once('{').unwrap().1.split_once('}').unwrap().0;
        writeln!(keys, "([{}], {}),", descriptor, fields[2].trim()).unwrap();
    }
    assert_eq!(keys.lines().count(), 68);
    fs::write(target.join("mad68pr_hid_keys.rs"), format!("[\n{keys}]")).unwrap();
}

// Index by the verified protocol and product, never by USB ID alone.
// Windows consumes the same rows through layout_identity::Token/Match.
fn verified_layouts(target: &std::path::Path) -> BTreeMap<String, String> {
    let path = "../HallJoyProject/HallJoy/generated/layout_pipeline/identities.inc";
    println!("cargo:rerun-if-changed={path}");
    let identities = fs::read_to_string(path).expect("read shared layout identities");
    let mut catalog = BTreeMap::new();
    let mut wired = BTreeMap::new();
    let mut tokens = BTreeMap::new();
    for row in identities.lines().map(str::trim) {
        if row.is_empty() || row.starts_with("//") {
            continue;
        }
        let row = row.strip_prefix(r#"{"#).expect("layout row");
        let (protocol, fields) = row.split_once(", ").expect("layout protocol");
        let (product, fields) = fields.split_once(", ").expect("layout product");
        let (token, preset) = fields.split_once(r#", L""#).expect("verified layout preset");
        let preset = preset.strip_suffix(r#""},"#).expect("layout row ending");
        let literal = |field: &str| {
            field.strip_prefix('"').and_then(|v| v.strip_suffix('"')).expect("quoted field").to_owned()
        };
        let protocol = literal(protocol);
        let product = literal(product);
        for value in [protocol.as_str(), product.as_str(), preset] {
            assert!(!value.is_empty() && !value.contains(['\\', '"']), "unhandled literal in {row}");
        }
        if protocol == "rongyuan-stream" {
            wired.insert(product.clone(), preset.to_owned());
        }
        let token = token.strip_prefix("0x").and_then(|v| v.strip_suffix("ull")).expect("layout token");
        let token = u64::from_str_radix(token, 16).expect("layout token hex");
        if let Some(previous) = tokens.insert(preset, token) {
            assert_eq!(previous, token, "ambiguous token for {preset}");
        }
        assert!(catalog.insert((protocol, product), preset).is_none(), "duplicate identity in {row}");
    }
    build_notices::write(target, tokens.into_iter().collect());
    let entries: Vec<_> = catalog.into_iter().collect();
    fs::write(target.join("verified_layouts.rs"), format!("{entries:?}"))
        .expect("write shared layout identities");
    wired
}

// Read the reviewed UTF-8 literal rows from the same source as the Windows host.
// Decode only the catalog's supported escapes, and fail closed on malformed rows.
fn write_languages(target: &std::path::Path) {
    let path = "../HallJoyProject/HallJoy/ui_translations.inc";
    println!("cargo:rerun-if-changed={path}");
    let source = fs::read_to_string(path).expect("read interface translations");
    let mut catalog = BTreeMap::new();
    for line in source.lines().map(str::trim).filter(|s| s.starts_with('{')) {
        let mut chars = line.chars().peekable();
        let mut fields = Vec::new();
        while let Some(c) = chars.next() {
            if c != '"' {
                continue;
            }
            let mut field = String::new();
            loop {
                match chars.next().expect("unterminated translation") {
                    '"' => break,
                    '\\' => field.push(match chars.next() {
                        Some('n') => '\n',
                        Some('"') => '"',
                        Some('\\') => '\\',
                        other => panic!("unexpected translation escape {other:?}"),
                    }),
                    value => field.push(value),
                }
            }
            fields.push(field);
        }
        assert_eq!(fields.len(), 9, "language column count in {line}");
        assert!(catalog.insert(fields[0].clone(), fields).is_none(), "duplicate translation");
    }
    let mut rust = String::from("static CATALOG: &[[&str; 9]] = &[\n");
    for fields in catalog.values() {
        writeln!(&mut rust, "{fields:?},").unwrap();
    }
    rust.push_str("];\n");
    fs::write(target.join("ui_catalog.rs"), rust).expect("write shared UI catalog");
}

pub fn export(target: PathBuf) {
    let path = "../HallJoyProject/HallJoy/rongyuan_stream_protocol.h";
    println!("cargo:rerun-if-changed={path}");
    let header = fs::read_to_string(path).expect("read RongYuan catalog");
    let mut output = String::from(
        "#[cfg(any(feature = \"portable-hid-catalog\", test))]\nstatic MODELS: &[WiredProfile] = &[\n",
    );
    let layouts = verified_layouts(&target);
    let mut indexes = BTreeMap::<Identity, usize>::new();
    let mut ronin = None;
    for row in rows(&header, "inline constexpr Model kModels[]={").lines() {
        let row = row.trim();
        if row.is_empty() || row.starts_with("//") {
            continue;
        }
        let row = row.strip_prefix('{').expect("RongYuan model record");
        let (fields, matrix) = row.split_once(",{{").expect("RongYuan factory matrix");
        let (ids, name) = fields.split_once(",L\"").expect("RongYuan model name");
        let (_, product_name) = name.split_once("\",\"").expect("RongYuan device name");
        let (product_name, scale) = product_name
            .split_once("\",")
            .expect("RongYuan model scale");
        let (range, precision) = scale.split_once(',').expect("RongYuan scale fields");
        let range: u32 = range.parse().expect("RongYuan travel range");
        let precision: bool = precision.parse().expect("RongYuan precision enum");
        let [board, vendor, product]: [_; 3] = numbers(ids).try_into().expect("RongYuan identity");
        let id = (board, vendor, product);
        let index = indexes.len();
        assert!(
            indexes.insert(id, index).is_none(),
            "duplicate RongYuan identity {id:?}"
        );
        let matrix = matrix.trim_end_matches(',');
        let matrix = matrix
            .strip_suffix("}}}")
            .expect("RongYuan matrix terminator");
        let bytes = numbers(matrix);
        assert!(
            bytes.len() == 512 && bytes.iter().all(|&b| b <= 255),
            "RongYuan matrix {id:?}"
        );
        let mut keys = [0u16; 128];
        for (key, assignment) in keys.iter_mut().zip(bytes.chunks_exact(4)) {
            *key = match assignment {
                [0, 0, hid, 0] => *hid as u16,
                [10, 1, ..] => 0x409, // Firmware Fn position.
                [3, 0, 0x92, 1] if id == (4088, 0x38ee, 1) => 0x403, // FUN87 Calculator.
                _ => 0,
            };
        }
        let layout = layouts.get(product_name);
        if matches!(id, (3669 | 3934, 0x3151, 0x5029)) {
            // The common 9006 matrix has an unpopulated ISO position.
            // Filter only the physical slot, never live assignments of that usage.
            assert_eq!(keys[10], 0x64);
            keys[10] = 0;
            assert_eq!(keys.iter().filter(|&&key| key != 0).count(), 66);
            if let Some(previous) = ronin.replace(keys) {
                assert_eq!(keys, previous, "Ronin revisions need separate physical maps");
            }
        }
        writeln!(output, "WiredProfile {{ board: {board}, vendor: {vendor}, product: {product}, range_um: {range}, precision_enum: {precision}, layout: {layout:?}, keys: {keys:?} }},").unwrap();
    }
    output.push_str("];\n");
    let keys = ronin.expect("missing Ronin channel map");
    writeln!(output, "static RONIN_KEYS: [u16; 128] = {keys:?};").unwrap();
    output.push_str("static INDEX: &[(WiredIdentity, usize)] = &[\n");
    let mut wire_index = indexes.clone();
    for declaration in ["kUsbAliases[]={", "kRevisionAliases[]={"] {
        let table = rows(&header, declaration);
        for row in table.split('{').skip(1) {
            let (fields, suffix) = row.split_once('}').expect("RongYuan alias record");
            assert!(suffix.trim().is_empty() || suffix.trim() == ",");
            let [board, vendor, product, to_vendor, to_product, to_board]: [_; 6] =
                numbers(fields).try_into().expect("RongYuan alias fields");
            let id = (board, vendor, product);
            let index = indexes[&(to_board, to_vendor, to_product)];
            assert!(
                wire_index.insert(id, index).is_none(),
                "duplicate RongYuan alias {id:?}"
            );
        }
    }
    assert!(!indexes.is_empty() && wire_index.len() > indexes.len());
    for (id, index) in wire_index {
        writeln!(output, "({id:?}, {index}),").unwrap();
    }
    output.push_str("];\n");
    write_languages(&target);
    build_k70::write_catalog(&target);
    build_vanguard::write_catalog(&target);
    {
        let path = "../HallJoyProject/HallJoy/steelseries_apex_protocol.h";
        println!("cargo:rerun-if-changed={path}");
        let header = fs::read_to_string(path).expect("read Apex position map");
        let keys = numbers(rows(&header, "Matrix kMap={").trim());
        assert_eq!(keys.len(), 70);
        assert!(keys.iter().all(|&key| key <= 255));
        fs::write(
            target.join("apex_factory.rs"),
            format!("const FACTORY: [u16; 70] = {keys:?};\n"),
        )
        .expect("write Apex factory map");
        let path = "../HallJoyProject/HallJoy/steelseries_apex_mini_protocol.h";
        println!("cargo:rerun-if-changed={path}");
        let header = fs::read_to_string(path).expect("read Apex Mini position map");
        let keys: Vec<u16> = rows(&header, "kAnsiMap = {")
            .split(',')
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|field| match field.strip_prefix("0x") {
                Some(hex) => u16::from_str_radix(hex, 16).unwrap(),
                None => field.parse().unwrap(),
            })
            .collect();
        assert_eq!(keys.len(), 68);
        assert_eq!(keys.iter().filter(|&&key| key != 0).count(), 61);
        assert!(keys.contains(&0x409));
        fs::write(
            target.join("apex_mini_factory.rs"),
            format!("const MINI_FACTORY: [u16; 68] = {keys:?};\n"),
        )
        .expect("write Apex Mini factory map");
    }
    {
        build_hex80::write_catalog(&target);
        build_hero::write_catalog(&target);
        let path = "../HallJoyProject/HallJoy/irok_nd75_protocol.cpp";
        println!("cargo:rerun-if-changed={path}");
        let header = fs::read_to_string(path).expect("IROK ND75 factory catalog");
        let body = header.split_once("PositionToHid FactoryMap()").unwrap().1;
        let keys: Vec<u8> = rows(body, "return {")
            .trim()
            .trim_end_matches(',')
            .split(',')
            .map(|field| u8::from_str_radix(field.trim().strip_prefix("0x").unwrap(), 16).unwrap())
            .collect();
        assert_eq!(keys.len(), 132);
        assert_eq!(keys.iter().filter(|&&key| key != 0).count(), 81);
        fs::write(
            target.join("nd75_factory.rs"),
            format!("const ND75_FACTORY: [u8; 132] = {keys:?};\n"),
        )
        .expect("write ND75 factory map");
        let path = "../HallJoyProject/HallJoy/aula_win60he_protocol.h";
        println!("cargo:rerun-if-changed={path}");
        let header = fs::read_to_string(path).expect("read RM 6x21 USB/board pairs");
        let mut boards = Vec::new();
        for row in rows(&header, "kKnownUsbIdentities{{").lines() {
            let Some(row) = row.trim().strip_prefix('{') else { continue };
            let (fields, _) = row.split_once('}').unwrap();
            let ids: Vec<_> = fields.split(',').map(|value| {
                let hex = value.trim().strip_prefix("0x").unwrap().trim_end_matches('u');
                u32::from_str_radix(hex, 16).unwrap()
            }).collect();
            let [vid, pid, board]: [u32; 3] = ids.try_into().unwrap();
            boards.push(((u16::try_from(vid).unwrap(), u16::try_from(pid).unwrap()), board));
        }
        assert_eq!(boards.len(), 7);
        fs::write(target.join("win_max_boards.rs"), format!(
            "const BOARDS: [((u16, u16), u32); 7] = {boards:?};\n"
        )).expect("write RM 6x21 board catalog");
        build_witmod::write_catalog(&target);
        build_jingtai::write_catalog(&target);
        build_drunkdeer::write_catalog(&target);
        write_melgeek_map(&target);
        build_sparklink::write_catalog(&target);
        build_ipi::write_catalog(&target);
        build_mhub::write_catalog(&target);
        write_mad68pr_map(&target);
        write_logitech_map(&target);
        let path = "../HallJoyProject/HallJoy/tartarus_protocol.h";
        println!("cargo:rerun-if-changed={path}");
        let header = fs::read_to_string(path).expect("read Tartarus position map");
        let keys = numbers(rows(&header, "kFactoryHids={").trim());
        assert_eq!(keys.len(), 20);
        assert!(keys.iter().all(|&key| (1..=255).contains(&key)));
        fs::write(
            target.join("tartarus_factory.rs"),
            format!("const TARTARUS_FACTORY: [u16; 20] = {keys:?};\n"),
        )
        .expect("write Tartarus factory map");
        let path = "../HallJoyProject/HallJoy/aula_mini60_native_model.h";
        println!("cargo:rerun-if-changed={path}");
        let header = fs::read_to_string(path).expect("Aula MINI60 catalog");
        let keys = numbers(rows(&header, "126> Factory={").trim());
        assert_eq!(keys.len(), 126);
        assert_eq!(keys.iter().filter(|&&key| key != 0).count(), 61);
        assert!(keys.iter().all(|&key| key <= 255 || key == 0x409));
        fs::write(
            target.join("mini60_factory.rs"),
            format!("const FACTORY: [u16; 126] = {keys:?};\n"),
        )
        .expect("write MINI60 factory map");
        build_keychron::write_catalog(&target);
        build_neo65::write_catalog(&target);
        build_shark::write_catalog(&target);
        build_rongyuan_snapshot::write_catalog(&target);
        build_w669::write_catalog(&target);
    }
    fs::write(target.join("rongyuan_wired_catalog.rs"), output)
        .expect("write RongYuan Rust catalog");
}
