use crate::{
    profiles::read_profile,
    store::{self, invalid},
};
use halljoy_mapping::gamepad_profile::ProfileDocument;
use std::{fs, io, path::Path};

struct BuiltinKey {
    label: &'static str,
    hid: u16,
    rect: [i32; 4],
    notch: [i32; 2],
}

struct Builtin {
    name: &'static str,
    label: &'static str,
    brand: &'static str,
    keys: &'static [BuiltinKey],
}

include!(concat!(env!("OUT_DIR"), "/desktop_layouts.rs"));

pub const DEFAULT: &str = "Generic 100% ANSI";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub label: String,
    pub hid: u16,
    pub rect: [i32; 4],
    pub notch: [i32; 2],
}

impl Key {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        let [left, top, width, height] = self.rect.map(|n| n as f32);
        let [cut, lower] = self.notch.map(|n| n as f32);
        let x = x - left;
        let y = y - top;
        x >= 0.0 && y >= 0.0 && x < width && y < height && !(x < cut && y >= lower)
    }
}

#[derive(Clone)]
pub struct Layout {
    pub name: String,
    pub label: String,
    pub brand: String,
    pub keys: Vec<Key>,
}

impl Layout {
    // Build a session-only view. Never save a firmware assignment over the
    // manufacturer's physical geometry or use a previously remapped label.
    pub fn assigned(&self, pairs: &[(u16, u16)], unassigned: &str) -> Self {
        let mut result = self.clone();
        for key in &mut result.keys {
            let Some(&(_, hid)) = pairs.iter().find(|&&(original, _)| original == key.hid) else { continue };
            if hid == key.hid { continue; }
            key.hid = hid;
            key.label = if hid == 0 {
                unassigned.to_owned()
            } else if let Some(target) = self.keys.iter().find(|target| target.hid == hid) {
                target.label.clone()
            } else {
                BUILTINS.iter().flat_map(|layout| layout.keys)
                    .find(|target| target.hid == hid)
                    .map_or_else(|| format!("HID {hid:02X}"), |target| target.label.to_owned())
            };
        }
        result
    }
}

pub struct Catalog {
    pub items: Vec<Layout>,
    pub warnings: Vec<String>,
}

impl Catalog {
    pub fn load(directory: &Path) -> io::Result<Self> {
        let mut items: Vec<_> = BUILTINS
            .iter()
            .map(|builtin| Layout {
                name: builtin.name.into(),
                label: {
                    let display = if builtin.brand == "Keychron" {
                        builtin.label.strip_suffix(" - Imported").unwrap_or(builtin.label)
                    } else {
                        builtin.label
                    };
                    display.replace(" + ", " / ")
                },
                brand: builtin.brand.into(),
                keys: builtin
                    .keys
                    .iter()
                    .map(|key| Key {
                        label: key.label.into(),
                        hid: key.hid,
                        rect: key.rect,
                        notch: key.notch,
                    })
                    .collect(),
            })
            .collect();
        let mut warnings = Vec::new();
        let mut custom = std::collections::BTreeSet::new();
        match fs::read_dir(directory) {
            Ok(entries) => {
                let mut entries = entries.collect::<io::Result<Vec<_>>>()?;
                entries.sort_by_key(|e| e.file_name());
                for entry in entries {
                    let path = entry.path();
                    if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("ini"))
                        || !entry.file_type()?.is_file()
                    {
                        continue;
                    }
                    match Layout::load(&path) {
                        Ok(layout) if custom.insert(layout.name.to_ascii_lowercase()) => {
                            // A saved edit of a factory preset takes precedence, just as on Windows.
                            if let Some(item) = items.iter_mut().find(|item| item.name.eq_ignore_ascii_case(&layout.name)) {
                                *item = layout;
                            } else {
                                items.push(layout);
                            }
                        }
                        Ok(_) => warnings.push(format!("Duplicate layout: {}", path.display())),
                        Err(error) => warnings.push(format!("{}: {error}", path.display())),
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        items.sort_by(|a, b| (&a.brand, &a.label).cmp(&(&b.brand, &b.label)));
        Ok(Self { items, warnings })
    }

    pub fn index(&self, name: &str) -> Option<usize> {
        let name = ALIASES
            .iter()
            .find(|(alias, _)| alias.eq_ignore_ascii_case(name))
            .map_or(name, |(_, canonical)| canonical);
        self.items
            .iter()
            .position(|layout| layout.name.eq_ignore_ascii_case(name))
    }
}

impl Layout {
    pub fn built_in(&self) -> bool {
        BUILTINS.iter().any(|entry| entry.name.eq_ignore_ascii_case(&self.name))
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        let bytes = read_profile(path, true)?.unwrap();
        let doc = ProfileDocument::parse(&bytes).map_err(invalid)?;
        let name = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .ok_or_else(|| invalid("Invalid layout filename."))?
            .to_owned();
        let brand = doc
            .get("LayoutPreset", "Brand")
            .unwrap_or("Custom")
            .to_owned();
        let field = |key: &str| doc.get("LayoutPreset", key);
        let number = |value: &str| value.trim().parse::<i32>().map_err(invalid);
        let count = field("Count")
            .map(number)
            .transpose()?
            .filter(|count| (1..=512).contains(count))
            .ok_or_else(|| invalid("Invalid layout key count."))?;
        let mut keys = Vec::new();
        for index in 0..count {
            let (packed, label) = field(&format!("K{index}"))
                .and_then(halljoy_mapping::remap_scene::unpack)
                .ok_or_else(|| invalid("Missing or invalid layout key."))?;
            let hid = packed.hid as u16;
            let (x, width, height) = (packed.x, packed.width, packed.height);
            let y = match field(&format!("Y{index}")).map(number).transpose()?.unwrap_or(-1) {
                -1 => packed.row * 46,
                y @ 0..=4000 => y,
                _ => return Err(invalid("Invalid layout key position.")),
            };
            let notch = [
                field(&format!("NotchW{index}"))
                    .map(number)
                    .transpose()?
                    .unwrap_or(0),
                field(&format!("NotchY{index}"))
                    .map(number)
                    .transpose()?
                    .unwrap_or(0),
            ];
            keys.push(Key {
                label,
                hid,
                rect: [x, y, width, height],
                notch,
            });
        }
        let layout = Self {
            label: name.clone(),
            name,
            brand,
            keys,
        };
        layout.validate()?;
        Ok(layout)
    }

    fn validate(&self) -> io::Result<()> {
        if !(1..=512).contains(&self.keys.len()) {
            return Err(invalid("A layout must have between 1 and 512 keys."));
        }
        if self.keys.iter().any(|key| {
            let [x, y, width, height] = key.rect;
            let [notch, step] = key.notch;
            !(0..=4000).contains(&x)
                || !(0..=4000).contains(&y)
                || !(18..=600).contains(&width)
                || !(18..=600).contains(&height)
                || !halljoy_mapping::remap_scene::halljoy_layout_shape_v1(width, height, notch, step)
                || key.label.chars().count() > 120
        }) {
            return Err(invalid("Check the key coordinates, size and notch."));
        }
        Ok(())
    }

    pub fn save(&self, path: &Path, replace: bool) -> io::Result<()> {
        self.validate()?;
        let mut doc = ProfileDocument::default();
        doc.set("HallJoyPersistence", "SchemaVersion", 1);
        doc.set("HallJoyPersistence", "Kind", "LayoutPreset");
        doc.set("LayoutPreset", "Brand", &self.brand);
        doc.set("LayoutPreset", "Count", self.keys.len());
        for (index, key) in self.keys.iter().enumerate() {
            let [x, y, w, h] = key.rect;
            let label = key
                .label
                .replace('\\', "\\\\")
                .replace('|', "\\|")
                .replace('\r', "\\r")
                .replace('\n', "\\n");
            doc.set(
                "LayoutPreset",
                &format!("K{index}"),
                format!("{}|{}|{x}|{w}|{h}|{label}", key.hid, (y / 46).min(20)),
            );
            doc.set("LayoutPreset", &format!("Y{index}"), y);
            doc.set("LayoutPreset", &format!("NotchW{index}"), key.notch[0]);
            doc.set("LayoutPreset", &format!("NotchY{index}"), key.notch[1]);
        }
        store::write(path, &doc.serialize(), replace)
    }
}

#[test]
fn rm_layout_assignments_preserve_stock_catalog_and_geometry() {
    let catalog = Catalog::load(&std::env::temp_dir().join("halljoy-no-custom-layouts")).unwrap();
    for board in [0x02040101, 0x06021901, 0x06050409, 0x0a021902, 0x16052201, 0x16052202, 0x2e022201] {
        let name = halljoy_mapping::vendor_hid::rm6x21::layout(board).unwrap();
        let original = &catalog.items[catalog.index(name).unwrap_or_else(|| panic!("{name}"))];
        let index = |hid| original.keys.iter().position(|k| k.hid == hid).unwrap();
        let (a, d, w) = (index(4), index(7), index(26));
        let mapped = original.assigned(&[(4, 7), (7, 4), (26, 0)], "Unassigned");
        assert_eq!(mapped.keys[a].rect, original.keys[a].rect);
        assert_eq!(mapped.keys[a].label, original.keys[d].label);
        assert_eq!(mapped.keys[d].label, original.keys[a].label);
        assert_eq!(mapped.keys[w].label, "Unassigned");
        assert_eq!(original.keys[w].hid, 26);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_and_iso_enter_geometry_are_available() {
        let directory =
            std::env::temp_dir().join(format!("halljoy-layout-test-{}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        let catalog = Catalog::load(&directory).unwrap();
        assert!(catalog.items.len() > 200);
        assert!(catalog.index(DEFAULT).is_some());
        let rs6 = &catalog.items[catalog.index("ATK RS6 + RS6 Ultra + RS6 Air ANSI").unwrap()];
        assert!(rs6.label.contains("RS6 V2"));
        assert_eq!(rs6.keys.len(), 68);
        let iso = catalog
            .items
            .iter()
            .find(|layout| layout.name.contains("K4 HE") && layout.name.contains("ISO"))
            .unwrap();
        assert!(!iso.label.ends_with(" - Imported"));
        assert!(catalog.items.iter().all(|l| !l.label.contains(" + ")));
        assert_eq!(catalog.items[catalog.index(&iso.name).unwrap()].name, iso.name);
        let enter = iso.keys.iter().find(|key| key.notch[0] > 0).unwrap();
        let [x, y, w, h] = enter.rect.map(|n| n as f32);
        assert!(enter.contains(x + 1.0, y + 1.0));
        assert!(!enter.contains(x + 1.0, y + h - 1.0));
        assert!(enter.contains(x + w - 1.0, y + h - 1.0));
        let path = directory.join("Layout.ini");
        iso.save(&path, false).unwrap();
        assert_eq!(Layout::load(&path).unwrap().keys, iso.keys);
        let mut edited = iso.clone();
        edited.keys[0].label = "Edited".into();
        edited.save(&directory.join(format!("{}.INI", iso.name)), false).unwrap();
        let updated = Catalog::load(&directory).unwrap();
        assert_eq!(updated.items[updated.index(&iso.name).unwrap()].keys, edited.keys);
        assert_eq!(updated.items.len(), catalog.items.len() + 1);
        fs::remove_dir_all(directory).unwrap();
    }
}
