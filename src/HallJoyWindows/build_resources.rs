//! Native PE resources. No rc.exe, Visual Studio project or C headers.
//! All resource numbers used by the published app remain stable.
use std::{env, fs, path::PathBuf};

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency><dependentAssembly>
    <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0"
      processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
  </dependentAssembly></dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security><requestedPrivileges>
      <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
    </requestedPrivileges></security>
  </trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2,PerMonitor</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application>
  </compatibility>
</assembly>"#;

#[derive(Default)]
struct Buffer(Vec<u8>);
impl Buffer {
    fn word(&mut self, x: u16) {
        self.0.extend(x.to_le_bytes());
    }
    fn dword(&mut self, x: u32) {
        self.0.extend(x.to_le_bytes());
    }
    fn align(&mut self) {
        self.0.resize(self.0.len().next_multiple_of(4), 0);
    }
    fn wide(&mut self, x: &str) {
        for c in x.encode_utf16().chain([0]) {
            self.word(c);
        }
    }
    fn block(&mut self, key: &str, kind: u16, length: u16, contents: impl FnOnce(&mut Self)) {
        self.align();
        let start = self.0.len();
        self.word(0);
        self.word(length);
        self.word(kind);
        self.wide(key);
        self.align();
        contents(self);
        let size = u16::try_from(self.0.len() - start).unwrap().to_le_bytes();
        self.0[start..start + 2].copy_from_slice(&size);
    }
    fn resource(&mut self, kind: u16, name: u16, body: &[u8]) {
        self.align();
        self.dword(u32::try_from(body.len()).unwrap());
        self.dword(32);
        self.word(0xffff);
        self.word(kind);
        self.word(0xffff);
        self.word(name);
        self.dword(0);
        self.word(if kind == 0 { 0 } else { 0x1030 });
        self.word(if kind == 0 { 0 } else { 0x409 });
        self.dword(0);
        self.dword(0);
        self.0.extend_from_slice(body);
        self.align();
    }
    fn icons(&mut self, file: &[u8]) {
        assert_eq!(file[..4], [0, 0, 1, 0]);
        let count = u16::from_le_bytes(file[4..6].try_into().unwrap());
        assert!((1..256).contains(&count));
        let mut group = Buffer(file[..6].to_vec());
        for (item, n) in file[6..6 + 16 * count as usize]
            .chunks_exact(16)
            .zip(1..=count)
        {
            let bytes = u32::from_le_bytes(item[8..12].try_into().unwrap()) as usize;
            let start = u32::from_le_bytes(item[12..16].try_into().unwrap()) as usize;
            assert!(bytes > 0);
            self.resource(3, n, &file[start..start + bytes]);
            group.0.extend_from_slice(&item[..12]);
            group.word(n);
        }
        // The full and small icons have identical image sets.
        self.resource(14, 107, &group.0);
        self.resource(14, 108, &group.0);
    }
}

fn version(number: &str) -> Vec<u8> {
    let mut v = Buffer::default();
    let [a, b, c, d]: [u16; 4] = number
        .split('.')
        .map(|s| s.parse().unwrap())
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    let major = (a as u32) << 16 | b as u32;
    let minor = (c as u32) << 16 | d as u32;
    v.block("VS_VERSION_INFO", 0, 52, |v| {
        for field in [
            0xfeef04bd, 0x00010000, major, minor, major, minor, 0x3f, 0, 0x40004, 1, 0, 0, 0,
        ] {
            v.dword(field);
        }
        v.block("StringFileInfo", 1, 0, |v| {
            v.block("040904B0", 1, 0, |v| {
                for (name, value) in [
                    ("CompanyName", "HallJoy"),
                    (
                        "FileDescription",
                        "HallJoy analog keyboard to virtual gamepad",
                    ),
                    ("FileVersion", number),
                    ("InternalName", "HallJoy"),
                    ("OriginalFilename", "HallJoy.exe"),
                    ("ProductName", "HallJoy"),
                    ("ProductVersion", number),
                ] {
                    v.block(name, 1, (value.encode_utf16().count() + 1) as u16, |v| {
                        v.wide(value)
                    });
                }
            })
        });
        v.block("VarFileInfo", 1, 0, |v| {
            v.block("Translation", 0, 4, |v| {
                v.word(0x409);
                v.word(1200);
            })
        });
    });
    v.0
}

// Obtain the dependency and font notices from this exact locked desktop
// graph. Keep the two original resources unchanged and compress just the
// appendix. No Cargo or Python process is needed on the user's machine.
fn rust_notices() -> Vec<u8> {
    for path in [
        "Cargo.toml",
        "Cargo.lock",
        "../HallJoyRust/Cargo.toml",
        "../../tools/rust_notices.py",
        "../../tools/package_common.py",
        "../../docs/legal/rust",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
    let output = std::process::Command::new("python")
        .args([
            "-B",
            "../../tools/rust_notices.py",
            "Windows",
            "--zlib-stdout",
        ])
        .output()
        .expect("collect Windows dependency notices");
    assert!(
        output.status.success() && !output.stdout.is_empty(),
        "collect Windows dependency notices: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

pub(super) fn link(number: &str) {
    let get = |path: &str| {
        println!("cargo:rerun-if-changed={path}");
        fs::read(path).unwrap_or_else(|e| panic!("HallJoy resource {path}: {e}"))
    };
    let mut buf = Buffer::default();
    buf.resource(0, 0, &[]);
    buf.icons(&get("../HallJoyApp/catalog/HallJoy.ico"));
    buf.resource(16, 1, &version(number));
    buf.resource(24, 1, MANIFEST.as_bytes());
    for (id, path) in [
        (
            132,
            "../HallJoyProject/third_party/ViGEmBus/ViGEmBus_1.22.0_x64_x86_arm64.exe",
        ),
        (133, "../../LICENSE"),
        (134, "../../THIRD_PARTY_NOTICES.md"),
    ] {
        let data = get(path);
        assert!(!data.is_empty());
        buf.resource(10, id, &data);
    }
    buf.resource(10, 135, &rust_notices());
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("halljoy.res");
    if fs::read(&path).ok().as_ref() != Some(&buf.0) {
        fs::write(&path, buf.0).expect("emit HallJoy resources");
    }
    // The linker of the ARM64 build adds no manifest of its own.
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bin=HallJoy=/MANIFEST:NO");
    }
    println!("cargo:rustc-link-arg-bin=HallJoy={}", path.display());
}
