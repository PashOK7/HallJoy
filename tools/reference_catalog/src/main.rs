//! Read-only migration audit. Only the private output directory is created.
//! The normal application and its build scripts never import legacy source.
use std::{env, fs, path::{Path,PathBuf}};
mod app_data;
mod core_data;

fn same(path: &Path, expected: &[u8]) {
    let actual=fs::read(path).unwrap_or_else(|e|panic!("{}: {e}",path.display()));
    if actual!=expected {
        if let (Ok(a),Ok(b))=(std::str::from_utf8(&actual),std::str::from_utf8(expected)) {
            if a.replace("\r\n","\n")==b.replace("\r\n","\n"){return;}
        }
        let pos=actual.iter().zip(expected).position(|(a,b)|a!=b)
            .unwrap_or_else(||actual.len().min(expected.len()));
        panic!("{}: differs from frozen reference at byte {pos}",path.display());
    }
}

fn main(){
    let mut args=env::args_os().skip(1);
    let target=std::path::absolute(PathBuf::from(args.next().expect("supply a new audit directory"))).unwrap();
    assert!(args.next().is_none());
    fs::create_dir(&target).expect("a new empty audit directory");
    let src=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src").canonicalize().unwrap();
    let core=src.join("HallJoyRust");
    let app=src.join("HallJoyApp");
    env::set_current_dir(&core).unwrap();
    core_data::export(target.clone());
    env::set_current_dir(&app).unwrap();
    app_data::export(target.clone());

    let mut count=0;
    for entry in fs::read_dir(&target).unwrap(){
        let entry=entry.unwrap();
        let bytes=fs::read(entry.path()).unwrap();
        let name=entry.file_name();
        match name.to_str().unwrap(){
            "VERSION"=>same(&app.join("VERSION"),&bytes),
            "input_overlay.html"|"desktop_icon.png"|"desktop_layouts.rs"|"desktop_variants.rs"=>
                same(&app.join("catalog").join(&name),&bytes),
            "support_rules.rs"=>{
                let tokens=std::str::from_utf8(&bytes).unwrap().lines().next().unwrap()
                    .strip_prefix("const TOKENS: &[(&str,u64)] = &").unwrap().strip_suffix(';').unwrap();
                same(&core.join("catalog/layout_tokens.rs"),format!("{tokens}\n").as_bytes());
            }
            _=>same(&core.join("catalog").join(&name),&bytes),
        }
        count+=1;
    }
    assert_eq!(count,42);
    same(&app.join("catalog/HallJoy.ico"), &fs::read(src.join("HallJoyProject/HallJoy/HallJoy.ico")).unwrap());
    println!("PASS {count} data exports and the original multi-resolution icon");
}
