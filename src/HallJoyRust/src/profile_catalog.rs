//! Shared GameProfiles.ini and portable .hjprofile records.
use crate::{
    gamepad_profile::ProfileDocument as Doc, input_shortcuts, profile_storage::parse_unsigned,
};
use std::io::{self, Error, ErrorKind};
fn invalid() -> Error {
    Error::new(
        ErrorKind::InvalidData,
        "Invalid HallJoy profile or game rule",
    )
}
pub const MAX_RULES: usize = 512;
pub const MAX_KEYS: usize = 12;
fn leaf(exe: &str) -> &str {
    exe.rsplit(['\\', '/']).next().unwrap_or_default()
}
fn clean(s: &str, n: usize) -> bool {
    s.encode_utf16().count() <= n && !s.chars().any(|c| c < ' ')
}
pub fn stem(s: &str) -> bool {
    if s.trim() != s
        || s.is_empty()
        || s.ends_with('.')
        || !clean(s, 80)
        || s.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
    {
        return false;
    }
    !reserved_device(s)
}

/// Also applies to layout files with a different length limit.
pub fn reserved_device(s: &str) -> bool {
    let name = s
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        name.as_str(),
        "CON" | "PRN" | "NUL" | "AUX" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        name.strip_prefix(prefix).is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rule {
    pub exe: String,
    pub profile: String,
    pub title: String,
    pub path: String,
}
impl Rule {
    pub fn valid(&self) -> bool {
        stem(&self.profile)
            && !self.exe.trim().is_empty()
            && clean(&self.exe, 32767)
            && clean(&self.path, 32767)
            && clean(&self.title, 120)
    }
    pub fn same_target(&self, b: &Self) -> bool {
        same(&self.exe, &b.exe) && same(&self.title, &b.title)
    }
}
fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || ((!a.is_ascii() || !b.is_ascii()) && a.to_lowercase() == b.to_lowercase())
}
fn number(doc: &Doc, section: &str, key: &str, max: u32, required: bool) -> io::Result<u32> {
    let raw = doc.get(section, key).unwrap_or_default();
    if raw.is_empty() && !required {
        return Ok(0);
    }
    if raw.len() > 32 {
        return Err(invalid());
    }
    parse_unsigned(&raw.encode_utf16().collect::<Vec<_>>(), max).ok_or_else(invalid)
}
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Catalog {
    pub enabled: bool,
    pub follow: bool,
    pub notify: bool,
    pub next: u32,
    pub automatic: u32,
    pub keys: Vec<(String, u32)>,
    pub games: Vec<Rule>,
}
impl Catalog {
    pub fn read(doc: &Doc) -> io::Result<Self> {
        let old = match doc.get("Profiles", "Version") {
            Some("1") => true,
            Some("2") => false,
            _ => return Err(invalid()),
        };
        let n = number(doc, "Profiles", "Count", MAX_RULES as u32, true)?;
        let flag = |name| number(doc, "Profiles", name, 1, false).map(|v| v == 1);
        let shortcut = |section: &str, key: &str| {
            let v = number(doc, section, key, 4095, false)?;
            if !input_shortcuts::valid(v) {
                return Err(invalid());
            }
            Ok(v)
        };
        let mut c = Self {
            enabled: flag("Automatic")?,
            ..Default::default()
        };
        if !old {
            c.follow = flag("FocusLoss")?;
            c.notify = flag("Notify")?;
            c.next = shortcut("Profiles", "NextShortcut")?;
            c.automatic = shortcut("Profiles", "AutoShortcut")?;
            let count = number(doc, "Profiles", "ShortcutCount", MAX_KEYS as u32, false)?;
            for i in 0..count {
                let s = format!("Shortcut{i}");
                let name = doc.get(&s, "Profile").ok_or_else(invalid)?;
                let v = shortcut(&s, "Shortcut")?;
                if !stem(name) || v == 0 || c.keys.iter().any(|(p, key)| same(p, name) || *key == v)
                {
                    return Err(invalid());
                }
                c.keys.push((name.to_owned(), v));
            }
        }
        let mut seen = std::collections::BTreeSet::new();
        for i in 0..n {
            let s = format!("Game{i}");
            let get = |key| doc.get(&s, key).unwrap_or_default().to_owned();
            let r = Rule {
                exe: get("Exe"),
                profile: get("Profile"),
                title: if old { String::new() } else { get("Title") },
                path: if old { String::new() } else { get("Path") },
            };
            if !r.valid() || !seen.insert((r.exe.to_lowercase(), r.title.to_lowercase())) {
                return Err(invalid());
            }
            c.games.push(r);
        }
        if old {
            for i in 0..c.games.len() {
                let g = &c.games[i];
                let name = leaf(&g.exe);
                if name == g.exe || name.is_empty() {
                    continue;
                }
                let shared = c.games.iter().enumerate().any(|(j, r)| {
                    j != i
                        && ((same(leaf(&r.exe), name) && !same(&r.profile, &g.profile))
                            || same(&r.exe, name))
                });
                let name = name.to_owned();
                let g = &mut c.games[i];
                g.path = g.exe.clone();
                if !shared {
                    g.exe = name;
                }
            }
        }
        Ok(c)
    }
    pub fn write(&self, doc: &mut Doc) -> io::Result<()> {
        for (key, prefix, limit) in [
            ("Count", "Game", MAX_RULES),
            ("ShortcutCount", "Shortcut", MAX_KEYS),
        ] {
            let old = number(doc, "Profiles", key, limit as u32, false)?;
            for i in 0..old {
                doc.remove_section(&format!("{prefix}{i}"));
            }
        }
        for (k, v) in [
            ("Version", 2),
            ("Count", self.games.len() as u32),
            ("Automatic", self.enabled as u32),
            ("FocusLoss", self.follow as u32),
            ("Notify", self.notify as u32),
            ("NextShortcut", self.next),
            ("AutoShortcut", self.automatic),
            ("ShortcutCount", self.keys.len() as u32),
        ] {
            doc.set("Profiles", k, v);
        }
        for (i, (name, key)) in self.keys.iter().enumerate() {
            let section = format!("Shortcut{i}");
            doc.set(&section, "Profile", name);
            doc.set(&section, "Shortcut", key);
        }
        for (i, r) in self.games.iter().enumerate() {
            let section = format!("Game{i}");
            for (key, value) in [
                ("Exe", &r.exe),
                ("Path", &r.path),
                ("Title", &r.title),
                ("Profile", &r.profile),
            ] {
                doc.set(&section, key, value);
            }
        }
        if Self::read(doc)? != *self {
            return Err(invalid());
        }
        Ok(())
    }
}
pub fn strip_global(doc: &mut Doc) {
    for key in [
        "Window",
        "InputOverlay",
        "KeyboardLayout",
        "HallJoyExport",
        "LinuxShortcuts",
        "Profiles",
        "FactoryReset",
    ] {
        doc.remove_section(key);
    }
    for key in [
        "ActiveGlobalProfile",
        "BlockKeysAllowAltTab",
        "BlockKeysShortcut",
        "BlockKeysHotkey",
        "DiagnosticLogging",
    ] {
        doc.remove("Main", key);
    }
}
pub fn export(mut doc: Doc, name: &str, games: &[Rule]) -> io::Result<Vec<u8>> {
    if !stem(name) {
        return Err(invalid());
    }
    strip_global(&mut doc);
    doc.set("HallJoyExport", "Version", 1);
    doc.set("HallJoyExport", "Name", name);
    let mut n = 0;
    for game in games.iter().filter(|r| same(&r.profile, name)) {
        if !game.valid() || leaf(&game.exe).is_empty() || n >= MAX_RULES {
            return Err(invalid());
        }
        doc.set("HallJoyExport", &format!("Exe{n}"), leaf(&game.exe));
        doc.set("HallJoyExport", &format!("Title{n}"), &game.title);
        n += 1;
    }
    doc.set("HallJoyExport", "RuleCount", n);
    let bytes = doc.bundle().map_err(|_| invalid())?;
    if bytes.len() > 1024 * 1024 {
        return Err(invalid());
    }
    Ok(bytes)
}
pub fn imported(doc: &mut Doc, name: &str) -> io::Result<Vec<Rule>> {
    if doc
        .get("HallJoyExport", "Version")
        .is_some_and(|v| v != "1")
    {
        return Err(invalid());
    }
    let n = number(doc, "HallJoyExport", "RuleCount", MAX_RULES as u32, false)?;
    let mut rules = Vec::new();
    for i in 0..n {
        let field = |k| doc.get("HallJoyExport", &format!("{k}{i}")).unwrap_or("");
        let r = Rule {
            exe: leaf(field("Exe")).to_owned(),
            profile: name.to_owned(),
            title: field("Title").to_owned(),
            path: String::new(),
        };
        if r.valid() {
            rules.push(r)
        }
    }
    strip_global(doc);
    Ok(rules)
}

#[cfg(windows)]
mod bridge {
    use super::*;
    use std::ffi::c_void;
    type Emit = extern "C" fn(
        *mut c_void,
        u32,
        *const u16,
        *const u16,
        *const u16,
        *const u16,
        u32,
    ) -> bool;
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    fn send(c: &Catalog, ctx: *mut c_void, emit: Emit) -> bool {
        for r in &c.games {
            if !emit(
                ctx,
                0,
                wide(&r.profile).as_ptr(),
                wide(&r.exe).as_ptr(),
                wide(&r.title).as_ptr(),
                wide(&r.path).as_ptr(),
                0,
            ) {
                return false;
            }
        }
        let empty = wide("");
        for (name, key) in &c.keys {
            if !emit(
                ctx,
                1,
                wide(name).as_ptr(),
                empty.as_ptr(),
                empty.as_ptr(),
                empty.as_ptr(),
                *key,
            ) {
                return false;
            }
        }
        true
    }
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn halljoy_catalog_read_v1(
        text: *const u16,
        len: usize,
        flags: &mut [u32; 5],
        ctx: *mut c_void,
        emit: Emit,
    ) -> bool {
        if text.is_null() || len == 0 || len > 16 * 1024 * 1024 {
            return false;
        }
        // Windows already decoded the bounded file using its legacy code page.
        let Ok(text) = String::from_utf16(unsafe { std::slice::from_raw_parts(text, len) }) else {
            return false;
        };
        if text.contains('\0') {
            return false;
        }
        let Ok(doc) = Doc::parse(text.as_bytes()) else {
            return false;
        };
        let Ok(c) = Catalog::read(&doc) else {
            return false;
        };
        *flags = [
            c.enabled as u32,
            c.follow as u32,
            c.notify as u32,
            c.next,
            c.automatic,
        ];
        send(&c, ctx, emit)
    }

    #[derive(Copy, Clone)]
    #[repr(C)]
    pub struct Text {
        p: *const u16,
        len: usize,
    }
    impl Text {
        fn string(self) -> io::Result<String> {
            if self.len == 0 {
                return Ok(String::new());
            }
            if self.len > 16 * 1024 * 1024 || self.p.is_null() {
                return Err(invalid());
            }
            let s = String::from_utf16(unsafe { std::slice::from_raw_parts(self.p, self.len) })
                .map_err(|_| invalid())?;
            if s.contains('\0') {
                return Err(invalid());
            }
            Ok(s)
        }
    }
    #[repr(C)]
    pub struct Record {
        profile: Text,
        exe: Text,
        title: Text,
        path: Text,
        key: u32,
    }
    #[repr(C)]
    pub struct Request {
        stage: Text,
        source: Text,
        name: Text,
        flags: [u32; 5],
        rows: *const Record,
        count: usize,
    }
    fn encode(mode: u32, req: &Request, ctx: *mut c_void, emit: Option<Emit>) -> io::Result<()> {
        if req.count > MAX_RULES + MAX_KEYS {
            return Err(invalid());
        }
        let [enabled, follow, notify, next, automatic] = req.flags;
        let mut catalog = Catalog {
            enabled: enabled != 0,
            follow: follow != 0,
            notify: notify != 0,
            next,
            automatic,
            ..Default::default()
        };
        if req.count > 0 {
            if req.rows.is_null() {
                return Err(invalid());
            }
            for row in unsafe { std::slice::from_raw_parts(req.rows, req.count) } {
                let profile = row.profile.string()?;
                if row.key != 0 {
                    catalog.keys.push((profile, row.key));
                } else {
                    catalog.games.push(Rule {
                        profile,
                        exe: row.exe.string()?,
                        title: row.title.string()?,
                        path: row.path.string()?,
                    });
                }
            }
        }
        let mut doc = Doc::parse(req.source.string()?.as_bytes()).map_err(|_| invalid())?;
        let bytes = match mode {
            0 => {
                catalog.write(&mut doc)?;
                doc.serialize()
            }
            1 => export(doc, &req.name.string()?, &catalog.games)?,
            2 => {
                catalog.games = imported(&mut doc, "Imported")?;
                if !send(&catalog, ctx, emit.ok_or_else(invalid)?) {
                    return Err(invalid());
                }
                doc.bundle().map_err(|_| invalid())?
            }
            _ => return Err(invalid()),
        };
        // The host owns the temporary file and validates it through the
        // actual Windows loader before committing the destination.
        let path = req.stage.string()?;
        std::fs::OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(path)
            .and_then(|mut file| std::io::Write::write_all(&mut file, &bytes))
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn halljoy_profile_encode_v1(
        mode: u32,
        req: &Request,
        ctx: *mut c_void,
        emit: Option<Emit>,
    ) -> bool {
        encode(mode, req, ctx, emit).is_ok()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_and_portable_exports() {
        let mut d = Doc::default();
        let rule = Rule {
            exe: r"W:\Games\Demo.exe".into(),
            path: "private".into(),
            profile: "Игра".into(),
            title: "Race".into(),
        };
        let c = Catalog {
            enabled: true,
            follow: true,
            notify: true,
            next: 0x213,
            keys: vec![("Игра".into(), 61)],
            games: vec![rule],
            ..Default::default()
        };
        c.write(&mut d).unwrap();
        assert_eq!(
            Catalog::read(&Doc::parse(&d.serialize()).unwrap()).unwrap(),
            c
        );
        d.set("Profiles", "Count", 513);
        assert!(Catalog::read(&d).is_err());
        let mut profile = Doc::default();
        profile.set("Window", "Language", "ru");
        profile.set("Window", "MouseBlockShortcut", 0x210);
        profile.set("Window", "MidiBlockKeysShortcut", 0x20e);
        profile.set("Main", "BlockKeysShortcut", 0x20f);
        profile.set("Input", "BlockBoundKeys", 1);
        profile.set("Main", "ActiveGlobalProfile", "Default");
        profile.set("InputOverlay", "Port", 123);
        profile.set("KeyboardLayout", "PresetName", "Custom");
        let checkpoint = profile.clone();
        profile.set("Window", "Language", "de");
        profile.set("Input", "DeadzoneLow", 330);
        let restored = profile.restore_gameplay(&checkpoint);
        assert_eq!(restored.get("Window", "Language"), Some("de"));
        assert!(restored.get("Input", "DeadzoneLow").is_none());
        profile.drop_binding(0, 0, 0, 4, false, false).unwrap();
        let bytes = export(profile, "Игра", &c.games).unwrap();
        let mut read = Doc::profile(&bytes, None).unwrap();
        assert!(
            read.get("Window", "Language").is_none()
                && read.get("Window", "MouseBlockShortcut").is_none()
                && read.get("Window", "MidiBlockKeysShortcut").is_none()
                && read.get("Main", "BlockKeysShortcut").is_none()
                && read.get("Input", "BlockBoundKeys") == Some("1")
                && read.get("InputOverlay", "Port").is_none()
                && read.get("KeyboardLayout", "PresetName").is_none()
                && read.get("Main", "ActiveGlobalProfile").is_none()
        );
        let r = imported(&mut read, "Копия").unwrap();
        assert_eq!(r[0].exe, "Demo.exe");
        assert_eq!(r[0].title, "Race");
        assert_eq!(r[0].profile, "Копия");
        assert!(r[0].path.is_empty());
        assert!(read.get("HallJoyExport", "Name").is_none());
        assert!(Doc::actions(&read.configurations().unwrap()[0], 4).any(|a| a == 0));
    }
    #[test]
    fn old_paths_and_conflicts() {
        let d=Doc::parse(b"[Profiles]\nVersion=1\nCount=3\n[Game0]\nProfile=A\nExe=C:/x/game.exe\n[Game1]\nProfile=B\nExe=D:/x/game.exe\n[Game2]\nProfile=C\nExe=D:/x/solo.exe").unwrap();
        let c = Catalog::read(&d).unwrap();
        assert_eq!(c.games[0].exe, "C:/x/game.exe");
        assert_eq!(c.games[2].exe, "solo.exe");
        assert_eq!(c.games[2].path, "D:/x/solo.exe");
        assert!(!stem("COM2.txt") && !stem("../test") && !stem("A.") && stem("Гонки 春"));
    }
}
