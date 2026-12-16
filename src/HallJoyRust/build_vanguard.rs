use std::{fmt::Write, fs, path::Path};

pub fn write_catalog(target: &Path) {
    let path = "../HallJoyProject/HallJoy/generated/corsair_vanguard_data.h";
    println!("cargo:rerun-if-changed={path}");
    let header = fs::read_to_string(path).expect("read Vanguard factory catalog");
    let mut output = String::from("static CURVES: [[u16; 41]; 18] = [\n");
    let mut curves = 0;
    for row in super::rows(&header, "kCurves[18][41] = {")
        .lines()
        .map(str::trim)
        .filter(|r| r.starts_with('{'))
    {
        let values = super::numbers(row.trim_end_matches(',').trim_matches(['{', '}']));
        assert_eq!(values.len(), 41);
        assert!(values.iter().all(|&value| value <= 1000));
        writeln!(output, "{values:?},").unwrap();
        curves += 1;
    }
    assert_eq!(curves, 18);
    output.push_str("];\nstatic LAYOUTS: &[Layout] = &[\n");
    let mut ids = Vec::new();
    for row in super::rows(&header, "kLayouts[] = {")
        .lines()
        .map(str::trim)
        .filter(|r| r.starts_with('{'))
    {
        let values = super::numbers(&row.trim_end_matches(',').replace(['{', '}'], ""));
        assert_eq!(values.len(), 2 + 100 + 139 + 100 + 6 * 135);
        let id = values[0];
        let count = values[1] as usize;
        assert!((98..=100).contains(&count));
        let keys = &values[2..102];
        assert!(keys[count..].iter().all(|&key| key == 0));
        assert!(keys.contains(&4) && keys.contains(&7) && keys.iter().all(|&key| key < 0x484));
        let sensors = &values[102..241];
        assert!(sensors.iter().all(|&slot| slot < 128));
        let factory = &values[241..341];
        let overrides: Vec<_> = values[341..].chunks_exact(135).collect();
        assert!(values[241..].iter().all(|&curve| curve < 18));
        writeln!(output, "Layout {{ id: {id}, count: {count}, keys: {keys:?}, sensors: {sensors:?}, factory: {factory:?}, overrides: {overrides:?} }},").unwrap();
        ids.push(id);
    }
    assert_eq!(ids, [1, 2, 4]);
    output.push_str("];\n");
    fs::write(target.join("vanguard_catalog.rs"), output).expect("write Vanguard factory catalog");
}
