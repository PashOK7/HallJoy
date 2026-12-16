use std::{fmt::Write, fs, path::Path};

fn header(name: &str) -> String {
    let path = format!("../HallJoyProject/HallJoy/{name}");
    println!("cargo:rerun-if-changed={path}");
    fs::read_to_string(path).expect("read M HUB catalog")
}

fn array<'a>(source: &'a str, start: &str, end: &str) -> &'a str {
    source
        .split_once(start)
        .unwrap()
        .1
        .split_once(end)
        .unwrap()
        .0
}

pub fn write_catalog(target: &Path) {
    let mix = header("mchose_mix87_protocol.h");
    let jet = header("mchose_jet75_protocol.h");
    let keys = array(&jet, "Nano68Keys[]={", "};");
    fs::write(target.join("mhub_nano68_keys.rs"), format!("&[{keys}]")).unwrap();
    let gt = header("mchose_gt75_factory.h");
    let keys = array(&gt, "Factory={", "};");
    fs::write(target.join("mhub_gt75_keys.rs"), format!("&[{keys}]")).unwrap();
    for (model, marker) in [("ace68gt", "Ace68GtKeys[]={"), ("ace60", "Ace60Keys[]={")] {
        let keys = array(&jet, marker, "};");
        fs::write(
            target.join(format!("mhub_{model}_keys.rs")),
            format!("&[{keys}]"),
        )
        .unwrap();
    }
    let fury = header("furycube_m30_protocol.h");
    let keys = array(&fury, "Slots[] = {", "};").replace("Fn", "0x409");
    fs::write(target.join("mhub_fury_m30_keys.rs"), format!("[{keys}]")).unwrap();
    let mut models = String::new();
    for (source, arm) in [(&mix, true), (&jet, false)] {
        let table = array(source, "Models[]={", "};");
        for line in table
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with('{'))
        {
            let fields: Vec<_> = line
                .trim_start_matches('{')
                .trim_end_matches("},")
                .split(',')
                .collect();
            let id = (fields[0], fields[1]);
            if matches!(
                id,
                ("0x41e4", "0x2101")
                    | ("0x3837", "0x3007")
                    | ("0x19f5", "0xfb28")
                    | ("0x373b", "0x106d")
            ) {
                continue;
            }
            let (vid, pid) = if id == ("Vid", "Pid") {
                if arm {
                    ("0x3837", "0x300d")
                } else {
                    ("0x41e4", "0x211a")
                }
            } else {
                id
            };
            let name = fields[if arm { 2 } else { 3 }].strip_prefix('L').unwrap();
            let label = fields[if arm { 6 } else { 7 }];
            let keys = array(source, &format!("{label}[]={{"), "};");
            let rule = if arm {
                format!("Kind::Arm {{ fingerprint: {} }}", fields[8])
            } else {
                let base = fields[10].strip_prefix("BaseRule::").unwrap();
                format!(
                    "Kind::RiscV {{ base: BaseRule::{base}, reboots: {} }}",
                    fields[9]
                )
            };
            writeln!(
                models,
                "Model {{ id: ({vid}, {pid}), name: {name}, keys: &[{keys}], kind: {rule} }},"
            )
            .unwrap();
        }
    }
    fs::write(target.join("mhub_catalog.rs"), format!("&[\n{models}]")).unwrap();

    let source = header("mchose_mix87_backend.cpp");
    let table = array(&source, "constexpr Fingerprint fingerprints[]={", "};");
    let mut output = String::new();
    for line in table
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with('{'))
    {
        let (fields, _) = line.trim_start_matches('{').split_once('}').unwrap();
        let values: Vec<_> = fields.split(',').collect();
        let raw = values[2].trim_matches('"');
        assert_eq!(raw.len(), 64);
        let mut digest = [0; 32];
        for (byte, offset) in digest.iter_mut().zip((0..64).step_by(2)) {
            *byte = u8::from_str_radix(&raw[offset..offset + 2], 16).unwrap();
        }
        writeln!(output, "({}, {}, {digest:?}),", values[0], values[1]).unwrap();
    }
    assert_eq!(output.lines().count(), 7);
    fs::write(
        target.join("mhub_fingerprints.rs"),
        format!("&[\n{output}]"),
    )
    .unwrap();
}
