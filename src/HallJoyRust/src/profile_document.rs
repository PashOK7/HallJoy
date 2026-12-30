use super::*;
#[path = "profile_midi.rs"]
mod midi;
pub use midi::valid_winmm_id;
use crate::configuration_bindings::Action;
use crate::remap_edit::{self, Edit};

pub const GAMEPAD_ACTIONS: [&str; ACTION_COUNT] = [
    "Left stick left",
    "Left stick right",
    "Left stick down",
    "Left stick up",
    "Right stick left",
    "Right stick right",
    "Right stick down",
    "Right stick up",
    "Left trigger",
    "Right trigger",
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
    "D-pad up",
    "D-pad down",
    "D-pad left",
    "D-pad right",
];

/// Owned form of the same INI grammar used by the gamepad mapper.
#[derive(Clone, Default)]
pub struct ProfileDocument(BTreeMap<String, BTreeMap<String, String>>);

fn curve_keys(
    key: Option<u16>,
) -> (
    &'static str,
    String,
    &'static str,
    &'static str,
    u32,
    [&'static str; 10],
) {
    match key {
        Some(key) => (
            "KeyDeadzone",
            format!("{key}_"),
            "Inv",
            "Mode",
            0,
            KEY_FIELDS,
        ),
        None => (
            "Input",
            String::new(),
            "Invert",
            "CurveMode",
            1,
            GLOBAL_KEYS,
        ),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CurveTarget {
    Global,
    Key(u16),
    Binding(u16, Action),
}

impl CurveTarget {
    pub fn history_id(self) -> u32 {
        match self {
            Self::Global => 0,
            Self::Key(hid) => u32::from(hid),
            Self::Binding(hid, action) => {
                (1 << 31) | (u32::from(hid) << 8) | (action.pad << 5) | action.action
            }
        }
    }
}

fn curve_values(definition: Definition) -> [u32; 10] {
    let [start, first, second, end] = definition.points;
    let [first_weight, second_weight] = definition.weights;
    [
        start.x,
        end.x,
        start.y,
        end.y,
        first.x,
        first.y,
        second.x,
        second.y,
        first_weight,
        second_weight,
    ]
    .map(|value| (value.clamp(0.0, 1.0) * 1000.0).round() as u32)
}

fn binding_field(key: u16, action: Action) -> String {
    format!("{key}_{}_{}", action.pad, action.action)
}

const PRESET_FIELDS: [&str; 10] = [
    "Low",
    "High",
    "AntiDeadzone",
    "OutputCap",
    "Cp1X",
    "Cp1Y",
    "Cp2X",
    "Cp2Y",
    "Cp1W",
    "Cp2W",
];

fn preset_shape(definition: Definition) -> Definition {
    let mut definition = crate::curve_graph::keyboard_definition(definition);
    let [start, first, second, end] = &mut definition.points;
    start.y = start.y.min(0.99);
    end.y = end.y.max(start.y + 0.01).min(1.0);
    let gap = 0.01_f32.min((end.x - start.x) / 3.0);
    let first_min = start.x + gap;
    let second_max = end.x - gap;
    first.x = first.x.clamp(first_min, (second_max - gap).max(first_min));
    second.x = second.x.clamp((first.x + gap).min(second_max), second_max);
    definition
}

fn disk_section(name: &str) -> &str {
    const SECTIONS: &[&str] = &[
        "HallJoyPersistence", "HallJoyProfile", "Main", "Window", "Input",
        "KeyboardLayout", "InputOverlay", "General", "MIDI", "LinuxShortcuts",
        "Pad1_Axes", "Pad1_Triggers", "Pad1_Buttons",
        "Pad2_Axes", "Pad2_Triggers", "Pad2_Buttons",
        "Pad3_Axes", "Pad3_Triggers", "Pad3_Buttons",
        "Pad4_Axes", "Pad4_Triggers", "Pad4_Buttons",
    ];
    SECTIONS.iter().copied().find(|s| name.eq_ignore_ascii_case(s)).unwrap_or(name)
}

impl ProfileDocument {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let text = decode(data)?;
        Ok(Self(
            Ini::parse(&text)?
                .0
                .into_iter()
                .map(|(section, keys)| {
                    (
                        section,
                        keys.into_iter()
                            .map(|(key, value)| (key, value.to_owned()))
                            .collect(),
                    )
                })
                .collect(),
        ))
    }

    pub fn profile(settings: &[u8], bindings: Option<&[u8]>) -> Result<Self> {
        GamepadProfile::from_ini(settings, bindings)?;
        let mut settings_doc = Self::parse(settings)?;
        if !GamepadProfile::embeds_bindings(settings)?
            && let Some(data) = bindings
        {
            settings_doc
                .0
                .retain(|section, _| !binding_section(section));
            for (section, keys) in Self::parse(data)?.0 {
                if binding_section(&section) || section == "general" || section == "midi" {
                    settings_doc.0.insert(section, keys);
                }
            }
        }
        settings_doc.check_midi()?;
        settings_doc.upgrade_piano_controls();
        // Old profiles could override only a threshold. Start the unified
        // editor with the curve the player was actually using, even when
        // there is a dormant key curve or a previously disabled action set.
        let legacy: Vec<u16> = settings_doc.0.get("keydeadzone").into_iter()
            .flat_map(|fields| fields.iter())
            .filter(|(_, v)| v.parse::<u32>().is_ok_and(|v| v != 0))
            .filter_map(|(name, _)| name.strip_suffix("_buttonuse")?.parse().ok())
            .filter(|&key| key != 0 && usize::from(key) < KEY_COUNT && !settings_doc.keyboard_override(key))
            .collect();
        for key in legacy {
            settings_doc.set_keyboard_curve(Some(key), settings_doc.keyboard_curve(None)?);
            settings_doc.set("KeyDeadzone", &format!("{key}_Use"), 1);
            settings_doc.set("KeyDeadzone", &format!("{key}_SeparateBindings"), 0);
        }
        // Old curve-only overrides initially used the global threshold.
        // Snapshot that effective value so future global edits stay global.
        let curves: Vec<u16> = settings_doc.0.get("keydeadzone").into_iter()
            .flat_map(|fields| fields.iter())
            .filter(|(_, v)| v.parse::<u32>().is_ok_and(|v| v != 0))
            .filter_map(|(name, _)| name.strip_suffix("_use")?.parse().ok())
            .filter(|&key| key != 0 && usize::from(key) < KEY_COUNT
                && settings_doc.get("KeyDeadzone", &format!("{key}_ButtonRelease")).is_none())
            .collect();
        for key in curves {
            let target = CurveTarget::Key(key);
            crate::button_threshold_ui::Setting::read(&settings_doc, target)
                .assign(&mut settings_doc, target);
        }
        Ok(settings_doc)
    }

    /// Early Virtual Piano exports stored the note layers but no explicit
    /// control bindings. Resolve the legacy defaults in memory after merging
    /// the two files. An explicit control table, even an empty one, wins.
    fn upgrade_piano_controls(&mut self) {
        use crate::midi_performance::{ADDRESSES, NOTES};
        let Some(midi) = self.0.get_mut("midi") else { return };
        let number = |name: &str| midi.get(name).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
        if number("controlbindings") != 0 || number("qwertylayers") != 1 {
            return;
        }
        let has_layers = (4..=39).any(|hid| {
            number(&format!("shiftk{hid}")) != 0 || number(&format!("ctrlk{hid}")) != 0
        });
        if !has_layers { return; }
        // The channel in the palette may have changed since the notes were
        // assigned. Use the first bound note by numeric HID, not INI order.
        let first = (1..crate::KEY_COUNT)
            .map(|hid| number(&format!("k{hid}")))
            .find(|n| (1..=ADDRESSES).contains(n));
        let Some(note) = first else { return };
        for (hid, code) in crate::remap_scene::piano_controls(((note - 1) / NOTES) as u16) {
            let empty = midi.get(&format!("k{hid}")).is_none_or(|value| value.is_empty() || value == "0");
            if empty { midi.insert(format!("controlk{hid}"), code.to_string()); }
        }
        midi.insert("controlbindings".into(), "1".into());
    }

    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.0
            .get(&section.to_ascii_lowercase())?
            .get(&key.to_ascii_lowercase())
            .map(String::as_str)
    }

    pub fn set(&mut self, section: &str, key: &str, value: impl ToString) {
        self.0
            .entry(section.to_ascii_lowercase())
            .or_default()
            .insert(key.to_ascii_lowercase(), value.to_string());
    }

    /// Keep a disabled pad bank available for re-enabling, while all
    /// interactive surfaces use the engine's active count.
    pub fn active_gamepads(&self) -> usize {
        let main = self.0.get("main");
        let value = |key| main.and_then(|m| m.get(key)).and_then(|s|unsigned(s)).unwrap_or(1);
        crate::output_plan::halljoy_output_count_v1(
            value("virtualgamepads"), value("virtualgamepadsenabled")
        ) as usize
    }

    pub fn use_layout_from(&mut self,global:&Self){
        self.remove_section("KeyboardLayout");
        if let Some(keys)=global.0.get("keyboardlayout"){
            self.0.insert("keyboardlayout".into(),keys.clone());
        }
    }

    /// Undo gameplay edits without reverting host preferences changed since activation.
    pub fn restore_gameplay(&self, checkpoint:&Self)->Self {
        let mut result=checkpoint.clone();
        for section in ["window","inputoverlay","keyboardlayout","linuxshortcuts"] {
            result.remove_section(section);
            if let Some(keys)=self.0.get(section) {result.0.insert(section.into(),keys.clone());}
        }
        for key in ["ActiveGlobalProfile","BlockKeysAllowAltTab","BlockKeysShortcut","BlockKeysHotkey","DiagnosticLogging"] {
            result.remove("Main",key);
            if let Some(v)=self.get("Main",key){result.set("Main",key,v);}
        }
        result
    }

    pub fn remove_section(&mut self, section: &str) {
        self.0.remove(&section.to_ascii_lowercase());
    }

    pub fn remove(&mut self, section: &str, key: &str) {
        if let Some(keys) = self.0.get_mut(&section.to_ascii_lowercase()) {
            keys.remove(&key.to_ascii_lowercase());
        }
    }

    fn view(&self) -> Ini<'_> {
        Ini(self
            .0
            .iter()
            .map(|(section, keys)| {
                (
                    section.clone(),
                    keys.iter().map(|(k, v)| (k.clone(), v.as_str())).collect(),
                )
            })
            .collect())
    }

    pub fn serialize(&self) -> Vec<u8> {
        let mut text = String::new();
        use std::fmt::Write;
        for (section, keys) in &self.0 {
            // Windows ignores case. Keep the public section spellings stable
            // for profile tools that treat section names as case-sensitive.
            let section = disk_section(section);
            writeln!(text, "[{section}]").unwrap();
            for (key, value) in keys {
                writeln!(text, "{key}=\"{value}\"").unwrap();
            }
            text.push('\n');
        }
        let mut bytes = vec![0xff, 0xfe];
        bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        bytes
    }

    /// The same single-file profile shape that Windows writes.
    pub fn bundle(&self) -> Result<Vec<u8>> {
        self.prepare_bundle().map(|(bytes,_,_)|bytes)
    }

    /// The persisted bytes, mapping and editor indexes must describe one revision.
    pub fn prepare_bundle(&self) -> Result<(Vec<u8>,GamepadProfile,Vec<Configuration>)> {
        self.prepare_for_save(false)
    }

    /// The root INI also holds machine preferences. Distinguish it from a
    /// named or exported profile without processing the binding table twice.
    pub fn prepare_for_save(&self, root: bool) -> Result<(Vec<u8>,GamepadProfile,Vec<Configuration>)> {
        let mut copy = self.clone();
        copy.check_midi()?;
        copy.remove("Main", "PollingMs");
        // Win32 rejects sparse bundles. Complete only absent fields with the
        // defaults used when loading a legacy named profile on either host.
        for (section,fields) in [
            ("Main",&[("VirtualGamepads",1),("VirtualGamepadsEnabled",1),
                ("SparkPollMode",if root {2} else {0}),("SparkRowLimit",0),("MouseToStickEnabled",0),
                ("MouseToStickTarget",1),("MouseToStickSensitivity",1000)][..]),
            ("Input",&[("CurveMode",1),("Invert",0),("SnappyJoystick",0),
                ("LastKeyPriority",0),("LastKeyPrioritySensitivity",120),
                ("BlockBoundKeys",0),("BlockMouseInput",0)][..]),
        ] {
            for &(key,value) in fields {
                if copy.get(section,key).is_none_or(str::is_empty) {copy.set(section,key,value);}
            }
        }
        for (key,value) in GLOBAL_KEYS.into_iter().zip(DEFAULT_FIELDS) {
            if copy.get("Input",key).is_none_or(str::is_empty) {copy.set("Input",key,value);}
        }
        let configs = copy.configurations()?;
        for (pad, config) in configs.iter().enumerate() {
            copy.write_pad(pad, config);
        }
        copy.set("HallJoyPersistence", "SchemaVersion", 1);
        copy.set("HallJoyPersistence", "Kind", if root { "Settings" } else { "ProfileSettings" });
        copy.set("HallJoyProfile", "BundleVersion", 1);
        copy.set("General", "Pads", MAX_PADS);
        let bytes = copy.serialize();
        let profile=GamepadProfile::from_ini(&bytes,None)?;
        Ok((bytes,profile,configs))
    }

    pub fn configurations(&self) -> Result<Vec<Configuration>> {
        let ini = self.view();
        (0..MAX_PADS)
            .map(|p| read_pad(&ini, p, false, &ini))
            .collect()
    }

    pub fn keyboard_curve(&self, key: Option<u16>) -> Result<Definition> {
        let (section, prefix, invert, mode, default_mode, names) = curve_keys(key);
        let number = |name, default| {
            let field = format!("{prefix}{name}");
            self.get(section, &field).map_or(Ok(default), |value| {
                value.parse().map_err(|_| invalid(section, &field))
            })
        };
        let mut fields = DEFAULT_FIELDS;
        for (value, name) in fields.iter_mut().zip(names) {
            *value = number(name, *value)?;
        }
        let curve = curve_definition(number(invert, 0)?, number(mode, default_mode)?, fields);
        Ok(crate::curve_graph::keyboard_definition(curve))
    }

    pub fn set_keyboard_curve(&mut self, key: Option<u16>, definition: Definition) {
        let (section, prefix, invert, mode, _, names) = curve_keys(key);
        self.set(
            section,
            &format!("{prefix}{invert}"),
            u32::from(definition.invert != 0),
        );
        self.set(
            section,
            &format!("{prefix}{mode}"),
            u32::from(definition.linear != 0),
        );
        for (name, value) in names.into_iter().zip(curve_values(definition)) {
            self.set(section, &format!("{prefix}{name}"), value);
        }
    }

    pub fn curve_for(&self, target: CurveTarget) -> Result<Definition> {
        match target {
            CurveTarget::Global => self.keyboard_curve(None),
            CurveTarget::Key(key) => self.keyboard_curve(Some(key)),
            CurveTarget::Binding(key, action) => {
                let name = binding_field(key, action);
                match self.get("BindingCurves", &name) {
                    Some(value) => binding_definition(&name, value)
                        .map(crate::curve_graph::keyboard_definition),
                    None => self.keyboard_curve(Some(key)),
                }
            }
        }
    }

    pub fn set_curve_for(&mut self, target: CurveTarget, curve: Definition) {
        match target {
            CurveTarget::Global => self.set_keyboard_curve(None, curve),
            CurveTarget::Key(key) => self.set_keyboard_curve(Some(key), curve),
            CurveTarget::Binding(key, action) => {
                let value = [u32::from(curve.invert != 0), u32::from(curve.linear != 0)]
                    .into_iter()
                    .chain(curve_values(curve))
                    .map(|value| value.to_string())
                    .collect::<Vec<_>>()
                    .join(",");
                self.set("BindingCurves", &binding_field(key, action), value);
            }
        }
    }

    pub fn separate_binding_curves(&self, key: u16) -> bool {
        self.get("KeyDeadzone", &format!("{key}_SeparateBindings"))
            .and_then(|value| value.parse::<u32>().ok())
            .is_some_and(|value| value != 0)
    }

    pub fn set_separate_binding_curves(
        &mut self,
        key: u16,
        enabled: bool,
        actions: &[Action],
    ) -> Result<()> {
        if enabled {
            let shared = self.keyboard_curve(Some(key))?;
            for &action in actions {
                if self
                    .get("BindingCurves", &binding_field(key, action))
                    .is_none()
                {
                    self.set_curve_for(CurveTarget::Binding(key, action), shared);
                }
            }
        }
        self.set(
            "KeyDeadzone",
            &format!("{key}_SeparateBindings"),
            u32::from(enabled),
        );
        Ok(())
    }

    pub fn read_curve_preset(bytes: &[u8]) -> Result<Definition> {
        let doc = Self::parse(bytes)?;
        let number = |name, default| {
            doc.get("Curve", name)
                .and_then(|value| value.parse::<i32>().ok())
                .unwrap_or(default)
        };
        let mut fields = DEFAULT_FIELDS;
        for (field, name) in fields.iter_mut().zip(PRESET_FIELDS) {
            let fallback = *field as i32;
            let value = number(name, fallback);
            *field = if (0..=1000).contains(&value) {
                value as u32
            } else {
                fallback as u32
            };
        }
        Ok(preset_shape(curve_definition(
            u32::from(number("Invert", 0) != 0),
            u32::from(number("Mode", 1) != 0),
            fields,
        )))
    }

    pub fn encode_curve_preset(definition: Definition) -> Vec<u8> {
        let definition = preset_shape(definition);
        let mut doc = Self::default();
        doc.set("HallJoyPersistence", "SchemaVersion", 1);
        doc.set("HallJoyPersistence", "Kind", "CurvePreset");
        doc.set("Curve", "Mode", u32::from(definition.linear != 0));
        doc.set("Curve", "Invert", u32::from(definition.invert != 0));
        for (name, value) in PRESET_FIELDS.into_iter().zip(curve_values(definition)) {
            doc.set("Curve", name, value);
        }
        doc.serialize()
    }

    pub fn keyboard_override(&self, key: u16) -> bool {
        self.get("KeyDeadzone", &format!("{key}_Use"))
            .and_then(|value| value.parse::<u32>().ok())
            .is_some_and(|value| value != 0)
    }

    pub fn rapid_trigger(&self, target: CurveTarget) -> bool {
        let read = |field: &str| self.get("RapidTrigger", field).map(|s| s == "1");
        match target {
            CurveTarget::Global => read("Global").unwrap_or(false),
            CurveTarget::Key(key) => read(&key.to_string())
                .unwrap_or_else(|| self.rapid_trigger(CurveTarget::Global)),
            CurveTarget::Binding(key, action) => read(&format!("{key}_{}_{}", action.pad, action.action))
                .unwrap_or_else(|| self.rapid_trigger(CurveTarget::Key(key))),
        }
    }

    pub fn set_rapid_trigger(&mut self, target: CurveTarget, enabled: bool) {
        let name = match target {
            CurveTarget::Global => "Global".to_owned(),
            CurveTarget::Key(key) => key.to_string(),
            CurveTarget::Binding(key, action) => format!("{key}_{}_{}", action.pad, action.action),
        };
        self.set("RapidTrigger", &name, u32::from(enabled));
    }

    pub fn set_keyboard_override(&mut self, key: u16, enabled: bool) -> Result<()> {
        let field = format!("{key}_Use");
        if enabled
            && !KEY_FIELDS
                .into_iter()
                .chain(["Inv", "Mode"])
                .any(|name| self.get("KeyDeadzone", &format!("{key}_{name}")).is_some())
        {
            self.set_keyboard_curve(Some(key), self.keyboard_curve(None)?);
        }
        use crate::button_threshold_ui::Setting;
        if enabled && self.get("RapidTrigger", &key.to_string()).is_none() {
            self.set_rapid_trigger(CurveTarget::Key(key), self.rapid_trigger(CurveTarget::Global));
        }
        if enabled && self.get("KeyDeadzone", &format!("{key}_ButtonRelease")).is_none() {
            let initial = Setting::read(self, CurveTarget::Key(key));
            initial.assign(self, CurveTarget::Key(key));
        }
        self.set("KeyDeadzone", &format!("{key}_ButtonUse"), u32::from(enabled));
        self.set("KeyDeadzone", &field, u32::from(enabled));
        Ok(())
    }

    pub fn remove_gamepad(&mut self, pad: usize, count: usize) -> Result<()> {
        if count == 0 || count > MAX_PADS || pad >= count {
            return Err(ProfileError("Invalid gamepad index".into()));
        }
        if count == 1 {
            self.set("Main", "VirtualGamepadsEnabled", 0);
            return Ok(());
        }

        // Move per-action settings with their gamepad.
        for section in ["bindingcurves", "buttonranges", "rapidtrigger"] {
            let Some(curves) = self.0.get_mut(section) else { continue; };
            let original = std::mem::take(curves);
            for (name, value) in original {
                let mut fields = name.split('_');
                let key = fields.next().unwrap_or_default();
                let index = fields.next().and_then(|part| part.parse::<usize>().ok());
                let action = fields.next();
                let name = match (index, action, fields.next()) {
                    (Some(index), Some(_), None) if index == pad => continue,
                    (Some(index), Some(action), None) if index > pad && index < count => {
                        format!("{key}_{}_{action}", index - 1)
                    }
                    _ => name,
                };
                curves.insert(name, value);
            }
        }
        for suffix in ["axes", "triggers", "buttons"] {
            for next in pad + 1..count {
                let current_section = format!("pad{next}_{suffix}");
                if let Some(keys) = self.0.remove(&format!("pad{}_{suffix}", next + 1)) {
                    self.0.insert(current_section, keys);
                } else {
                    self.0.remove(&current_section);
                }
            }
            self.0.remove(&format!("pad{count}_{suffix}"));
        }
        self.set("Main", "VirtualGamepads", count - 1);
        Ok(())
    }

    fn write_pad(&mut self, pad: usize, config: &Configuration) {
        let prefix = format!("Pad{}", pad + 1);
        for (action, (name, keys)) in SIDES.iter().zip(&config.sides).enumerate() {
            let section = format!("{prefix}_{}", if action < 8 { "Axes" } else { "Triggers" });
            let mask = keys.iter().enumerate().fold(0u8, |bits, (i, &encoded)| {
                bits | (u8::from(encoded & crate::COMPOUND_KEY != 0) << i)
            });
            let field = format!("{name}_Compound");
            if mask == u8::from(keys[0] != 0) {
                self.remove(&section, &field);
            } else {
                self.set(&section, &field, mask);
            }
            let keys = keys.map(crate::side_hid);
            self.set(&section, name, keys[0]);
            for (i, &key) in keys.iter().enumerate().skip(1) {
                let name = format!("{name}{}", i + 1);
                if key != 0 {
                    self.set(&section, &name, key);
                } else {
                    self.remove(&section, &name);
                }
            }
        }
        for (name, mask) in BUTTONS.iter().zip(&config.button_masks) {
            let mut list = Vec::new();
            for (offset, mut chunk) in mask.iter().copied().enumerate() {
                while chunk != 0 {
                    list.push((offset * 64 + chunk.trailing_zeros() as usize).to_string());
                    chunk &= chunk - 1;
                }
            }
            self.set(&format!("{prefix}_Buttons"), name, list.join(","));
        }
    }

    pub fn actions(config: &Configuration, key: u16) -> impl Iterator<Item = usize> + '_ {
        (0..ACTION_COUNT).filter(move |&action| remap_edit::contains(config,action,key))
    }

    pub fn drop_binding(
        &mut self,
        pad: usize,
        action: usize,
        source: u16,
        target: u16,
        copy: bool,
        append: bool,
    ) -> Result<bool> {
        if pad >= MAX_PADS || action >= ACTION_COUNT || usize::from(source.max(target)) >= KEY_COUNT
        {
            return Err(ProfileError("Invalid gamepad binding".into()));
        }
        let configs = self.configurations()?;
        let mut config = configs.into_iter().nth(pad).expect("known pad");
        match remap_edit::halljoy_remap_edit_v1(&mut config, action as u32, source, target, copy, append) {
            Edit::Cancel => return Ok(false),
            Edit::Full => return Err(ProfileError("This direction already has eight assigned keys".into())),
            Edit::Applied => {}
        }
        self.write_pad(pad, &config);
        Ok(true)
    }

    pub fn unbind(&mut self, pad: usize, key: u16) -> Result<bool> {
        if key == 0 || usize::from(key) >= KEY_COUNT {
            return Ok(false);
        }
        let mut config = self
            .configurations()?
            .into_iter()
            .nth(pad)
            .ok_or_else(|| ProfileError("Invalid gamepad index".into()))?;
        if remap_edit::halljoy_remap_edit_v1(&mut config, remap_edit::CLEAR, key, 0, false, false) != Edit::Applied {
            return Ok(false);
        }
        self.write_pad(pad, &config);
        Ok(true)
    }
}

fn binding_section(section: &str) -> bool {
    (1..=MAX_PADS).any(|pad| {
        ["axes", "triggers", "buttons"]
            .iter()
            .any(|suffix| section == format!("pad{pad}_{suffix}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_curve_preset_ini_round_trips() {
        let windows = "[HallJoyPersistence]
SchemaVersion=1
Kind=CurvePreset
[Curve]
Low=175
High=875
AntiDeadzone=200
OutputCap=920
Cp1X=350
Cp1Y=300
Cp2X=600
Cp2Y=850
Cp1W=450
Cp2W=500
Mode=0
Invert=1
";
        let bytes = [0xff, 0xfe]
            .into_iter()
            .chain(windows.encode_utf16().flat_map(u16::to_le_bytes))
            .collect::<Vec<_>>();
        let curve = ProfileDocument::read_curve_preset(&bytes).unwrap();
        assert_eq!(
            curve_values(curve),
            [175, 875, 200, 920, 350, 300, 600, 850, 450, 500]
        );
        assert_eq!([curve.linear, curve.invert], [0, 1]);
        let encoded = ProfileDocument::encode_curve_preset(curve);
        let doc = ProfileDocument::parse(&encoded).unwrap();
        assert_eq!(doc.get("HallJoyPersistence", "Kind"), Some("CurvePreset"));
        assert_eq!(doc.get("Curve", "Low"), Some("175"));
        assert!(curve == ProfileDocument::read_curve_preset(&encoded).unwrap());
    }

    #[test]
    fn compound_palette_roundtrip_independent_keys_and_swap() {
        let mut doc = ProfileDocument::default();
        // A plain drop clears the target. Give each action its own keys.
        for (action, first) in [(1, 4), (8, 12), (9, 20)] {
            assert!(doc.drop_binding(0, action, 0, first, false, false).unwrap());
            assert!(doc.drop_binding(0, action, 0, first + 1, true, false).unwrap());
            assert!(doc.drop_binding(0, action, 0, first + 2, false, true).unwrap());
        }
        let bytes = doc.bundle().unwrap();
        let mut doc = ProfileDocument::profile(&bytes, None).unwrap();
        let mut profile = GamepadProfile::from_ini(&bytes, None).unwrap();
        let mut depth = [0.0; crate::KEY_COUNT];
        for key in [4, 12, 20] { depth[key] = 1.0; }
        let half = &profile.frames(Some(&depth))[0];
        assert!((16383..=16384).contains(&half.axes[0]));
        assert_eq!(half.triggers, [128, 128]);
        for key in [5, 13, 21] { depth[key] = 1.0; }
        let full = &profile.frames(Some(&depth))[0];
        assert_eq!(full.axes[0], i16::MAX);
        assert_eq!(full.triggers, [255, 255]);
        depth.fill(0.0);
        assert_eq!(profile.frames(Some(&depth))[0].triggers, [0, 0]);
        for key in [6, 14, 22] { depth[key] = 1.0; }
        let independent = &profile.frames(Some(&depth))[0];
        assert_eq!(independent.axes[0], i16::MAX);
        assert_eq!(independent.triggers, [255, 255]);
        doc.drop_binding(0, 3, 0, 7, false, false).unwrap();
        doc.drop_binding(0, 1, 4, 7, false, false).unwrap();
        doc.drop_binding(0, 1, 7, 11, true, false).unwrap();
        let config = &doc.configurations().unwrap()[0];
        assert!(config.sides[3].contains(&(4 | crate::COMPOUND_KEY)));
        for key in [5, 7, 11] {
            assert!(config.sides[1].contains(&(key | crate::COMPOUND_KEY)));
        }
        assert!(config.sides[1].contains(&6));
        doc.set("Pad1_Axes", "LX_Plus_Compound", 128);
        assert!(doc.configurations().is_err());
    }

    #[test]
    fn action_presets_drive_only_the_selected_binding_and_survive_mode_changes() {
        let mut document = ProfileDocument::default();
        document.set("Main", "VirtualGamepads", 2);
        document.drop_binding(0, 1, 0, 4, false, false).unwrap();
        document.drop_binding(1, 8, 0, 4, false, false).unwrap();
        document.set_keyboard_override(4, true).unwrap();
        let stick = Action { pad: 0, action: 1 };
        let trigger = Action { pad: 1, action: 8 };
        let target = CurveTarget::Binding(4, trigger);
        document
            .set_separate_binding_curves(4, true, &[stick, trigger])
            .unwrap();
        let original = document.curve_for(CurveTarget::Binding(4, stick)).unwrap();
        assert!(original == document.curve_for(target).unwrap());
        let mut quiet = original;
        for point in &mut quiet.points {
            point.y *= 0.25;
        }
        let preset = ProfileDocument::encode_curve_preset(quiet);
        let quiet = ProfileDocument::read_curve_preset(&preset).unwrap();
        document.set_curve_for(target, quiet);
        let mut depths = [0.0; KEY_COUNT];
        depths[4] = 1.0;
        let sample = |doc: &ProfileDocument| {
            let profile = doc.bundle().unwrap();
            GamepadProfile::from_ini(&profile, None)
                .unwrap()
                .frames(Some(&depths))
        };
        let separate = sample(&document);
        assert_eq!(separate[0].axes[0], i16::MAX);
        assert_eq!(separate[1].triggers[0], 64);
        document.set_separate_binding_curves(4, false, &[]).unwrap();
        assert_eq!(sample(&document)[1].triggers[0], 255);
        document
            .set_separate_binding_curves(4, true, &[stick, trigger])
            .unwrap();
        assert_eq!(sample(&document)[1].triggers[0], 64);
        document.set_keyboard_override(4, false).unwrap();
        assert_eq!(sample(&document)[1].triggers[0], 255);
        document.set_keyboard_override(4, true).unwrap();
        assert_eq!(sample(&document)[1].triggers[0], 64);
        document.remove_gamepad(0, 2).unwrap();
        assert_eq!(sample(&document)[0].triggers[0], 64);
    }

    #[test]
    fn editor_curves_round_trip_and_keep_independent_keyboard_overrides() {
        let mut document = ProfileDocument::default();
        let mut global = document.keyboard_curve(None).unwrap();
        global.points[0].x = 0.175;
        global.invert = 1;
        document.set_keyboard_curve(None, global);
        document.set_keyboard_override(4, true).unwrap();
        let mut override_curve = document.keyboard_curve(Some(4)).unwrap();
        assert_eq!(
            override_curve.points,
            document.keyboard_curve(None).unwrap().points
        );
        override_curve.points[0].x = 0.25;
        override_curve.linear = 0;
        document.set_keyboard_curve(Some(4), override_curve);
        document.set_keyboard_override(4, false).unwrap();
        document.set_keyboard_override(4, true).unwrap();
        let exported = ProfileDocument::profile(&document.bundle().unwrap(), None).unwrap();
        assert!(exported.keyboard_override(4));
        let local = exported.keyboard_curve(Some(4)).unwrap();
        let shared = exported.keyboard_curve(None).unwrap();
        assert_eq!(local.linear, 0);
        assert_ne!(local.points, shared.points);
        assert_eq!(local.keyboard_sample(0.8), 0.0);
        assert!(shared.keyboard_sample(0.8) > 0.0);
    }
    #[test]
    fn remove_gamepad_compacts_bindings_and_curves_but_keeps_disabled_last_pad() {
        let mut doc = ProfileDocument::default();
        for (index, key) in [4, 5, 6].into_iter().enumerate() {
            doc.set(&format!("Pad{}_Buttons", index + 1), "A", key);
            doc.set("BindingCurves", &format!("{key}_{index}_10"), key);
        }
        doc.remove_gamepad(1, 3).unwrap();
        assert_eq!(doc.get("Main", "VirtualGamepads"), Some("2"));
        assert_eq!(doc.get("Pad1_Buttons", "A"), Some("4"));
        assert_eq!(doc.get("Pad2_Buttons", "A"), Some("6"));
        assert_eq!(doc.get("Pad3_Buttons", "A"), None);
        assert_eq!(doc.get("BindingCurves", "4_0_10"), Some("4"));
        assert_eq!(doc.get("BindingCurves", "5_1_10"), None);
        assert_eq!(doc.get("BindingCurves", "6_1_10"), Some("6"));
        assert_eq!(doc.get("BindingCurves", "6_2_10"), None);

        doc.remove_gamepad(1, 2).unwrap();
        doc.remove_gamepad(0, 1).unwrap();
        assert_eq!(doc.get("Main", "VirtualGamepadsEnabled"), Some("0"));
        assert_eq!(doc.get("Pad1_Buttons", "A"), Some("4"));
        assert_eq!(doc.get("BindingCurves", "4_0_10"), Some("4"));
    }

    #[test]
    fn editor_bundle_uses_the_same_mapping_and_preserves_other_sections() {
        let mut doc = ProfileDocument::profile(
            b"[Main]\nVirtualGamepads=2\n[Midi]\nDeviceName=\"Port A\"",
            None,
        )
        .unwrap();
        assert!(doc.drop_binding(1, 0, 0, 4, false, false).unwrap());
        assert!(doc.drop_binding(1, 10, 0, 7, false, false).unwrap());
        assert!(doc.drop_binding(1, 0, 4, 7, false, false).unwrap());
        let data = doc.bundle().unwrap();
        assert_eq!(
            ProfileDocument::parse(&data)
                .unwrap()
                .get("Midi", "DeviceName"),
            Some("Port A")
        );
        let mut profile = GamepadProfile::from_ini(&data, None).unwrap();
        let mut raw = [0.0; KEY_COUNT];
        raw[4] = 1.0;
        raw[7] = 1.0;
        let reports = profile.frames(Some(&raw));
        assert_eq!(reports[0], Frame::default());
        assert_eq!(reports[1].axes[0], i16::MIN);
        assert_eq!(reports[1].buttons, 1);
    }
}
