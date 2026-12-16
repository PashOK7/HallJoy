use std::{fmt::Write, fs, path::Path};

fn header(name: &str) -> String {
    let path = format!("../HallJoyProject/HallJoy/{name}");
    println!("cargo:rerun-if-changed={path}");
    fs::read_to_string(path).expect("read SparkLink catalog")
}

fn array(header: &str, marker: &str) -> Vec<u32> {
    header
        .split_once(marker)
        .unwrap()
        .1
        .split_once("}};")
        .unwrap()
        .0
        .split(',')
        .map(str::trim)
        .filter(|field| !field.is_empty())
        .map(|field| {
            u32::from_str_radix(field.trim_end_matches('u').strip_prefix("0x").unwrap(), 16)
                .unwrap()
        })
        .collect()
}

pub fn write_catalog(target: &Path) {
    let official = header("sparklink_official_identities.h");
    let profiles = header("sparklink_model_profiles.h");
    let mut ids = array(&official, "kOfficialIdentities{{");
    assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
    for (marker, vid) in [
        ("switch(pid) {", 0x1ca6),
        ("constexpr bool AulaAg75(", 0x38a6),
    ] {
        let cases = profiles
            .split_once(marker)
            .unwrap()
            .1
            .split_once("\n}")
            .unwrap()
            .0;
        for entry in cases
            .split(if vid == 0x1ca6 { "case 0x" } else { "pid==0x" })
            .skip(1)
        {
            let hex: String = entry.chars().take_while(char::is_ascii_hexdigit).collect();
            ids.push((vid << 16) | u32::from_str_radix(&hex, 16).unwrap());
        }
    }
    let models = profiles
        .split_once("constexpr bool ExactModel(")
        .unwrap()
        .1
        .split_once("\n}")
        .unwrap()
        .0;
    for entry in models.split("pid==0x").skip(1) {
        let hex: String = entry.chars().take_while(char::is_ascii_hexdigit).collect();
        ids.push(0x1ca6_0000 | u32::from_str_radix(&hex, 16).unwrap());
    }
    ids.sort_unstable();
    ids.dedup();
    assert!(ids.iter().all(|id| id >> 16 != 0x3151));

    let su75 = array(&header("sparklink_su75.h"), "Factory={{");
    let flash75 = array(
        &header("sparklink_model_layouts.h"),
        "Flash75ProFactory = {{",
    );
    assert_eq!(su75.len(), 126);
    assert_eq!(flash75.len(), 126);
    let mut rust = String::new();
    writeln!(rust, "static IDS: &[u32] = &{ids:?};").unwrap();
    writeln!(
        rust,
        "static SU75: [[u16; 21]; 6] = {:?};",
        su75.chunks_exact(21).collect::<Vec<_>>()
    )
    .unwrap();
    writeln!(
        rust,
        "static FLASH75: [[u16; 21]; 6] = {:?};",
        flash75.chunks_exact(21).collect::<Vec<_>>()
    )
    .unwrap();
    fs::write(target.join("sparklink_catalog.rs"), rust).unwrap();
}
