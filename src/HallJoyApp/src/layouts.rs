#[path = "layout_checks.rs"]
pub(crate) mod checks;
#[path = "factory_enter.rs"]
mod factory_enter;

use crate::{
    profiles::read_profile,
    store::invalid,
};
#[cfg(test)]
use crate::store;
use halljoy_mapping::gamepad_profile::ProfileDocument;
use std::{fs, io, path::Path};

struct BuiltinKey {
    label: &'static str,
    hid: u16,
    row: i32,
    rect: [i32; 4],
    notch: [i32; 2],
}

struct Builtin {
    name: &'static str,
    label: &'static str,
    brand: &'static str,
    keys: &'static [BuiltinKey],
}

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../HallJoyApp/catalog/desktop_layouts.rs"));

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../HallJoyApp/catalog/desktop_variants.rs"));

// Keep the migration reference immutable. New native layouts register
// once for the selector, profile resolver and catalog audit.
use halljoy_mapping::nuphy::bloody;
use halljoy_mapping::w669::{dharma, fizz};
use halljoy_mapping::vendor_hid::logitech_rapid::g512x;
use halljoy_mapping::rongyuan::{AKKO_TMR_PRESET, MX82_ANSI, MX82_ISO};

// Keep existing profile names stable. Only the combined caption changes.
const AKKO_75_GROUP: &str = "Akko 5075 V3 HE + 5075 V5 HE ANSI";
const AKKO_75_LABEL: &str = "Akko 5075 V3 HE / 5075 V5 HE / 5075 V5 TMR ANSI";

// The frozen identity and old saved profiles include the region twice.
const LEGACY_G84: &str = "EPOMAKER G84 HE JIS JIS";
const G84_JIS: &str = "EPOMAKER G84 HE JIS";

fn preset_name(name: &str) -> &str {
    if name.eq_ignore_ascii_case(LEGACY_G84) { G84_JIS } else { name }
}

fn aliases() -> impl Iterator<Item = (&'static str, &'static str)> {
    ALIASES.iter().copied().chain([
        (AKKO_TMR_PRESET, AKKO_75_GROUP),
        (AKKO_75_LABEL, AKKO_75_GROUP),
    ])
}

fn variants() -> impl Iterator<Item = (&'static str, &'static str, &'static [BuiltinKey])> {
    VARIANTS.iter().map(|&(n,b,k)| (preset_name(n),b,k)).chain([(AKKO_TMR_PRESET, "Akko", G_AKKO_5075_V3_HE_ANSI)])
}

static MS98_KEYS: [BuiltinKey; bloody::KEYS.len()] = {
    let mut keys = [const { BuiltinKey {
        label: "", hid: 0, row: 0, rect: [0; 4], notch: [0; 2],
    } }; bloody::KEYS.len()];
    let mut i = 0;
    while i < keys.len() {
        let (hid, label, rect) = bloody::KEYS[i];
        keys[i] = BuiltinKey { label, hid, row: (rect[1] + 15) / 46, rect, notch: [0; 2] };
        i += 1;
    }
    keys
};

static DHARMA_KEYS: [BuiltinKey; dharma::KEYS.len()] = {
    let mut keys = [const { BuiltinKey {
        label: "", hid: 0, row: 0, rect: [0; 4], notch: [0; 2],
    } }; dharma::KEYS.len()];
    let mut i = 0;
    while i < keys.len() {
        let (_, usage, label, rect) = dharma::KEYS[i];
        keys[i] = BuiltinKey {
            label, hid: usage as u16, row: (rect[1] + 15) / 46, rect,
            notch: if usage == 0x28 { [13, 42] } else { [0, 0] },
        };
        i += 1;
    }
    keys
};
// Keep the original Fizz ANSI preset and its labels. The two regional
// layouts differ at Enter, the Shift row and the extra International1 key.
// Rectangles use the same scaled vendor coordinates as the ANSI import.
const fn fizz_regional<const N: usize>(br: bool) -> [BuiltinKey; N] {
    let mut keys = [const { BuiltinKey {
        label: "", hid: 0, row: 0, rect: [0; 4], notch: [0; 2],
    } }; N];
    let mut i = 0;
    let mut out = 0;
    let mut letter_x = 88;
    while i < G_REDRAGON_K617_HE_ANSI.len() {
        let src = &G_REDRAGON_K617_HE_ANSI[i];
        let mut key = BuiltinKey { ..*src };
        match key.hid {
            49 => {
                key = BuiltinKey { label: "Enter", hid: 40, row: 1,
                    rect: [616,46,64,87], notch: [13,42] };
            }
            40 => {
                key = BuiltinKey { label: "\\", hid: 50, row: 2,
                    rect: [581,91,42,42], notch: [0; 2] };
            }
            225 => {
                keys[out] = BuiltinKey { rect: [0,137,56,42], row: 3, ..key };
                out += 1;
                key = BuiltinKey { label: "<>", hid: 100, row: 3,
                    rect: [60,137,42,42], notch: [0; 2] };
            }
            229 => {
                if br {
                    keys[out] = BuiltinKey { label: "Intl /", hid: 135, row: 3,
                        rect: [562,137,42,42], notch: [0; 2] };
                    out += 1;
                }
                key.rect = if br { [608,137,75,42] } else { [562,137,118,42] };
            }
            _ if key.rect[1] == 137 => {
                // Starting at Z, ten keys at a pitch of 38 vendor units.
                key.rect[0] = (6 * letter_x + 2) / 5;
                letter_x += 38;
            }
            _ => {}
        }
        key.row = (key.rect[1] + 15) / 46;
        keys[out] = key;
        out += 1;
        i += 1;
    }
    assert!(out == N);
    keys
}
// ATK Hub 3.2.35 rs8_air.json. Rows below the function keys share
// Hex80 coordinates, with Menu between right Alt and Fn. RS8 has
// separate F-key groups and no Hex80 media key after F12.
// Do not change the original Hex80 preset or any persisted edits to it.
const fn rs8_ansi() -> [BuiltinKey; 87] {
    let mut keys = [const { BuiltinKey { label: "", hid: 0, row: 0, rect: [0; 4], notch: [0; 2] } }; 87];
    let mut i = 0;
    const FUNCTION_ROW: [[i32; 2]; 16] = [
        [0, 42], [92, 43], [138, 42], [184, 42],
        [229, 43], [296, 43], [342, 42], [388, 42],
        [433, 43], [500, 43], [546, 42], [592, 42],
        [637, 43], [694, 42], [739, 43], [785, 42],
    ];
    while i < keys.len() {
        let src = &G_ATK_HEX80_ANSI[i];
        keys[i] = if i < FUNCTION_ROW.len() {
            let [x, w] = FUNCTION_ROW[i];
            BuiltinKey { rect: [x, 0, w, 42], ..*src }
        } else if src.hid == 231 {
            BuiltinKey { label: "Menu", hid: 101, ..*src }
        } else {
            BuiltinKey { ..*src }
        };
        i += 1;
    }
    keys
}
// MagCrate Common87 and Common88_de, 47-unit pitch. The legends on
// ISO-DE change, but key identities remain the physical HID positions.
const fn mx82_layout<const N: usize>(de: bool) -> [BuiltinKey; N] {
    let mut keys = [const { BuiltinKey {
        label: "", hid: 0, row: 0, rect: [0; 4], notch: [0; 2],
    } }; N];
    let mut i = 0;
    let mut n = 0;
    let mut x = 0;
    while i < G_RY_LAYOUT_2703.len() {
        let src = &G_RY_LAYOUT_2703[i];
        let y = [0, 50, 97, 144, 191, 238][src.row as usize];
        let width = match src.hid {
            42 => 90,
            43 => 66,
            49 => 68,
            57 => 75,
            40 => 106,
            225 => 100,
            229 => 128,
            44 => 288,
            224 | 226 | 227 | 228 | 230 | 0x409 | 101 => 56,
            _ => 44,
        };
        x = match src.hid {
            41 | 53 | 43 | 57 | 225 | 224 => 0,
            58 => 78, 62 => 297, 66 => 516,
            70 | 73 | 76 | 80 => 707,
            82 => 754,
            _ => x,
        };
        let mut key = BuiltinKey { rect: [x, y, width, 44], ..*src };
        if de {
            key.label = match src.hid {
                28 => "Z", 29 => "Y", 53 => "^", 45 => "ß", 46 => "´",
                47 => "Ü", 48 => "+", 51 => "Ö", 52 => "Ä", 56 => "-",
                _ => key.label,
            };
            match src.hid {
                49 => key = BuiltinKey { label: "Enter", hid: 40, row: 2,
                    rect: [633, 97, 68, 91], notch: [9, 44] },
                40 => key = BuiltinKey { label: "#", hid: 50, row: 3,
                    rect: [595, 144, 44, 44], notch: [0; 2] },
                225 => {
                    keys[n] = BuiltinKey { rect: [0, 191, 53, 44], ..key };
                    n += 1;
                    key = BuiltinKey { label: "<>", hid: 100, row: 4,
                        rect: [56, 191, 44, 44], notch: [0; 2] };
                }
                _ => {}
            }
        }
        keys[n] = key;
        n += 1;
        i += 1;
        x += width + 3;
    }
    assert!(n == N);
    keys
}

// The ISO board differs from ANSI at Enter, # and the split left Shift.
const fn g512x_layout<const N: usize>(iso: bool) -> [BuiltinKey; N] {
    let mut keys = [const { BuiltinKey {
        label: "", hid: 0, row: 0, rect: [0; 4], notch: [0; 2],
    } }; N];
    let mut i = 0;
    let mut n = 0;
    while i < g512x::KEYS.len() {
        let (_, hid, label, rect) = g512x::KEYS[i];
        let row = (rect[1] + 15) / 46;
        let mut key = BuiltinKey { label, hid, row, rect, notch: [0; 2] };
        if iso {
            match hid {
                0x31 => key = BuiltinKey { label: "Enter", hid: 0x28, row,
                    rect: [621, 101, 65, 88], notch: [12, 42] },
                0x28 => key = BuiltinKey { label: "#", hid: 0x32, row,
                    rect: [587, 147, 42, 42], notch: [0; 2] },
                0xe1 => {
                    keys[n] = BuiltinKey { rect: [0, 193, 53, 42], ..key };
                    n += 1;
                    key = BuiltinKey { label: "<>", hid: g512x::ISO_KEY, row,
                        rect: [58, 193, 42, 42], notch: [0; 2] };
                }
                _ => {}
            }
        }
        keys[n] = key;
        n += 1;
        i += 1;
    }
    assert!(n == N);
    keys
}

include!("../catalog/gamakay_tk75_uk.rs");
include!("../catalog/manual_layouts.rs");
const TK75_HE_V2_UK: &str = "GamaKay TK75 HE V2 UK ISO";

static NATIVE: &[Builtin] = &[
    Builtin {
        name: TK75_HE_V2_UK, label: TK75_HE_V2_UK, brand: "GamaKay", keys: TK75_HE_V2_UK_KEYS,
    },
    Builtin {
        name: bloody::PRESET, label: bloody::PRESET, brand: "Bloody", keys: &MS98_KEYS,
    },
    Builtin {
        name: MX82_ANSI, label: MX82_ANSI, brand: "CHERRY XTRFY", keys: &mx82_layout::<87>(false),
    },
    Builtin {
        name: MX82_ISO, label: MX82_ISO, brand: "CHERRY XTRFY", keys: &mx82_layout::<88>(true),
    },
    // Same Common83_SG9015 geometry as board 2335, distinct from Akko BY.
    Builtin {
        name: halljoy_mapping::rongyuan::TAC75_RY_PRESET,
        label: halljoy_mapping::rongyuan::TAC75_RY_PRESET,
        brand: "Akko", keys: G_RY_LAYOUT_2335,
    },
    Builtin {
        name: halljoy_mapping::vendor_hid::RS8_ANSI, label: halljoy_mapping::vendor_hid::RS8_ANSI,
        brand: "ATK", keys: &rs8_ansi(),
    },
    Builtin {
        name: g512x::ANSI, label: g512x::ANSI, brand: "Logitech G", keys: &g512x_layout::<81>(false),
    },
    Builtin {
        name: g512x::ISO, label: g512x::ISO, brand: "Logitech G", keys: &g512x_layout::<82>(true),
    },
    Builtin {
        name: dharma::PRESET, label: dharma::PRESET, brand: "Redragon", keys: &DHARMA_KEYS,
    },
    Builtin {
        name: fizz::ISO, label: fizz::ISO, brand: "Redragon", keys: &fizz_regional::<62>(false),
    },
    Builtin {
        name: fizz::ABNT2, label: fizz::ABNT2, brand: "Redragon", keys: &fizz_regional::<63>(true),
    },
];

// Keep the original WASD identifier so older settings and saved edits still resolve.
// These are real layouts, so the editor and an already running overlay use the same keys.
pub(crate) const GAME_LAYOUTS: [&str; 6] = [
    "WASD Only", "Arrows Only", "WASD + Space", "WASD + Shift + Ctrl + Space", "QWER + DF", "DFJK",
];

const fn cap(label: &'static str, hid: u16, col: i32, row: i32, span: i32) -> BuiltinKey {
    BuiltinKey { label, hid, row, rect: [48 * col, 46 * row, 48 * span - 6, 40], notch: [0; 2] }
}

const fn cluster(index: usize, keys: &'static [BuiltinKey]) -> Builtin {
    let name = GAME_LAYOUTS[index];
    Builtin { name, label: name, brand: "Other", keys }
}

static GAME_CLUSTERS: &[Builtin] = &[
    cluster(1, &[
        cap("Up", 82, 1, 0, 1),
        cap("Left", 80, 0, 1, 1), cap("Down", 81, 1, 1, 1), cap("Right", 79, 2, 1, 1),
    ]),
    cluster(2, &[
        cap("W", 26, 1, 0, 1),
        cap("A", 4, 0, 1, 1), cap("S", 22, 1, 1, 1), cap("D", 7, 2, 1, 1),
        cap("Space", 44, 0, 2, 3),
    ]),
    cluster(3, &[
        cap("W", 26, 2, 0, 1),
        cap("Shift", 225, 0, 1, 1), cap("A", 4, 1, 1, 1), cap("S", 22, 2, 1, 1), cap("D", 7, 3, 1, 1),
        cap("Ctrl", 224, 0, 2, 1), cap("Space", 44, 1, 2, 3),
    ]),
    cluster(4, &[
        cap("Q", 20, 0, 0, 1), cap("W", 26, 1, 0, 1), cap("E", 8, 2, 0, 1), cap("R", 21, 3, 0, 1),
        cap("D", 7, 2, 1, 1), cap("F", 9, 3, 1, 1),
    ]),
    cluster(5, &[
        cap("D", 7, 0, 0, 1), cap("F", 9, 1, 0, 1), cap("J", 13, 2, 0, 1), cap("K", 14, 3, 0, 1),
    ]),
];

fn builtins() -> impl Iterator<Item = Builtin> {
    BUILTINS.iter().chain(NATIVE).chain(MANUAL).chain(GAME_CLUSTERS).map(|item| Builtin {
        name: preset_name(item.name),
        label: preset_name(item.label),
        ..*item
    })
}

// Even when a saved override has its own catalog row, a historical device
// name still belongs to the keyboard picker. Check identity, never the brand
// inherited by a user copy or a suffix such as " - Imported".
pub(crate) fn factory_name(name: &str) -> bool {
    let name = preset_name(name);
    name.eq_ignore_ascii_case(RETIRED_K4)
        || builtins().any(|entry| entry.name.eq_ignore_ascii_case(name))
        || aliases().any(|(alias, _)| alias.eq_ignore_ascii_case(name))
}

pub const DEFAULT: &str = "Generic 100% ANSI";
const RETIRED_K4: &str = "Keychron K4 HE";
const REPLACEMENT_K4: &str = "Keychron K4 HE ANSI - Imported";

fn display_name(name:&str,brand:&str)->String{
    if brand == "Akko" && name.eq_ignore_ascii_case(AKKO_75_GROUP) {
        return AKKO_75_LABEL.into();
    }
    let display=if brand=="Keychron" { name.strip_suffix(" - Imported").unwrap_or(name) } else {name};
    display.replace(" + ", if GAME_LAYOUTS.contains(&name) { "+" } else { " / " })
}

impl From<&BuiltinKey> for Key {
    fn from(key:&BuiltinKey)->Self{
        Self {label:key.label.into(),hid:key.hid,row:key.row,packed_x:None,
            rect:key.rect,notch:key.notch}
    }
}


#[cfg(feature = "desktop")]
pub(crate) fn has_preset(name:&str)->bool{
    builtins().any(|preset|preset.name==preset_name(name)&&!preset.keys.is_empty())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub label: String,
    pub hid: u16,
    pub row: i32,
    // Preserve the serialized coordinate while the rendered layout is spaced.
    pub packed_x: Option<i32>,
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Options {
    pub automatic: bool,
    pub gap: i32,
    pub revision: i32,
}
impl Default for Options {
    fn default() -> Self { Self { automatic: false, gap: 8, revision: 0 } }
}

pub fn arrange(keys: &mut [Key], automatic: bool, gap: i32) {
    if !automatic {
        // Preserve the complete manual layout when even one auto position
        // does not fit the editable range. Never stack keys at the edge.
        let restore = keys.iter().any(|k| !(0..=4000).contains(&k.rect[0]));
        for key in keys {
            if let Some(x) = key.packed_x.take() && restore { key.rect[0] = x; }
        }
        return;
    }
    use halljoy_mapping::layout_spacing::{Slot, positions};
    let slots: Vec<_> = keys.iter_mut().map(|key| Slot {
        row: key.row, x: *key.packed_x.get_or_insert(key.rect[0]), width: key.rect[2],
    }).collect();
    let mut x = vec![0; keys.len()];
    positions(&slots, gap, &mut x);
    for (key, left) in keys.iter_mut().zip(x) { key.rect[0] = left; }
}

// Keep the exact filename (.INI is valid on a case-sensitive filesystem)
// and a change detector for comments and future fields the parser ignores.
// We also compare the decoded layout before replacing a user file.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct DiskSource {
    pub file: std::ffi::OsString,
    fingerprint: u64,
}

#[derive(Clone)]
pub struct Layout {
    pub(crate) disk: Option<DiskSource>,
    pub options: Options,
    pub name: String,
    pub label: String,
    pub brand: String,
    pub keys: Vec<Key>,
}

impl Layout {
    // Build a session-only view. Never save a firmware assignment over the
    // manufacturer's physical geometry or use a previously remapped label.
    pub fn assigned(&self, pairs: &[(u16, u16)], unassigned: &str) -> Self {
        use halljoy_mapping::verified_layout::{o3c_labels, O3C_FACTORY, O3C_SWITCHES};
        let mut result = self.clone();
        let physical = o3c_labels(pairs);
        for key in &mut result.keys {
            let hid = if let Some(labels) = physical {
                let Some(i) = O3C_FACTORY.iter().position(|&factory| factory == key.hid) else { continue };
                key.hid = O3C_SWITCHES[i];
                if labels[i] == 0 || labels[i] == key.hid {
                    key.label = format!("Key {}", i + 1);
                    continue;
                }
                labels[i]
            } else {
                let Some(&(_, hid)) = pairs.iter().find(|&&(original, _)| original == key.hid) else { continue };
                if hid == key.hid { continue; }
                key.hid = hid;
                hid
            };
            key.label = if hid == 0 {
                unassigned.to_owned()
            } else if let Some(target) = self.keys.iter().find(|target| target.hid == hid) {
                target.label.clone()
            } else {
                builtins().flat_map(|layout| layout.keys)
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
    pub(crate) fn stock() -> impl Iterator<Item=Layout> {
        builtins()
            .map(|builtin| Layout {
                disk: None,
                options: Options::default(),
                name: builtin.name.into(),
                label: if builtin.name == AKKO_75_GROUP { AKKO_75_LABEL.into() } else { display_name(builtin.label,builtin.brand) },
                brand: builtin.brand.into(),
                keys: factory_enter::keys(builtin.name, builtin.keys),
            })
    }

    pub fn load(directory: &Path) -> io::Result<Self> {
        let mut items: Vec<_> = Self::stock().collect();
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
                    if path.file_stem().is_some_and(|stem|stem.eq_ignore_ascii_case(RETIRED_K4)) {
                        continue;
                    }
                    match Layout::load(&path) {
                        Ok(layout) if layout.unedited_merged_source() => continue,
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
        let name = if name.eq_ignore_ascii_case(RETIRED_K4) {REPLACEMENT_K4} else {preset_name(name)};
        let exact=|name:&str|self.items.iter().position(|l|l.name.eq_ignore_ascii_case(name));
        // A saved edit only applies to its exact variant. An unedited legacy
        // copy was filtered at load time and resolves to its shared preset.
        exact(name).or_else(|| {
            let (_,canonical)=aliases().find(|(alias,_)|alias.eq_ignore_ascii_case(name))?;
            exact(canonical)
        })
    }
}

impl Layout {
    fn unedited_merged_source(&self) -> bool {
        if self.options.automatic || self.options.gap!=8 ||
            !aliases().any(|(a,canonical)|a.eq_ignore_ascii_case(&self.name)
                && !canonical.eq_ignore_ascii_case(a)) {
            return false;
        }
        let Some((_,brand,keys))=variants().find(|(n,_,_)|n.eq_ignore_ascii_case(&self.name))
            else {return false;};
        self.brand==brand && self.keys.len()==keys.len() &&
            self.keys.iter().zip(keys).all(|(a,b)|a.hid==b.hid && a.row==b.row &&
                a.rect==b.rect && a.notch==b.notch && a.label==b.label)
    }

    pub fn built_in(&self) -> bool {
        builtins().any(|entry| entry.name.eq_ignore_ascii_case(&self.name))
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        Self::decode(path, &Self::file_bytes(path)?)
    }

    pub(crate) fn file_bytes(path: &Path) -> io::Result<Vec<u8>> {
        if !fs::symlink_metadata(path)?.is_file() {
            return Err(invalid("Layout must be a regular file."));
        }
        read_profile(path, true)?.ok_or_else(|| invalid("Missing layout file."))
    }

    pub(crate) fn decode(path: &Path, bytes: &[u8]) -> io::Result<Self> {
        use std::hash::{DefaultHasher, Hasher};
        let mut digest = DefaultHasher::new();
        digest.write(bytes);
        let doc = ProfileDocument::parse(bytes).map_err(invalid)?;
        let name = preset_name(path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .ok_or_else(|| invalid("Invalid layout filename."))?)
            .to_owned();
        let brand = doc
            .get("LayoutPreset", "Brand")
            .filter(|value| !value.trim().is_empty())
            .or_else(|| builtins().find(|b| b.name.eq_ignore_ascii_case(&name)).map(|b| b.brand))
            .or_else(|| variants().find(|(n, _, _)| n.eq_ignore_ascii_case(&name)).map(|(_, b, _)| b))
            .unwrap_or("Custom")
            .to_owned();
        let field = |key: &str| doc.get("LayoutPreset", key);
        let number = |value: &str| value.trim().parse::<i32>().map_err(invalid);
        let optional = |name, default, limit| {
            let value = field(name).map(number).transpose()?.unwrap_or(default);
            if !(0..=limit).contains(&value) {
                return Err(invalid(format!("Invalid {name}.")));
            }
            Ok(value)
        };
        let options = Options {
            automatic: optional("UniformSpacing", 0, 1)? != 0,
            gap: optional("UniformGap", 8, 4096)?.min(120),
            revision: optional("BuiltinGeometryRevision", 0, i32::MAX)?,
        };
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
                row: packed.row,
                packed_x: None,
                rect: [x, y, width, height],
                notch,
            });
        }
        arrange(&mut keys, options.automatic, options.gap);
        let layout = Self {
            disk: Some(DiskSource {
                file: path.file_name().ok_or_else(|| invalid("Invalid layout filename."))?.into(),
                fingerprint: digest.finish(),
            }),
            options,
            label: display_name(&name,&brand),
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
            !(0..=4000).contains(&key.packed_x.unwrap_or(x))
                || !(0..=20).contains(&key.row)
                || self.options.automatic != key.packed_x.is_some()
                || !(0..=4000).contains(&y)
                || !(halljoy_mapping::editor_geometry::COMPACT_MIN..=600).contains(&width)
                || !(halljoy_mapping::editor_geometry::COMPACT_MIN..=600).contains(&height)
                || !halljoy_mapping::remap_scene::halljoy_layout_shape_v1(width, height, notch, step)
                || key.label.chars().count() > 120
        }) {
            return Err(invalid("Check the key coordinates, size and notch."));
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn save(&self, path: &Path, replace: bool) -> io::Result<()> {
        store::write(path, &self.encode()?, replace)
    }

    pub(crate) fn encode(&self) -> io::Result<Vec<u8>> {
        self.validate()?;
        let mut doc = ProfileDocument::default();
        doc.set("HallJoyPersistence", "SchemaVersion", 1);
        doc.set("HallJoyPersistence", "Kind", "LayoutPreset");
        doc.set("LayoutPreset", "Brand", &self.brand);
        doc.set("LayoutPreset", "Count", self.keys.len());
        doc.set("LayoutPreset", "UniformSpacing", u8::from(self.options.automatic));
        doc.set("LayoutPreset", "UniformGap", self.options.gap);
        doc.set("LayoutPreset", "BuiltinGeometryRevision", self.options.revision);
        for (index, key) in self.keys.iter().enumerate() {
            let [display_x, y, w, h] = key.rect;
            let x = key.packed_x.unwrap_or(display_x);
            let label = key
                .label
                .replace('\\', "\\\\")
                .replace('|', "\\|")
                .replace('\r', "\\r")
                .replace('\n', "\\n");
            doc.set(
                "LayoutPreset",
                &format!("K{index}"),
                format!("{}|{}|{x}|{w}|{h}|{label}", key.hid, key.row),
            );
            doc.set("LayoutPreset", &format!("Y{index}"), y);
            doc.set("LayoutPreset", &format!("NotchW{index}"), key.notch[0]);
            doc.set("LayoutPreset", &format!("NotchY{index}"), key.notch[1]);
        }
        Ok(doc.serialize())
    }
}

#[test]
fn g84_jis_resolves_old_profiles_and_keeps_user_edits() {
    let c = Catalog { items: Catalog::stock().collect(), warnings: Vec::new() };
    let i = c.index(G84_JIS).unwrap();
    let mut layout = c.items[i].clone();
    assert_eq!(layout.name, G84_JIS);
    assert_eq!(layout.label, G84_JIS);
    assert_eq!(c.index(LEGACY_G84), Some(i));
    assert_ne!(c.index("EPOMAKER G84 HE ANSI"), Some(i));
    let identity = halljoy_mapping::verified_layout::find("rongyuan-stream", "RY1B-3703").unwrap();
    assert_eq!(c.index(identity), Some(i));
    let file = format!("{LEGACY_G84}.ini");
    layout.keys.iter_mut().find(|k| k.hid == 40).unwrap().notch = [0, 0];
    let saved = Layout::decode(Path::new(&file), &layout.encode().unwrap()).unwrap();
    assert_eq!(saved.name, G84_JIS);
    assert_eq!(saved.disk.unwrap().file, std::ffi::OsString::from(file));
    assert_eq!(saved.keys, layout.keys);
}

#[test]
fn all_catalog_variants_and_legacy_aliases_reserve_their_keyboard_names() {
    for name in builtins().map(|b| b.name)
        .chain(variants().map(|v| v.0))
        .chain(aliases().map(|a| a.0))
        .chain([RETIRED_K4, LEGACY_G84]) {
        assert!(factory_name(&name.to_ascii_lowercase()), "{name}");
    }
    assert!(!factory_name("WASD Only18"));
    assert!(!factory_name("My keyboard - Imported"));
}

#[test]
fn legacy_layout_brand_uses_only_exact_catalog_identity() {
    let model = Catalog::stock().find(|l| l.name == AKKO_75_GROUP).unwrap();
    let mut doc = ProfileDocument::parse(&model.encode().unwrap()).unwrap();
    doc.remove("LayoutPreset", "Brand");
    let bytes = doc.serialize();
    let path = std::path::PathBuf::from(format!("{}.ini", model.name));
    let restored = Layout::decode(&path, &bytes).unwrap();
    assert_eq!(restored.brand, model.brand);
    assert_eq!(restored.label, model.label);
    assert_eq!(Layout::decode(Path::new("Akko Unknown ISO.ini"), &bytes).unwrap().brand, "Custom");
    doc.set("LayoutPreset", "Brand", "Personal");
    assert_eq!(Layout::decode(&path, &doc.serialize()).unwrap().brand, "Personal");
}

#[test]
fn windows_spacing_round_trip_keeps_manual_positions_and_exact_y() {
    let dir = std::env::temp_dir().join(format!("halljoy-layout-spacing-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let src = dir.join("Windows.INI");
    let bytes = b"[LayoutPreset]\r\nCount=2\r\nUniformSpacing=1\r\nUniformGap=12\r\nBuiltinGeometryRevision=17\r\nK0=4|1|10|40|40|A\r\nY0=95\r\nK1=7|1|75|30|40|D\r\nY1=46\r\n";
    store::write(&src, bytes, false).unwrap();
    let mut l = Layout::load(&src).unwrap();
    assert_eq!(l.disk.as_ref().unwrap().file, "Windows.INI");
    assert_eq!(l.options, Options { automatic: true, gap: 12, revision: 17 });
    assert_eq!(l.keys[0].rect, [10, 95, 40, 40]);
    assert_eq!(l.keys[1].rect, [62, 46, 30, 40]);
    assert_eq!(l.keys[1].packed_x, Some(75));
    let out = dir.join("Linux.ini");
    l.save(&out, false).unwrap();
    let round_trip = Layout::load(&out).unwrap();
    assert_eq!(round_trip.options, l.options);
    assert_eq!(round_trip.keys, l.keys);
    l.options.automatic = false;
    arrange(&mut l.keys, false, 12);
    assert!(l.keys.iter().all(|k| k.packed_x.is_none()));
    assert_eq!(l.keys[1].rect[0], 62);
    l.save(&out, true).unwrap();
    assert_eq!(Layout::load(&out).unwrap().keys, l.keys);
    let invalid = String::from_utf8_lossy(bytes).replace("Y0=95", "Y0=4001");
    assert!(Layout::decode(&src, invalid.as_bytes()).is_err());
    assert!(Layout::file_bytes(&dir).is_err());
    fs::remove_file(src).unwrap();
    fs::remove_file(out).unwrap();
    fs::remove_dir(dir).unwrap();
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
    fn o3c_labels_never_collapse_physical_bindings() {
        let layout = Catalog::stock().find(|item| item.name == "SayoDevice O3C ANSI").unwrap();
        let mapped = layout.assigned(&[(0x470, 4), (0x471, 4), (0x472, 0x472)], "unused");
        let keys: Vec<_> = mapped.keys.iter().map(|k| (k.hid, k.label.as_str())).collect();
        assert_eq!(keys, [(0x470, "A"), (0x471, "A"), (0x472, "Key 3")]);
        assert_eq!(layout.keys[0].hid, 29);
    }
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

#[cfg(test)]
#[test]
fn shared_identity_presets_exist_in_desktop_catalog() {
    // Includes ANSI/ISO/JIS/ABNT2 and alternate wired and receiver tokens.
    let catalog = Catalog::load(&std::path::PathBuf::new()).unwrap();
    let mut missing = std::collections::BTreeSet::new();
    for name in halljoy_mapping::verified_layout::presets() {
        if catalog.index(name).is_none() {
            missing.insert(name);
        }
    }
    assert!(missing.is_empty(), "Missing Windows identity presets: {missing:?}");
}

/// Produce the same eleven columns used by the layout and support audits.
/// A variant is reported only after both the legacy INI and the current
/// name have resolved through the application's persistence code.
#[cfg(not(target_os="android"))]
pub(crate) fn inventory(out:&mut impl io::Write)->io::Result<()>{
    let catalog=Catalog {items:Catalog::stock().collect(),warnings:Vec::new()};
    let mut counted=std::collections::BTreeSet::new();
    let mut names=std::collections::BTreeSet::new();
    let resolve=|name:&str|catalog.index(name).ok_or_else(||invalid(format!("Unknown preset {name}")));
    if resolve(RETIRED_K4)?!=resolve(REPLACEMENT_K4)? {return Err(invalid("K4 layout migration"));}
    let native = NATIVE.iter().chain(MANUAL).chain(GAME_CLUSTERS).map(|item| (item.name, item.brand, item.keys));
    for (name,brand,keys) in variants().chain(native) {
        let i=resolve(name)?;
        let preset=&catalog.items[i];
        if !names.insert(name) || preset.brand!=brand || keys.is_empty() || keys.len()!=preset.keys.len(){
            return Err(invalid(format!("Duplicate or incomplete layout source {name}")));
        }
        let mut profile=ProfileDocument::default();
        for requested in [name,&preset.name] {
            profile.set("KeyboardLayout","Automatic",0);
            profile.set("KeyboardLayout","PresetName",requested);
            profile.set("InputOverlay","LayoutPresetName",requested);
            let restored=ProfileDocument::parse(&profile.serialize()).map_err(invalid)?;
            for (section,key) in [("KeyboardLayout","PresetName"),("InputOverlay","LayoutPresetName")]{
                if restored.get(section,key).and_then(|n|catalog.index(n))!=Some(i){
                    return Err(invalid(format!("Preset round trip {name}")));
                }
            }
        }
        let source=Layout{
            name:name.into(),label:display_name(name,brand),brand:brand.into(),disk:None,
            options:Default::default(),keys:factory_enter::keys(name, keys)
        };
        factory_enter::check(name, &source.keys)?;
        if name == preset.name && preset.keys != source.keys {
            return Err(invalid(format!("Selector/export geometry mismatch: {name}")));
        }
        // Combined source names like "PRO / MAX" are profile identifiers.
        // On disk the editor substitutes a hyphen for each path separator.
        let file_name=name.replace('/',"-");
        let path=std::path::PathBuf::from(format!("{file_name}.ini"));
        let mut loaded=Layout::decode(&path,&source.encode().map_err(|e|invalid(format!("{name}: {e}")))?)?;
        if loaded.keys!=source.keys || loaded.brand!=source.brand || loaded.name!=file_name {
            return Err(invalid(format!("Layout geometry round trip {name}")));
        }
        if name!=preset.name {
            // Validate legacy source matching with the original identifier.
            loaded.name.clone_from(&source.name);
            if !loaded.unedited_merged_source(){return Err(invalid(format!("Unmerged variant {name}")));}
            loaded.keys[0].rect[0]+=1;
            if loaded.unedited_merged_source(){return Err(invalid(format!("Lost edit for {name}")));}
        }
        counted.insert(i);
        for key in &source.keys {
            let [x,y,w,h]=key.rect;
            let [nw,ny]=key.notch;
            writeln!(out,"{brand}\t{name}\t{}\t{}\t{x}\t{y}\t{w}\t{h}\t{nw}\t{ny}\t{}",preset.label,key.hid,key.label)?;
        }
    }
    if counted.len()!=catalog.items.len(){return Err(invalid("Unaccounted builtin preset"));}
    Ok(())
}

#[cfg(all(test,not(target_os="android")))]
#[test]
fn all_source_names_reopen_with_the_original_geometry(){
    inventory(&mut io::sink()).unwrap();
}

#[cfg(all(test,not(target_os="android")))]
#[test]
fn unedited_legacy_alias_is_absorbed_and_an_edit_becomes_selectable(){
    let path=std::env::temp_dir().join(format!("halljoy-layout-alias-{}",std::process::id()));
    fs::create_dir(&path).unwrap();
    let name="MonsGeek M1 V5 TMR ANSI";
    let canonical="MonsGeek M1 V5 HE + TMR ANSI";
    let file=path.join(format!("{name}.ini"));
    let c=Catalog::load(&path).unwrap();
    let expected=c.index(canonical).unwrap();
    assert_eq!(c.index(name),Some(expected));
    let mut layout=c.items[expected].clone();
    layout.save(&file,false).unwrap();
    let unedited=Catalog::load(&path).unwrap();
    assert_eq!(unedited.items.len(),c.items.len());
    assert_eq!(unedited.index(name),Some(expected));
    layout.keys[0].label="Edited".into();
    layout.save(&file,true).unwrap();
    let edited=Catalog::load(&path).unwrap();
    assert_eq!(edited.items.len(),c.items.len()+1);
    assert_ne!(edited.index(name),edited.index(canonical));
    assert_eq!(edited.items[edited.index(name).unwrap()].keys,layout.keys);
    assert_eq!(edited.index("Keychron K4 HE"),edited.index(REPLACEMENT_K4));
    fs::remove_file(file).unwrap();
    fs::remove_dir(path).unwrap();
}

#[cfg(test)]
#[test]
fn tk75_uk_iso_hit_regions_and_round_trip() {
    let dir = std::env::temp_dir().join(format!("halljoy-layout-tk75-uk-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let stock = Catalog::load(&dir).unwrap();
    let mut board = stock.items[stock.index(TK75_HE_V2_UK).unwrap()].clone();

    let at = |x: f32, y: f32| board.keys.iter()
        .filter(|key| key.contains(x, y)).map(|key| key.hid).collect::<Vec<_>>();
    assert_eq!(at(650., 120.), [40]); // Upper part of Enter
    assert_eq!(at(650., 149.), [40]);
    assert!(at(650., 150.).is_empty());
    assert!(at(650., 155.).is_empty());
    assert_eq!(at(650., 156.), [50]);
    assert_eq!(at(670., 170.), [40]); // Lower part of Enter
    assert_eq!(at(650., 170.), [50]); // # beside the cutout
    assert!(at(657., 170.).is_empty()); // Gap between them

    // Every drawn key has a channel on board 3138. Its factory map has one
    // more usage, the ANSI backslash, which this keyboard has no key for.
    let wired = halljoy_mapping::rongyuan::wired_profile(3138, 0x3151, 0x5030).unwrap();
    let drawn: std::collections::BTreeSet<_> = board.keys.iter().map(|key| key.hid).collect();
    let mut channels: std::collections::BTreeSet<_> =
        wired.keys.iter().copied().filter(|&hid| hid != 0).collect();
    assert_eq!(drawn.len(), board.keys.len());
    assert!(channels.remove(&49));
    assert_eq!(drawn, channels);
    assert_eq!(wired.layout, Some(TK75_HE_V2_UK));

    // A saved edit replaces the preset instead of adding a second entry.
    board.keys[0].label = "Edited".into();
    board.save(&dir.join(format!("{TK75_HE_V2_UK}.ini")), false).unwrap();
    let saved = Catalog::load(&dir).unwrap();
    assert_eq!(saved.items.len(), stock.items.len());
    assert_eq!(saved.items[saved.index(TK75_HE_V2_UK).unwrap()].keys, board.keys);
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(test)]
#[test]
fn manual_layouts_are_complete_and_never_selected_automatically() {
    let counts: Vec<_> = MANUAL.iter().map(|item| (item.name, item.keys.len())).collect();
    assert_eq!(counts, [
        ("IQUNIX EZ75 HE ANSI", 82), ("IQUNIX EZ80 HE ANSI", 87),
        ("Akko 3061S HE ANSI", 61), ("IQUNIX EZ60 HE ANSI", 61),
        ("IQUNIX EZ63 HE ANSI", 64), ("MelGeek MADE84 Pro ANSI", 84),
        ("Razer Huntsman V3 HE Magnetic Mini 65% ANSI", 68),
        ("LUMINKEY Magger68 HE Performance ANSI", 68),
        ("Varmilo Minilo75 HE ANSI", 81), ("EPOMAKER HE30", 36),
    ]);
    for item in MANUAL {
        assert!(halljoy_mapping::verified_layout::presets().all(|name| name != item.name));
        for (i, a) in item.keys.iter().enumerate() {
            assert_ne!(a.hid, 0, "{}: {}", item.name, a.label);
            let [x, y, w, h] = a.rect;
            for b in &item.keys[i + 1..] {
                let [u, v, r, t] = b.rect;
                assert!(x + w <= u || u + r <= x || y + h <= v || v + t <= y,
                    "{}: {} overlaps {}", item.name, a.label, b.label);
                assert!(a.hid != b.hid, "{}: usage {} repeats", item.name, a.hid);
            }
        }
    }
}

#[cfg(test)]
#[test]
fn iqunix_super_uses_the_physical_position_of_each_model() {
    for (keys, usage, row) in [(EZ63_HE_KEYS, 229, 3), (EZ80_HE_KEYS, 231, 5)] {
        let key = keys.iter().find(|k| k.label == "Super").unwrap();
        assert_eq!((key.hid, key.row), (usage, row));
    }
}
