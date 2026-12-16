use std::{env, fs, path::PathBuf};

mod build_layouts;

fn main() {
    let matrix = "../HallJoyProject/HallJoy/keychron_k4_slots.inc";
    println!("cargo:rerun-if-changed={matrix}");
    let source = fs::read_to_string(matrix).expect("read shared K4 HE ANSI matrix");
    let slots: Vec<_> = source
        .trim()
        .strip_suffix(',')
        .expect("expected trailing comma in shared matrix")
        .split(',')
        .map(str::trim)
        .map(|value| {
            let hex = value
                .strip_prefix("0x")
                .expect("expected hexadecimal HID usage");
            u16::from_str_radix(hex, 16).expect("expected HID usage")
        })
        .collect();
    let target = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo OUT_DIR"));
    fs::write(target.join("k4_slots.rs"), format!("{slots:?}")).expect("write matrix");
    if std::env::var_os("CARGO_FEATURE_DESKTOP").is_some() {
        build_layouts::extract(&target);
        let source = "../HallJoyProject/HallJoy/overlay_server.cpp";
        println!("cargo:rerun-if-changed={source}");
        let source = fs::read_to_string(source).expect("read shared OBS renderer");
        let body = source
            .split_once("static const char* OverlayHtml()")
            .and_then(|(_, body)| body.split_once("static bool OverlaySendAll("))
            .expect("find shared OBS renderer")
            .0;
        let fragments: Vec<_> = body
            .split(r#"R"HTML("#)
            .skip(1)
            .map(|part| {
                part.split_once(r#")HTML""#)
                    .expect("close OBS renderer string")
                    .0
            })
            .collect();
        let html = fragments
            .concat()
            .replace("<title></title>", "<title>HallJoy Input Overlay</title>");
        assert!(html.starts_with("<!doctype html>") && html.ends_with("</html>"));
        fs::write(target.join("input_overlay.html"), html).expect("write shared OBS renderer");
    }
}
