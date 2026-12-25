use std::{fmt::Write, fs, path::Path};

fn numbers(values: &str) -> Vec<u16> {
    values
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| match value.strip_prefix("0x") {
            Some(hex) => u16::from_str_radix(hex, 16).unwrap(),
            None => value.parse().unwrap(),
        })
        .collect()
}

pub fn write_catalog(target: &Path) {
    let path = "../HallJoyProject/HallJoy/corsair_k70_tkl_protocol.h";
    println!("cargo:rerun-if-changed={path}");
    let header = fs::read_to_string(path).expect("read K70 factory catalog");
    let layouts = super::rows(&header, "Layout kLayouts[] = {");
    let mut output = String::from("static LAYOUTS: &[Layout] = &[\n");
    let mut regions = Vec::new();
    for layout in layouts.split("}},").filter(|row| !row.trim().is_empty()) {
        let (fields, tables) = layout
            .trim()
            .strip_prefix('{')
            .unwrap()
            .split_once('"')
            .unwrap();
        let [region, count]: [u16; 2] = numbers(fields).try_into().unwrap();
        let (product, tables) = tables.split_once('"').unwrap();
        let (hid, curves) = tables.split_once('}').unwrap();
        let hid = numbers(hid.split_once('{').unwrap().1);
        let curves = numbers(curves.split_once('{').unwrap().1);
        assert_eq!(hid.len(), usize::from(count));
        assert_eq!(hid.len(), curves.len());
        assert_eq!(hid.iter().filter(|&&key| key == 0).count(), 2);
        assert!(hid.iter().all(|&key| key < 0x484));
        assert!(curves.iter().all(|&curve| curve < 3));
        regions.push(region);
        writeln!(
            output,
            "Layout {{ region: {region}, keys: &{hid:?}, curves: &{curves:?} }},"
        )
        .unwrap();
        assert_eq!(
            product,
            match region {
                1 => "K70PROTKL-1B1C-2B14-ANSI",
                2 => "K70PROTKL-1B1C-2B14-ISO",
                4 => "K70PROTKL-1B1C-2B14-JIS",
                _ => panic!("unexpected K70 region"),
            }
        );
    }
    assert_eq!(regions, [1, 2, 4]);
    output.push_str("];\nstatic CURVES: [[u16; 41]; 3] = [\n");
    let table = super::rows(&header, "kCurves[][kTravelSteps + 1] = {");
    let mut count = 0;
    for curve in table.split('{').skip(1) {
        let curve = numbers(curve.split_once('}').unwrap().0);
        assert_eq!(curve.len(), 41);
        assert!(curve.windows(2).all(|pair| pair[0] < pair[1]));
        writeln!(output, "{curve:?},").unwrap();
        count += 1;
    }
    assert_eq!(count, 3);
    output.push_str("];\n");
    fs::write(target.join("k70_catalog.rs"), output).expect("write K70 Rust catalog");
}
