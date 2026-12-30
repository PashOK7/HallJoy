//! Gamepad input from the native HallJoy settings and bindings INI formats.
use std::{borrow::Cow, cell::Cell, collections::BTreeMap, fmt};

#[path = "profile_document.rs"]
mod document;
pub use document::{CurveTarget, GAMEPAD_ACTIONS, ProfileDocument, valid_winmm_id};

use crate::{
    ACTION_COUNT, BUTTON_COUNT, Configuration, Depths, Frame, KEY_COUNT, MASK_CHUNKS,
    SIDE_CAPACITY, SIDE_COUNT, State, build_frame_from,
    curve_graph::{Definition, Point, RuntimeCurve},
    mouse_preview::{FIRST_HID, WHEEL_DOWN, WHEEL_UP},
    mouse_speed::MouseStickSettings,
    mouse_wheel::WheelSample,
    normalize_button_threshold,
};

pub const MAX_PADS: usize = crate::output_plan::CAPACITY;
const SIDES: [&str; SIDE_COUNT] = [
    "LX_Minus", "LX_Plus", "LY_Minus", "LY_Plus", "RX_Minus", "RX_Plus", "RY_Minus", "RY_Plus",
    "LT", "RT",
];
const BUTTONS: [&str; BUTTON_COUNT] = [
    "A",
    "B",
    "X",
    "Y",
    "LB",
    "RB",
    "Back",
    "Start",
    "Guide",
    "LS",
    "RS",
    "DpadUp",
    "DpadDown",
    "DpadLeft",
    "DpadRight",
];

#[derive(Debug)]
pub struct ProfileError(String);

impl fmt::Display for ProfileError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.0)
    }
}

impl std::error::Error for ProfileError {}

fn invalid(section: &str, key: &str) -> ProfileError {
    ProfileError(format!("Invalid or missing [{section}] {key}"))
}

type Result<T> = std::result::Result<T, ProfileError>;

#[derive(Default)]
struct Ini<'a>(BTreeMap<String, BTreeMap<String, &'a str>>);

impl<'a> Ini<'a> {
    fn parse(text: &'a str) -> Result<Self> {
        let text=text.trim_end_matches('\0');
        if text.contains('\0'){return Err(ProfileError("Embedded NUL in profile".into()))}
        let mut ini = Self::default();
        let mut section = String::new();
        let mut count=0usize;
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with([';', '#']) {
                continue;
            }
            if let Some(name) = line.strip_prefix('[') {
                section = name
                    .split_once(']')
                    .ok_or_else(|| {
                        ProfileError(format!("Unclosed INI section on line {}", index + 1))
                    })?
                    .0
                    .trim()
                    .to_ascii_lowercase();
            } else if let Some((key, value)) = line.split_once('=') {
                count+=1;
                if count>131072 {return Err(ProfileError("Too many profile entries".into()))}
                let key = key.trim().to_ascii_lowercase();
                let value = value.trim();
                let unquoted = value
                    .strip_prefix('"')
                    .and_then(|v| v.strip_suffix('"'))
                    .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
                    .unwrap_or(value);
                if let Some(values) = ini.0.get_mut(&section) {
                    values.entry(key).or_insert(unquoted);
                } else {
                    ini.0
                        .insert(section.clone(), BTreeMap::from([(key, unquoted)]));
                }
            }
        }
        Ok(ini)
    }

    fn get(&self, section: &str, key: &str) -> Option<&'a str> {
        self.0
            .get(&section.to_ascii_lowercase())?
            .get(&key.to_ascii_lowercase())
            .copied()
    }

    fn number(&self, section: &str, key: &str, default: u32) -> Result<u32> {
        self.get(section, key)
            .filter(|text| !text.is_empty())
            .map_or(Ok(default), |text| {
                unsigned(text).ok_or_else(||invalid(section,key))
            })
    }

    fn section(&self, section: &str) -> impl Iterator<Item = (&str, &str)> {
        self.0
            .get(&section.to_ascii_lowercase())
            .into_iter()
            .flat_map(|values| values.iter().map(|(key, value)| (key.as_str(), *value)))
    }
}

fn decode(bytes: &[u8]) -> Result<Cow<'_, str>> {
    if let Some(data) = bytes.strip_prefix(&[0xff, 0xfe]) {
        if data.len() % 2 != 0 {
            return Err(ProfileError("Incomplete UTF-16 profile".into()));
        }
        let units: Vec<_> = data
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        return String::from_utf16(&units)
            .map(Cow::Owned)
            .map_err(|_| ProfileError("Invalid UTF-16 profile".into()));
    }
    // Old Win32 INIs can contain ANSI labels. The binding/settings keys and their
    // values below are ASCII, and labels are never modified by this reader.
    Ok(String::from_utf8_lossy(
        bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes),
    ))
}

fn validate_header(ini: &Ini<'_>, bindings_only: bool) -> Result<bool> {
    let bundle = ini
        .get("HallJoyProfile", "BundleVersion")
        .filter(|s| !s.is_empty());
    let schema = ini
        .get("HallJoyPersistence", "SchemaVersion")
        .filter(|s| !s.is_empty());
    let kind = ini
        .get("HallJoyPersistence", "Kind")
        .filter(|s| !s.is_empty());
    let is_settings = kind.is_some_and(|s| {
        s.eq_ignore_ascii_case("Settings") || s.eq_ignore_ascii_case("ProfileSettings")
    });
    let is_bindings = kind.is_some_and(|s| s.eq_ignore_ascii_case("Bindings"));
    match (bundle, schema, kind) {
        (None, None, None) => Ok(false),
        (Some("1"), Some("1"), Some(_)) if !bindings_only && is_settings => Ok(true),
        (None, Some("1"), Some(_)) if is_bindings || (!bindings_only && is_settings) => Ok(false),
        _ => Err(ProfileError(
            "Unsupported HallJoy profile format or version".into(),
        )),
    }
}

fn unsigned(text: &str) -> Option<u32> {
    let s = text.trim_matches([' ', '\t']);
    let (radix, digits) = if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        (16, hex)
    } else {
        (10, s)
    };
    if digits.is_empty() || digits.starts_with('+') {
        return None;
    }
    u32::from_str_radix(digits, radix).ok()
}

fn hid(text: &str) -> Option<usize> {
    unsigned(text)
        .map(|v| v as usize)
        .filter(|&value| value < KEY_COUNT)
}

fn read_pad(ini: &Ini<'_>, pad: usize, bundle: bool, input: &Ini<'_>) -> Result<Configuration> {
    let prefix = format!("Pad{}", pad + 1);
    let axes = format!("{prefix}_Axes");
    let triggers = format!("{prefix}_Triggers");
    let buttons = format!("{prefix}_Buttons");
    let mut sides = [[0; SIDE_CAPACITY]; SIDE_COUNT];
    for (index, base) in SIDES.iter().enumerate() {
        let section = if index < 8 { &axes } else { &triggers };
        let row = &mut sides[index];
        let mut used = 0;
        for slot in 1..=SIDE_CAPACITY {
            let key = if slot == 1 {
                Cow::Borrowed(*base)
            } else {
                Cow::Owned(format!("{base}{slot}"))
            };
            let Some(text) = ini.get(section, &key).filter(|s| !s.is_empty()) else {
                if bundle && slot == 1 {
                    return Err(invalid(section, &key));
                }
                continue;
            };
            let code = hid(text).ok_or_else(|| invalid(section, &key))? as u16;
            if code != 0 && !row[..used].contains(&code) {
                row[used] = code;
                used += 1;
            }
        }
        let field = format!("{base}_Compound");
        let mask = match ini.get(section, &field).filter(|s| !s.is_empty()) {
            Some(value) => value.parse::<u8>().map_err(|_| invalid(section, &field))?,
            None => u8::from(used != 0),
        };
        if (mask as usize) >> used != 0 {
            return Err(invalid(section, &field));
        }
        for (slot, key) in row.iter_mut().enumerate() {
            if mask & (1 << slot) != 0 { *key |= crate::COMPOUND_KEY; }
        }
    }

    let mut button_masks = [[0; MASK_CHUNKS]; BUTTON_COUNT];
    for (value, button) in button_masks.iter_mut().zip(BUTTONS) {
        if let Some(list) = ini.get(&buttons, button) {
            for code in list
                .split(|ch: char| ch == ',' || ch == ';' || ch.is_ascii_whitespace())
                .filter(|s| !s.is_empty())
            {
                let key = hid(code)
                    .filter(|&value| value != 0)
                    .ok_or_else(|| invalid(&buttons, button))?;
                value[key / 64] |= 1u64 << (key % 64);
            }
        } else if bundle {
            return Err(invalid(&buttons, button));
        }
    }
    Ok(Configuration {
        sides,
        button_masks,
        snappy_joystick: u8::from(input.number("Input", "SnappyJoystick", 0)? != 0),
        last_key_priority: u8::from(input.number("Input", "LastKeyPriority", 0)? != 0),
        sensitivity: (input.number("Input", "LastKeyPrioritySensitivity", 120)? as f32 * 0.001)
            .clamp(0.02, 0.95),
    })
}

fn curve_definition(invert: u32, mode: u32, fields: [u32; 10]) -> Definition {
    let [
        low,
        high,
        anti,
        cap,
        first_x,
        first_y,
        second_x,
        second_y,
        first_weight,
        second_weight,
    ] = fields.map(|v| v as f32 * 0.001);
    Definition {
        points: [
            Point { x: low, y: anti },
            Point {
                x: first_x,
                y: first_y,
            },
            Point {
                x: second_x,
                y: second_y,
            },
            Point { x: high, y: cap },
        ],
        weights: [first_weight, second_weight],
        linear: u32::from(mode != 0),
        invert,
    }
}

const GLOBAL_KEYS: [&str; 10] = [
    "DeadzoneLow",
    "DeadzoneHigh",
    "AntiDeadzone",
    "OutputCap",
    "Cp1X",
    "Cp1Y",
    "Cp2X",
    "Cp2Y",
    "Cp1W",
    "Cp2W",
];
const KEY_FIELDS: [&str; 10] = [
    "L", "H", "ADZ", "Cap", "C1X", "C1Y", "C2X", "C2Y", "C1W", "C2W",
];
const DEFAULT_FIELDS: [u32; 10] = [80, 900, 0, 1000, 380, 330, 680, 660, 1000, 1000];

fn curve_fields(ini: &Ini<'_>, section: &str, prefix: &str, keys: [&str; 10]) -> Result<[u32; 10]> {
    let mut fields = DEFAULT_FIELDS;
    for (value, name) in fields.iter_mut().zip(keys) {
        *value = ini.number(section, &format!("{prefix}{name}"), *value)?;
    }
    Ok(fields)
}

#[path = "gamepad_k4.rs"]
mod k4;
use crate::keychron_depth::onboard::wire::Curve as SlotCurve;

#[cfg(feature = "portable-hid-catalog")]
#[path = "gamepad_evidence.rs"]
mod evidence;

struct KeyCurve {
    #[cfg(feature = "portable-hid-catalog")]
    custom: bool,
    wire: SlotCurve,
    curve: RuntimeCurve,
    last: Cell<Option<(f32, f32)>>,
}

fn slot_curve(definition: Definition) -> SlotCurve {
    let d = crate::curve_graph::keyboard_definition(definition);
    SlotCurve {
        x: d.points.map(|p| p.x),
        y: d.points.map(|p| p.y),
        weights: d.weights.map(crate::curve_graph::rational_weight),
        linear: d.linear as u8,
        invert: d.invert as u8,
    }
}

impl KeyCurve {
    fn new(definition: Definition, _custom: bool) -> Self {
        Self {
            #[cfg(feature = "portable-hid-catalog")]
            custom: _custom,
            wire: slot_curve(definition),
            curve: RuntimeCurve::new(definition),
            last: Cell::new(None),
        }
    }

    fn apply(&self, raw: f32) -> f32 {
        if let Some((previous, mapped)) = self.last.get()
            && previous == raw
        {
            return mapped;
        }
        let mapped = self.curve.apply(raw);
        self.last.set(Some((raw, mapped)));
        mapped
    }
}

fn binding_definition(name: &str, value: &str) -> Result<Definition> {
    let entries = value
        .split(',')
        .map(unsigned)
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| invalid("BindingCurves", name))?;
    let [invert, mode, fields @ ..] = entries.as_slice() else {
        return Err(invalid("BindingCurves", name));
    };
    let fields: [u32; 10] = fields
        .try_into()
        .map_err(|_| invalid("BindingCurves", name))?;
    if *invert > 1 || *mode > 1 || fields.iter().any(|&v| v > 1000) {
        return Err(invalid("BindingCurves", name));
    }
    Ok(curve_definition(*invert, *mode, fields))
}

fn read_overrides(
    ini: &Ini<'_>,
    keys: &[usize],
) -> Result<BTreeMap<(usize, usize, usize), KeyCurve>> {
    let mut overrides = BTreeMap::new();
    for (name, value) in ini.section("BindingCurves") {
        let indices: Vec<_> = name
            .split('_')
            .filter_map(|s| unsigned(s).map(|v|v as usize))
            .collect();
        let [key, pad, action] = indices.as_slice() else {
            return Err(invalid("BindingCurves", name));
        };
        let definition = binding_definition(name, value)?;
        if *key == 0
            || *key >= KEY_COUNT
            || *pad >= MAX_PADS
            || *action >= ACTION_COUNT
            || name.split('_').count() != 3
        {
            return Err(invalid("BindingCurves", name));
        }
        if keys.binary_search(key).is_ok() {
            let curve = KeyCurve::new(definition, true);
            if overrides.insert((*pad, *action, *key), curve).is_some() {
                return Err(invalid("BindingCurves", name));
            }
        }
    }
    Ok(overrides)
}

#[derive(Clone, Copy, PartialEq, Default)]
pub struct MouseValues {
    pub buttons: [bool; 5],
    pub wheel: WheelSample,
}

impl MouseValues {
    fn value(&self, key: usize, analog: bool, paired: bool) -> f32 {
        if key < usize::from(WHEEL_UP) {
            return self.buttons[key - usize::from(FIRST_HID)] as u8 as f32;
        }
        let wheel = if paired {
            self.wheel.paired_analog
        } else if analog {
            self.wheel.analog
        } else {
            self.wheel.digital
        };
        wheel[key - usize::from(WHEEL_UP)]
    }
}

fn mouse_value(paired_wheel: u8, key: usize, action: usize, mouse: Option<&MouseValues>) -> Option<f32> {
    if !(usize::from(FIRST_HID)..=usize::from(WHEEL_DOWN)).contains(&key) { return None; }
    let paired = action < 8 && paired_wheel & (1 << (action / 2)) != 0;
    Some(mouse.map_or(0.0, |m| m.value(key, action < SIDE_COUNT, paired)))
}

/// Only non-standard digital bindings need extra storage. Resolve all
/// inheritance before activation, without touching continuous controls.
type ButtonRanges = BTreeMap<(usize, usize, usize), (f32, f32)>;

/// One independent turning point for each physical key, pad and digital action.
/// The same state machine also drives the Configuration graph preview.
#[derive(Clone, Copy, Default, Debug)]
pub struct RapidTrigger {
    extreme: f32,
    down: bool,
}

impl RapidTrigger {
    pub fn sample(&mut self, value: f32, press: f32, lift: f32) -> bool {
        if !value.is_finite() || value <= 0. {
            *self = Self::default();
        } else if self.down {
            self.extreme = self.extreme.max(value);
            // Zero lift means the first actual decrease, never a repeated sample.
            if value < self.extreme && self.extreme - value + f32::EPSILON >= lift {
                self.down = false;
                self.extreme = value;
            }
        } else {
            self.extreme = self.extreme.min(value);
            if value - self.extreme + f32::EPSILON >= press {
                self.down = true;
                self.extreme = value;
            }
        }
        self.down
    }

    pub fn next_edge(self, press: f32, lift: f32) -> (bool, f32) {
        if self.down { (true, (self.extreme - lift).max(0.)) }
        else { (false, (self.extreme + press).min(1.)) }
    }
}

struct ButtonControl {
    low: f32,
    high: f32,
    rapid: Option<RapidTrigger>,
}

impl ButtonControl {
    fn pressed(&mut self, value: f32) -> bool {
        if let Some(state) = &mut self.rapid {
            return state.sample(value, self.low, 1. - self.high);
        }
        let at = value + f32::EPSILON;
        at >= self.low && (self.high == 1. || at < self.high)
    }
}

fn release_limit(press: u32, release: u32) -> Result<f32> {
    if release > 1000 || (release < 1000 && release <= press.clamp(1, 1000)) {
        return Err(ProfileError("Invalid gamepad button range".into()));
    }
    Ok(release as f32 / 1000.)
}

fn action_ranges(ini: &Ini<'_>, keys: &[usize], pads: &[Configuration]) -> Result<ButtonRanges> {
    let mut ranges = ButtonRanges::new();
    for (name, value) in ini.section("ButtonRanges") {
        let bad = || invalid("ButtonRanges", name);
        let mut parts = name.split('_');
        let mut index = || parts.next().and_then(|v| v.parse::<usize>().ok()).ok_or_else(bad);
        let (key, pad, action) = (index()?, index()?, index()?);
        if key == 0 || key >= KEY_COUNT || pad >= MAX_PADS || !(SIDE_COUNT..ACTION_COUNT).contains(&action)
            || name != format!("{key}_{pad}_{action}") {
            return Err(bad());
        }
        let (low, high) = value.split_once(',').ok_or_else(bad)?;
        let press = low.parse::<u32>().map_err(|_| bad())?;
        let release = release_limit(press, high.parse::<u32>().map_err(|_| bad())?)?;
        if !(1..=1000).contains(&press) { return Err(bad()); }
        if keys.binary_search(&key).is_ok()
            && pads.get(pad).is_some_and(|p| crate::remap_edit::contains(p, action, key as u16)) {
            ranges.insert((pad, action, key), (press as f32 / 1000., release));
        }
    }
    Ok(ranges)
}

pub struct GamepadProfile {
    pub spark_polling: crate::sparklink::Polling,
    global_curve: SlotCurve,
    block_keys: bool,
    mouse_stick: MouseStickSettings,
    mouse_bound: bool,
    // One bit per pad and output side. Compare two words on a live edit,
    // including moves between triggers that leave the analog preview enabled.
    wheel_routes: [u64; 2],
    paired_wheel: [u8; MAX_PADS],
    pads: Vec<Configuration>,
    // Compiled alongside the masks. An unassigned button has no threshold,
    // overrides or state to advance for any keyboard or mouse event.
    bound_buttons: [u16; MAX_PADS],
    keys: Vec<(usize, KeyCurve)>,
    thresholds: Depths,
    button_ranges: BTreeMap<(usize, usize, usize), ButtonControl>,
    overrides: BTreeMap<(usize, usize, usize), KeyCurve>,
    state: [State; MAX_PADS],
}

impl GamepadProfile {
    /// Validate a concrete file in one borrowed pass. Empty input remains
    /// valid for the separate factory-default construction path.
    pub fn settings_file(settings: &[u8]) -> Result<bool> {
        let text = decode(settings)?;
        let ini = Ini::parse(&text)?;
        if ini.0.is_empty() {return Err(ProfileError("Empty profile".into()));}
        validate_header(&ini, false)
    }

    pub fn embeds_bindings(settings: &[u8]) -> Result<bool> {
        let settings = decode(settings)?;
        validate_header(&Ini::parse(&settings)?, false)
    }

    pub fn from_ini(settings: &[u8], bindings: Option<&[u8]>) -> Result<Self> {
        let settings = decode(settings)?;
        let settings = Ini::parse(&settings)?;
        let bundled = validate_header(&settings, false)?;
        let bindings_text = bindings.filter(|_| !bundled).map(decode).transpose()?;
        let separate = bindings_text.as_deref().map(Ini::parse).transpose()?;
        if let Some(separate) = separate.as_ref() {
            validate_header(separate, true)?;
        }
        let bindings = separate.as_ref().unwrap_or(&settings);
        let count = settings
            .number("Main", "VirtualGamepads", 1)?
            .clamp(1, MAX_PADS as u32);
        let enabled = settings.number("Main", "VirtualGamepadsEnabled", 1)? != 0;
        // Validate the entire file even when only a subset of its pads is active.
        let mut pads = (0..MAX_PADS)
            .map(|p| read_pad(bindings, p, bundled, &settings))
            .collect::<Result<Vec<_>>>()?;
        pads.truncate(crate::output_plan::halljoy_output_count_v1(count, enabled.into()) as usize);

        let global = curve_definition(
            settings.number("Input", "Invert", 0)?,
            settings.number("Input", "CurveMode", 1)?,
            curve_fields(&settings, "Input", "", GLOBAL_KEYS)?,
        );
        let normalize = |value| normalize_button_threshold(value as f32 / 1000.);
        let press = settings.number("Input", "ButtonPressThreshold", 100)?;
        let release = release_limit(press, settings.number("Input", "ButtonReleaseThreshold", 1000)?)?;
        let mut thresholds = [normalize(press); KEY_COUNT];
        let mut button_ranges = BTreeMap::new();
        let rapid = |name: &str, fallback| match settings.get("RapidTrigger", name) {
            None => Ok(fallback),
            Some("0") => Ok(false),
            Some("1") => Ok(true),
            _ => Err(invalid("RapidTrigger", name)),
        };
        let global_rapid = rapid("Global", false)?;
        let mut bound = [false; KEY_COUNT];
        const { assert!(BUTTON_COUNT <= u16::BITS as usize); }
        let mut bound_buttons = [0u16; MAX_PADS];
        for (index, pad) in pads.iter().enumerate() {
            for &key in pad.sides.iter().flatten().filter(|&&key| key != 0) {
                bound[crate::side_hid(key) as usize] = true;
            }
            for (button, mask) in pad.button_masks.iter().enumerate() {
                for (offset, mut chunk) in mask.iter().copied().enumerate() {
                    if chunk != 0 { bound_buttons[index] |= 1 << button; }
                    while chunk != 0 {
                        let key = offset * 64 + chunk.trailing_zeros() as usize;
                        bound[key] = true;
                        chunk &= chunk - 1;
                    }
                }
            }
        }
        let mouse_bound = bound[usize::from(FIRST_HID)..=usize::from(WHEEL_DOWN)]
            .iter()
            .any(|&value| value);
        let mut paired_wheel = [0; MAX_PADS];
        const { assert!(SIDE_COUNT * MAX_PADS <= u64::BITS as usize); }
        let mut wheel_routes = [0u64; 2];
        for (index, pad) in pads.iter().enumerate() {
            for (wheel, key) in wheel_routes.iter_mut().zip([WHEEL_UP, WHEEL_DOWN]) {
                for (action, side) in pad.sides.iter().enumerate() {
                    if crate::side_contains(side, key) {
                        *wheel |= 1 << (index * SIDE_COUNT + action);
                    }
                }
            }
            for (axis, sides) in pad.sides[..8].chunks_exact(2).enumerate() {
                let [negative, positive] = [&sides[0], &sides[1]];
                let up_on_negative = crate::side_contains(negative, WHEEL_UP) && crate::side_contains(positive, WHEEL_DOWN);
                let up_on_positive = crate::side_contains(negative, WHEEL_DOWN) && crate::side_contains(positive, WHEEL_UP);
                if up_on_negative != up_on_positive {
                    paired_wheel[index] |= 1 << axis;
                }
            }
        }
        let mut keys = Vec::new();
        let mut separate_curves = Vec::new();
        for (key, used) in bound.into_iter().enumerate() {
            if !used || (usize::from(FIRST_HID)..=usize::from(WHEEL_DOWN)).contains(&key) {
                continue;
            }
            let prefix = format!("{key}_");
            let field = |key| format!("{prefix}{key}");
            let number = |name, default| settings.number("KeyDeadzone", &field(name), default);
            let custom = number("Use", 0)? != 0;
            let definition = if custom {
                curve_definition(
                    number("Inv", 0)?,
                    number("Mode", 0)?,
                    curve_fields(&settings, "KeyDeadzone", &prefix, KEY_FIELDS)?,
                )
            } else {
                global
            };
            let separate = custom && number("SeparateBindings", 0)? != 0;
            if separate { separate_curves.push(key); }
            let high = if number("ButtonUse", 0)? != 0 {
                let low = number("ButtonThreshold", 100)?;
                thresholds[key] = normalize(low);
                release_limit(low, number("ButtonRelease", 1000)?)?
            } else { release };
            let rt = if custom { rapid(&key.to_string(), global_rapid)? } else { global_rapid };
            if high < 1. || rt || separate {
                for (pad, config) in pads.iter().enumerate() {
                    for action in SIDE_COUNT..ACTION_COUNT {
                        if !crate::remap_edit::contains(config, action, key as u16) { continue; }
                        let enabled = if separate {
                            rapid(&format!("{key}_{pad}_{action}"), rt)?
                        } else { rt };
                        let id = (pad, action, key);
                        if high < 1. || enabled {
                            button_ranges.insert(id, ButtonControl {
                                low: thresholds[key], high, rapid: enabled.then(RapidTrigger::default),
                            });
                        }
                    }
                }
            }
            keys.push((key, KeyCurve::new(definition, custom)));
        }

        for (id, (low, high)) in action_ranges(&settings, &separate_curves, &pads)? {
            let control = button_ranges.entry(id).or_insert(ButtonControl { low, high, rapid: None });
            control.low = low;
            control.high = high;
            if control.rapid.is_none() && (low, high) == (thresholds[id.2], 1.) {
                button_ranges.remove(&id);
            }
        }
        let mouse_stick = MouseStickSettings::from_fields(|key| settings.get("Main", key));
        Ok(Self {
            global_curve: slot_curve(global),
            spark_polling: crate::sparklink::Polling::from_fields(|key| settings.get("Main", key)),
            block_keys: settings.get("Input", "BlockBoundKeys") == Some("1"),
            mouse_stick,
            mouse_bound,
            wheel_routes,
            paired_wheel,
            pads,
            bound_buttons,
            keys,
            thresholds,
            button_ranges,
            overrides: read_overrides(&settings, &separate_curves)?,
            state: std::array::from_fn(|_| State::default()),
        })
    }

    // Grouping by physical matrix slots is the protocol scheduler's job.
    // 2 = continuous axis or trigger, 1 = threshold button, 0 = background.
    pub fn polling_priorities(&self, hids: &[u16], output: &mut [u8]) {
        output.fill(0);
        for (&hid, class) in hids.iter().zip(output) {
            if hid == 0 { continue; }
            if self.pads.iter().any(|pad| pad.sides.iter().any(|side| crate::side_contains(side, hid))) {
                *class = 2;
            } else if self.keys.iter().any(|&(key, _)| key == usize::from(hid)) {
                *class = 1;
            }
        }
    }

    pub fn pad_count(&self) -> usize {
        self.pads.len()
    }

    pub fn frames(&mut self, depths: Option<&Depths>) -> [Frame; MAX_PADS] {
        self.frames_with_mouse(depths, None, [0.0; 2])
    }

    pub fn mouse_stick(&self) -> Option<MouseStickSettings> {
        (!self.pads.is_empty() && self.mouse_stick.enabled).then_some(self.mouse_stick)
    }

    pub fn has_mouse_bindings(&self) -> bool {
        self.mouse_bound
    }

    /// Match Windows StoreSide. Changing an unrelated analog key or a curve
    /// leaves accumulated scroll unchanged.
    pub fn same_wheel_routes(&self, other: &Self) -> bool {
        self.wheel_routes == other.wheel_routes
    }

    pub fn mouse_preview(&self, mouse: &MouseValues) -> [f32; 7] {
        let paired = self.paired_wheel.iter().any(|&mask| mask != 0);
        std::array::from_fn(|slot| {
            let analog = slot >= 5 && self.wheel_routes[slot - 5] != 0;
            mouse.value(usize::from(FIRST_HID) + slot, analog, paired)
        })
    }

    pub fn frames_with_mouse(
        &mut self,
        depths: Option<&Depths>,
        mouse: Option<&MouseValues>,
        motion: [f32; 2],
    ) -> [Frame; MAX_PADS] {
        let mut frames = std::array::from_fn(|_| Frame::default());
        if self.pads.is_empty() { return frames; }
        if depths.is_none() && mouse.is_none() && motion == [0.0; 2] {
            self.state = std::array::from_fn(|_| State::default());
            for control in self.button_ranges.values_mut() {
                if let Some(state) = &mut control.rapid { *state = RapidTrigger::default(); }
            }
            return frames;
        }
        let mut filtered = [0.0; KEY_COUNT];
        if let Some(depths) = depths {
            for (key, curve) in &self.keys {
                filtered[*key] = curve.apply(depths[*key]);
            }
        }
        let motion = self.mouse_stick().map(|settings| crate::Mouse {
            right_stick: settings.right_stick,
            axes: motion,
        });
        for (pad, (config, state)) in self.pads.iter().zip(&mut self.state).enumerate() {
            frames[pad] = build_frame_from(
                config,
                state,
                |key, action| {
                    if let Some(value) = mouse_value(self.paired_wheel[pad], key, action, mouse) {
                        return value;
                    }
                    depths
                        .and_then(|depths| {
                            self.overrides
                                .get(&(pad, action, key))
                                .map(|curve| curve.apply(depths[key]))
                        })
                        .unwrap_or(filtered[key])
                },
                |key, action, value| {
                    if !self.button_ranges.is_empty()
                        && let Some(control) = self.button_ranges.get_mut(&(pad, action, key))
                    {
                        control.pressed(value)
                    } else {
                        value >= self.thresholds[key]
                    }
                },
                motion.as_ref().filter(|_| pad == 0),
                self.bound_buttons[pad],
            );
        }
        frames
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_routes_track_pad_side_and_direction_but_ignore_unrelated_edits() {
        let compile = |text: String| {
            let config = format!("[Main]\nVirtualGamepads=4\n{text}");
            GamepadProfile::from_ini(config.as_bytes(), None).unwrap()
        };
        let trigger = compile(format!("[Pad4_Triggers]\nRT={WHEEL_DOWN}"));
        let other = compile(format!("[Pad4_Triggers]\nRT={WHEEL_DOWN}\nLT=4\n[Pad1_Axes]\nLX_Plus=8"));
        assert!(trigger.same_wheel_routes(&other));
        for text in [
            format!("[Pad4_Triggers]\nRT={WHEEL_UP}"),
            format!("[Pad4_Triggers]\nLT={WHEEL_DOWN}"),
            format!("[Pad1_Triggers]\nRT={WHEEL_DOWN}"),
            format!("[Pad4_Triggers]\nRT={WHEEL_DOWN}\n[Pad1_Axes]\nLX_Plus={WHEEL_DOWN}"),
            format!("[Pad4_Buttons]\nA={WHEEL_DOWN}"),
        ] {
            assert!(!trigger.same_wheel_routes(&compile(text)));
        }
        let movement = compile(format!("[Pad1_Axes]\nLX_Minus={WHEEL_UP}\nLX_Plus={WHEEL_DOWN}"));
        let reversed = compile(format!("[Pad1_Axes]\nLX_Minus={WHEEL_DOWN}\nLX_Plus={WHEEL_UP}"));
        assert!(!movement.same_wheel_routes(&reversed));
    }

    #[test]
    fn compiled_button_set_preserves_each_pad_and_nonzero_mask_words() {
        let mut ini = String::from("[Main]\nVirtualGamepads=4\n[Pad1_Buttons]\n");
        for (i, name) in BUTTONS.iter().enumerate() {
            ini.push_str(&format!("{name}={}\n", i + 4));
        }
        ini.push_str("[Pad2_Buttons]\nDpadRight=200\n[Pad4_Buttons]\nA=4,200\n");
        let mut profile = GamepadProfile::from_ini(ini.as_bytes(),None).unwrap();
        let mut levels = [0.; KEY_COUNT];
        for i in 0..BUTTON_COUNT {
            levels[i + 4] = 1.;
            let result = profile.frames(Some(&levels));
            assert_eq!(result.map(|f| f.buttons), [1 << i, 0, 0, u64::from(i == 0)]);
            levels[i + 4] = 0.;
        }
        levels[200] = 1.;
        assert_eq!(profile.frames(Some(&levels)).map(|f| f.buttons), [0, 1 << 14, 0, 1]);
        levels[200] = 0.;
        assert_eq!(profile.frames(Some(&levels)), std::array::from_fn(|_| Frame::default()));
    }

    #[test]
    fn four_controllers_match_the_windows_abi_through_release_and_resume() {
        let mut profile = GamepadProfile::from_ini(
            b"[Main]\nVirtualGamepads=4\n[Pad1_Axes]\nLX_Minus=4\nLX_Plus=5\n[Pad2_Triggers]\nLT=6\n[Pad3_Buttons]\nA=7\n[Pad4_Axes]\nRY_Plus=8",
            None,
        ).unwrap();
        assert_eq!(profile.pad_count(), 4);
        let mut states: [State; 4] = Default::default();
        for step in [0, 1, 25, 50, 100, -1, 100, 25, 0] {
            let mut input = [0.; KEY_COUNT];
            if step >= 0 {
                input[4..=8].fill(step as f32 / 100.);
                input[5] *= 0.3;
            } else {
                states = Default::default();
            }
            let mut filtered = [0.; KEY_COUNT];
            for (key, curve) in &profile.keys {
                filtered[*key] = curve.apply(input[*key]);
            }
            let actual = profile.frames((step >= 0).then_some(&input));
            for (pad, config) in profile.pads.iter().enumerate() {
                let windows = crate::ffi::desktop_frame(config, &filtered, &profile.thresholds, &mut states[pad]);
                assert_eq!(actual[pad], windows, "step {step}, pad {pad}");
                if step == 100 { assert_ne!(windows, Frame::default()); }
                if step <= 0 { assert_eq!(windows, Frame::default()); }
            }
        }
    }

    #[test]
    fn button_ranges_reenter_preserve_aliases_and_leave_analog_continuous() {
        let mut profile = GamepadProfile::from_ini(b"[Input]\nButtonPressThreshold=100\nButtonReleaseThreshold=700\nDeadzoneLow=0\nDeadzoneHigh=1000\nCp1X=0\nCp1Y=0\nCp2X=1000\nCp2Y=1000\n[Pad1_Buttons]\nA=4,5\n[Pad1_Triggers]\nRT=4", None).unwrap();
        let mut depth = [0.; KEY_COUNT];
        for (level, other, expected) in [(0.,0.,0), (0.1,0.,1), (0.699,0.,1), (0.7,0.,0),
            (0.9,0.,0), (0.9,0.3,1), (0.6,0.,1), (0.099,0.,0), (1.,0.,0)] {
            depth[4] = level;
            depth[5] = other;
            let frame = &profile.frames(Some(&depth))[0];
            assert_eq!(frame.buttons, expected, "depth {level}");
            assert_eq!(frame.triggers[1], (level * 255.).round() as u8);
        }
        assert_eq!(profile.frames(None)[0], Frame::default());
        let mut full = GamepadProfile::from_ini(b"[Input]\nButtonPressThreshold=1000\n[Pad1_Buttons]\nA=4", None).unwrap();
        assert_eq!(full.frames(Some(&depth))[0].buttons, 1);
    }

    #[test]
    fn rapid_trigger_tracks_reversals_aliases_and_disconnect_without_touching_axes() {
        let mut profile = GamepadProfile::from_ini(b"[RapidTrigger]
Global=1
[Input]
ButtonPressThreshold=100
ButtonReleaseThreshold=900
DeadzoneLow=0
DeadzoneHigh=1000
Cp1X=0
Cp1Y=0
Cp2X=1000
Cp2Y=1000
[Pad1_Buttons]
A=4,5
[Pad1_Triggers]
RT=4", None).unwrap();
        let mut d = [0.; KEY_COUNT];
        for (v, other, expected) in [
            (0.099,0.,0), (0.1,0.,1), (1.,0.,1), (0.901,0.,1), (0.9,0.,0),
            (0.6,0.,0), (0.699,0.,0), (0.7,0.,1), (0.7,0.8,1), (0.7,0.6,1),
            // The second alias already released while the first one was down.
            (0.6,0.6,0), (0.6,0.7,1), (0.,0.,0), (0.2,0.,1),
        ] {
            d[4] = v;
            d[5] = other;
            let frame = &profile.frames(Some(&d))[0];
            assert_eq!(frame.buttons, expected, "{v}, {other}");
            assert_eq!(frame.triggers[1], (v * 255.).round() as u8);
        }
        assert_eq!(profile.frames(None)[0], Frame::default());
        d[4] = 0.099;
        assert_eq!(profile.frames(Some(&d))[0].buttons, 0);
        let mut state = RapidTrigger::default();
        for (value, wanted) in [(0.1,true), (0.1,true), (1.,true), (1.,true),
            (0.999,false), (0.999,false), (0.3,false), (0.4,true), (0.,false)] {
            assert_eq!(state.sample(value, 0.1, 0.), wanted);
        }
        assert!(state.sample(0.1, 0.1, 0.6));
        assert!(!state.sample(0., 0.1, 0.6));
    }

    #[test]
    fn rapid_trigger_follows_overrides_pad_moves_and_dks_on_the_same_key() {
        use crate::configuration_bindings::Action;
        let mut doc = ProfileDocument::profile(b"[Main]
VirtualGamepads=2
[Pad2_Buttons]
A=4
B=4
[KeyDeadzone]
4_Use=1
4_Mode=1
4_H=1000
4_SeparateBindings=1
[ButtonRanges]
4_1_10=100,900
4_1_11=600,1000", None).unwrap();
        let binding = |pad| CurveTarget::Binding(4, Action { pad, action: 10 });
        doc.set_rapid_trigger(binding(1), true);
        doc.remove_gamepad(0, 2).unwrap();
        let bytes = doc.bundle().unwrap();
        let mut doc = ProfileDocument::profile(&bytes, None).unwrap();
        assert!(doc.rapid_trigger(binding(0)) && !doc.rapid_trigger(binding(1)));
        let mut profile = GamepadProfile::from_ini(&bytes, None).unwrap();
        let mut d = [0.; KEY_COUNT];
        for (v, expected) in [(1.,3), (0.8,2), (0.4,0), (0.55,1), (1.,3)] {
            d[4] = v;
            assert_eq!(profile.frames(Some(&d))[0].buttons, expected, "{v}");
        }
        doc.set_keyboard_override(4, false).unwrap();
        let mut inherited = doc.prepare_bundle().unwrap().1;
        d[4] = 0.4;
        assert_eq!(inherited.frames(Some(&d))[0].buttons, 3);
        doc.set_rapid_trigger(CurveTarget::Global, true);
        doc.set_keyboard_override(5, true).unwrap();
        doc.set_rapid_trigger(CurveTarget::Global, false);
        assert!(doc.rapid_trigger(CurveTarget::Key(5)));
        doc.set_keyboard_override(5, false).unwrap();
        doc.set_keyboard_override(5, true).unwrap();
        assert!(doc.rapid_trigger(CurveTarget::Key(5)));
    }

    #[test]
    fn separate_button_ranges_follow_actions_and_pad_compaction() {
        let mut doc = ProfileDocument::profile(b"[Main]\nVirtualGamepads=2\n[Pad2_Buttons]\nA=4\nB=4\n[KeyDeadzone]\n4_Use=1\n4_Mode=1\n4_H=1000\n4_SeparateBindings=1\n[ButtonRanges]\n4_1_10=100,600\n4_1_11=600,1000", None).unwrap();
        doc.remove_gamepad(0, 2).unwrap();
        let mut profile = GamepadProfile::from_ini(&doc.bundle().unwrap(), None).unwrap();
        let mut d = [0.; KEY_COUNT];
        for (value, wanted) in [(0.,0), (0.4,1), (1.,2), (0.4,1)] {
            d[4] = value;
            assert_eq!(profile.frames(Some(&d))[0].buttons, wanted);
        }
        doc.set_keyboard_override(4, false).unwrap();
        d[4] = 1.;
        assert_eq!(doc.prepare_bundle().unwrap().1.frames(Some(&d))[0].buttons, 3);
        for bad in ["4_0_10=600,600", "4_0_9=100,200", "4_0_11=1,1001", "5_0_12=x,200"] {
            assert!(GamepadProfile::from_ini(format!("[ButtonRanges]\n{bad}").as_bytes(), None).is_err());
        }
        assert!(GamepadProfile::from_ini(b"[Input]\nButtonReleaseThreshold=50",None).is_err());
    }

    #[test]
    fn imports_win32_pairs_with_multiple_pads_and_numbered_keys() {
        let settings = "[main]\nvirtualgamepads=2\n[Input]\nDeadzoneLow=0\nDeadzoneHigh=1000\nCp1X=0\nCp1Y=0\nCp2X=1000\nCp2Y=1000\nButtonPressThreshold=500";
        let bindings = b"[HallJoyPersistence]\nSchemaVersion=1\nKind=Bindings\n[Pad1_Axes]\nLX_Minus=4\nLX_Minus2=5\nLX_Minus3=4\n[Pad2_Triggers]\nRT=6\n[Pad2_Buttons]\nA=7, 8;9";
        let utf16: Vec<_> = [0xff, 0xfe]
            .into_iter()
            .chain(settings.encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        let mut profile = GamepadProfile::from_ini(&utf16, Some(bindings)).unwrap();
        assert_eq!(profile.pad_count(), 2);
        let mut priority = [9; 8];
        profile.polling_priorities(&[4, 5, 6, 7, 8, 9, 0, 10], &mut priority);
        assert_eq!(priority, [2, 2, 2, 1, 1, 1, 0, 0]);
        let mut depth = [0.0; KEY_COUNT];
        depth[4] = 0.25;
        depth[5] = 0.5;
        depth[6] = 0.5;
        depth[7] = 0.3;
        depth[8] = 0.7;
        let frames = profile.frames(Some(&depth));
        assert_eq!(frames[0].axes[0], -16384);
        assert_eq!(frames[1].triggers[1], 128);
        assert_eq!(frames[1].buttons, 1);
        assert!(
            profile
                .frames(None)
                .iter()
                .all(|frame| *frame == Frame::default())
        );
    }

    #[test]
    fn per_key_and_per_action_curves_preserve_neutral_when_disconnected() {
        let mut profile = GamepadProfile::from_ini(b"[Pad1_Axes]\nLX_Minus=4\nLY_Plus=4\n[Pad1_Buttons]\nA=4\n[KeyDeadzone]\n4_Use=1\n4_Inv=1\n4_Mode=1\n4_H=1000\n4_ButtonUse=1\n4_ButtonThreshold=750\n4_SeparateBindings=1\n[BindingCurves]\n4_0_3=0,1,0,1000,0,1000,0,0,1000,1000,1000,1000", None).unwrap();
        let mut depth = [0.0; KEY_COUNT];
        depth[4] = 0.5;
        let frames = profile.frames(Some(&depth));
        assert!((i32::from(frames[0].axes[0]) + 15139).abs() <= 1);
        assert_eq!(frames[0].axes[1], 16384);
        assert_eq!(frames[0].buttons, 0);
        assert_eq!(profile.frames(None)[0], Frame::default());
    }

    #[test]
    fn bundled_profile_owns_its_bindings() {
        let mut bundle = String::from(
            "[HallJoyPersistence]\nSchemaVersion=1\nKind=ProfileSettings\n[HallJoyProfile]\nBundleVersion=1\n",
        );
        for pad in 1..=MAX_PADS {
            bundle.push_str(&format!("[Pad{pad}_Axes]\n"));
            for &side in &SIDES[..8] {
                bundle.push_str(&format!("{side}=0\n"));
            }
            bundle.push_str(&format!(
                "[Pad{pad}_Triggers]\nLT=0\nRT=0\n[Pad{pad}_Buttons]\n"
            ));
            for button in BUTTONS {
                let key = if pad == 1 && button == "A" { "4" } else { "" };
                bundle.push_str(&format!("{button}={key}\n"));
            }
        }
        let bytes = bundle.as_bytes();
        assert!(GamepadProfile::embeds_bindings(bytes).unwrap());
        let mut config = GamepadProfile::from_ini(bytes, Some(b"[broken")).unwrap();
        let mut depths = [0.0; KEY_COUNT];
        depths[4] = 1.0;
        assert_eq!(config.frames(Some(&depths))[0].buttons, 1);
    }

    #[test]
    fn validates_bundles_and_honors_disabled_gamepads() {
        assert!(GamepadProfile::from_ini(b"[HallJoyProfile]\nBundleVersion=42", None).is_err());
        assert!(GamepadProfile::from_ini(b"[HallJoyPersistence]\nSchemaVersion=1\nKind=ProfileSettings\n[HallJoyProfile]\nBundleVersion=1", None).is_err());
        assert!(GamepadProfile::from_ini(b"[Pad1_Buttons]\nA=8000", None).is_err());
        let neutral = GamepadProfile::from_ini(&[], None).unwrap();
        assert_eq!(neutral.pad_count(), 1);
        let disabled = GamepadProfile::from_ini(b"[Main]\nVirtualGamepadsEnabled=0", None).unwrap();
        assert_eq!(disabled.pad_count(), 0);
    }
}
// Bridge the pinned Windows snapshot in a single pass. Emit ordinary fields
// for host-specific settings, and decode every axis/button with read_pad.
#[cfg(windows)]
mod snapshot {
    use super::*;
    use std::ffi::c_void;
    type Entry = extern "C" fn(*mut c_void, *const u16, *const u16, *const u16) -> bool;
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn halljoy_profile_snapshot_v1(
        text: *const u16,
        len: usize,
        ctx: *mut c_void,
        entry: Entry,
        pads: *mut Configuration,
    ) -> bool {
        if text.is_null() || len == 0 || len > 16 * 1024 * 1024 {
            return false;
        }
        let Ok(s) = String::from_utf16(unsafe { std::slice::from_raw_parts(text, len) }) else {
            return false;
        };
        let Ok(ini) = Ini::parse(&s) else {
            return false;
        };
        if !pads.is_null() {
            let Ok(bundle) = validate_header(&ini, false) else {
                return false;
            };
            let mut recognized = false;
            for pad in 0..MAX_PADS {
                let Ok(config) = read_pad(&ini, pad, bundle, &Ini::default()) else {
                    return false;
                };
                recognized |= config.sides.iter().flatten().any(|k| *k != 0);
                if !recognized {
                    let prefix = format!("pad{}", pad + 1);
                    recognized = BUTTONS
                        .iter()
                        .any(|k| ini.get(&format!("{prefix}_buttons"), k).is_some())
                        || SIDES.iter().enumerate().any(|(i, k)| {
                            ini.get(
                                &format!("{prefix}_{}", if i < 8 { "axes" } else { "triggers" }),
                                k,
                            )
                            .is_some_and(|s| !s.is_empty())
                        });
                }
                unsafe { pads.add(pad).write(config) }
            }
            if !recognized {
                return false;
            }
        }
        for (section, keys) in &ini.0 {
            if section.starts_with("pad") {
                continue;
            }
            let section = wide(section);
            for (key, value) in keys {
                if !entry(
                    ctx,
                    section.as_ptr(),
                    wide(key).as_ptr(),
                    wide(value).as_ptr(),
                ) {
                    return false;
                }
            }
        }
        true
    }
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn halljoy_profile_fixture_v1(path: *const u16, n: usize) -> bool {
        use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
        if path.is_null() || n == 0 || n > 32767 {
            return false;
        }
        let path = PathBuf::from(OsString::from_wide(unsafe {
            std::slice::from_raw_parts(path, n)
        }));
        let Ok(mut doc)=ProfileDocument::parse(b"[Pad1_Axes]\nLX_Plus=0x1a\nLX_Plus2=7\n[Pad1_Buttons]\nA=4,5\n[Window]\nPrivate=1\n[BindingCurves]\n26_0_1=0,1,80,900,0,1000,380,330,680,660,1000,1000\n")else{return false};
        doc.set("Main", "ActiveGlobalProfile", "Default");
        let Ok(bytes) = crate::profile_catalog::export(doc, "Профиль A", &[]) else {
            return false;
        };
        crate::profile_files::publish(&path, &bytes, false).is_ok()
    }
}

#[test]
fn legacy_hex_and_sparse_profile_export_are_portable() {
    let doc = ProfileDocument::parse(
        b"[Pad1_Axes]\nLX_Plus=0x1A\nlx_plus=4\nLX_Plus2=26\nLX_Plus3=7\n[Pad1_Buttons]\nA=0X4,5\n",
    )
    .unwrap();
    let bytes = doc.bundle().unwrap();
    let text = decode(&bytes).unwrap();
    let ini = Ini::parse(&text).unwrap();
    assert!(validate_header(&ini, false).unwrap());
    assert!(validate_header(&ini, true).is_err());
    let doc = ProfileDocument::profile(&bytes, None).unwrap();
    assert_eq!(doc.get("Main", "MouseToStickSensitivity"), Some("1000"));
    assert_eq!(doc.get("Input", "DeadzoneLow"), Some("80"));
    assert_eq!(&doc.configurations().unwrap()[0].sides[1][..3], &[26 | crate::COMPOUND_KEY, 7, 0]);
    assert_eq!(doc.configurations().unwrap()[0].button_masks[0][0], 48);
    assert!(ProfileDocument::parse(b"[Main]\nA=1\0B=2").is_err());
}
