//! Adapter for native depth frames. Only bound keys retain attack history.
use super::*;
#[path = "midi_evidence.rs"]
mod evidence;
pub use evidence::Attack;
pub use crate::midi_performance::OutputLedger;
use crate::midi_settings::*;
pub const CLEANUP_CAPACITY: usize = crate::midi_performance::CLEANUP_CAPACITY;
use crate::{
    Depths, KEY_COUNT,
    gamepad_profile::ProfileDocument,
    midi_performance::{ADDRESSES, Controls},
};

/// One MIDI 1.0 Channel Voice UMP on group zero. HallJoy delivers only
/// Note Off, Note On, Poly Pressure and Control Change here.
pub fn ump_note_or_control(message: u32) -> Option<u32> {
    let [status, key, value, reserved] = message.to_le_bytes();
    if !(0x80..=0xbf).contains(&status) || key > 127 || value > 127 || reserved != 0 {
        return None;
    }
    Some(u32::from_be_bytes([0x20, status, key, value]))
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub struct Meter {
    pub speed: u32,
    pub velocity: u8,
    pub active: usize,
    pub last_generated: u32,
    pub interval_us: u64,
    pub quality: u32,
    pub samples: u64,
    pub capacity_loss: u64,
    pub invalid: u64,
    pub notes: crate::tester_view::HeldNotes,
    pub output: DeliveryStats,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub struct DeliveryStats {
    pub messages: u64,
    pub active: u32,
    pub last_sent: u32,
    pub errors: u64,
    pub overflows: u64,
    pub expired: u64,
    pub peak_ms: u64,
    pub merged: u64,
}

/// Only commit a note to the displayed state after the OS accepts it.
/// The cleanup ledger is deliberately more conservative on a failed attack.
#[derive(Default)]
pub struct Delivery {
    sent: [u64; ADDRESSES / 64],
    pub stats: DeliveryStats,
}

fn packed(address: usize, velocity: u8) -> u32 {
    (address as u32 + 1) | (u32::from(velocity) << 12)
}

impl Delivery {
    pub fn annotate(&self, meter: &mut Meter) {
        meter.output = self.stats;
        let count = meter.notes.visible().len();
        for row in &mut meter.notes.rows[..count] {
            let address = row.address as usize;
            row.sent = self.sent.get(address / 64)
                .is_some_and(|bits| bits & (1u64 << (address % 64)) != 0) as u8;
        }
    }

    pub fn accepted(&mut self, msg: u32) {
        self.stats.messages += 1;
        let address = ((msg & 15) as usize) * 128 + ((msg >> 8) as usize & 127);
        let chunk = &mut self.sent[address / 64];
        let bit = 1u64 << (address % 64);
        match msg & 0xf0 {
            0x90 => {
                if *chunk & bit == 0 {
                    self.stats.active += 1;
                }
                *chunk |= bit;
                self.stats.last_sent = packed(address, (msg >> 16) as u8);
            }
            0x80 if *chunk & bit != 0 => {
                *chunk &= !bit;
                self.stats.active -= 1;
            }
            _ => {}
        }
    }

    pub fn disconnected(&mut self) {
        self.sent.fill(0);
        self.stats.active = 0;
    }
}

pub use crate::midi_delivery::same_pressure;
pub const MAX_QUEUE_AGE_MS: u64 = crate::midi_delivery::MAX_QUEUE_AGE_MS;
pub const MAX_PRESSURE_BATCH: usize = crate::midi_delivery::MAX_PRESSURE_BATCH;

#[derive(Clone, PartialEq, Eq)]
pub struct Settings {
    config: TouchConfig,
    pressure: bool,
    bindings: Vec<(usize, u16, u16, u16)>,
}

fn curve_from_profile(doc: &ProfileDocument) -> (TouchConfig, u32) {
    let get = |key: &str, def: u32| {
        doc.get("Midi", key)
            .and_then(|v| v.parse().ok())
            .unwrap_or(def)
    };
    // Explicit v2 files from the original writer used a 100 travels/s fallback.
    // Fresh settings have the complete 70 travels/s factory curve.
    let old = [
        "Touch",
        "FullSpeedMilli",
        "Velocity25",
        "Velocity50",
        "Velocity75",
    ]
    .iter()
    .any(|k| doc.get("Midi", k).is_some());
    let version = get("TouchVersion", if old { 1 } else { 2 }).clamp(1, 2);
    let attack = get("AttackMilli", 200).clamp(1, 1000);
    let release = get("ReleaseMilli", 50).min(attack - 1);
    let defaults = if doc.get("Midi", "TouchVersion") == Some("2") {
        [0, 25000, 50000, 75000, 100000]
    } else {
        DEFAULT_SPEED
    };
    let mut speed =
        std::array::from_fn(|i| get(&format!("VelocityX{i}"), defaults[i]).min(MAX_SPEED));
    if !speed.windows(2).all(|p| p[0] < p[1]) {
        speed = DEFAULT_SPEED;
    }
    let mut level = if version == 1 {
        [
            0,
            get("Velocity25", 500),
            get("Velocity50", 707),
            get("Velocity75", 866),
            1000,
        ]
    } else {
        std::array::from_fn(|i| get(&format!("VelocityY{i}"), DEFAULT_LEVEL[i]))
    };
    if !level.windows(2).all(|p| p[0] <= p[1]) || level[4] > 1000 {
        level = if version == 1 {
            [0, 500, 707, 866, 1000]
        } else {
            DEFAULT_LEVEL
        };
    }
    let axis = get("VelocityAxisMaximum", DEFAULT_AXIS).clamp(1, MAX_SPEED);
    let full_speed = if version == 1 {
        halljoy_midi_full_speed_v1(get("FullSpeedMilli", 0), get("Touch", 1))
    } else {
        speed[4]
    };
    (
        TouchConfig {
            version,
            attack: attack as i32,
            release: release as i32,
            noise: get("NoiseMilli", 2).min(halljoy_midi_limits_v1(2, attack, release, 0, 0).max)
                as i32,
            full_speed,
            speed,
            level: level.map(|v| v as i32),
        },
        axis,
    )
}

pub struct CurveEditor {
    pub speed: [u32; 5],
    pub level: [u32; 5],
    pub legacy: bool,
    pub axis: u32,
    pub thresholds: (u32, u32, u32),
}

impl CurveEditor {
    pub fn load(doc: &ProfileDocument) -> Self {
        let (config, axis) = curve_from_profile(doc);
        let mut speed = config.speed;
        let mut level = config.level;
        if config.version == 1 {
            for i in 0..5 {
                let p = halljoy_midi_legacy_point_v1(config.full_speed, &config.level, i as u32);
                speed[i] = p.speed;
                level[i] = p.level;
            }
        }
        Self {
            speed,
            level: level.map(|v| v as u32),
            legacy: config.version == 1,
            axis,
            thresholds: (
                config.attack as u32,
                config.release as u32,
                config.noise as u32,
            ),
        }
    }

    pub fn save_points(doc: &mut ProfileDocument, speed: [u32; 5], level: [u32; 5]) {
        doc.set("Midi", "TouchVersion", 2);
        for j in 0..5 {
            doc.set("Midi", &format!("VelocityX{j}"), speed[j]);
            doc.set("Midi", &format!("VelocityY{j}"), level[j]);
        }
    }
}

impl Settings {
    pub fn from_profile(doc: &ProfileDocument) -> Option<Self> {
        if doc.get("Midi", "Enabled") != Some("1") {
            return None;
        }
        let get = |key: &str, def: u32| {
            doc.get("Midi", key)
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(def)
        };
        let mut bindings = Vec::new();
        let layers = get("QwertyLayers", 0) == 1;
        let controls = get("ControlBindings", 0) == 1;
        for hid in 1..KEY_COUNT {
            let code = get(&format!("K{hid}"), 0);
            let code = if (1..=2048).contains(&code) {
                code
            } else if controls {
                let c = get(&format!("ControlK{hid}"), 0);
                if !(2049..=2066).contains(&c) {
                    continue;
                }
                c
            } else {
                continue;
            };
            let layer = |name: &str| {
                if layers && (4..=39).contains(&hid) {
                    get(&format!("{name}K{hid}"), 0).min(2049) as u16
                } else {
                    0
                }
            };
            bindings.push((hid, code as u16, layer("Shift"), layer("Ctrl")));
        }
        Some(Self {
            bindings,
            pressure: get("DepthPressure", 1) != 0,
            config: curve_from_profile(doc).0,
        })
    }

    /// Match Windows RetainsVoices on a stable output. Velocity mapping affects
    /// only the next attack. Changes to key ownership or hysteresis need a reset.
    pub fn retains_voices(&self, next: &Self) -> bool {
        self.config.attack == next.config.attack
            && self.config.release == next.config.release
            && self.config.noise == next.config.noise
            && self.pressure == next.pressure
            && self.bindings == next.bindings
    }

    pub fn deepest(&self, depths: &Depths) -> f32 {
        self.bindings
            .iter()
            .filter(|(_, key, _, _)| (1..=2048).contains(key))
            .map(|&(hid, _, _, _)| depths[hid])
            .fold(0., f32::max)
            .clamp(0., 1.)
    }
    pub fn digital_controls(&self) -> impl Iterator<Item = u16> + '_ {
        self.bindings.iter().filter_map(|&(hid, code, _, _)| {
            ((4..=231).contains(&hid) && usize::from(code) > ADDRESSES).then_some(hid as u16)
        })
    }

    pub fn binding(&self, hid: u16) -> u16 {
        self.bindings
            .binary_search_by_key(&(hid as usize), |b| b.0)
            .map_or(0, |i| self.bindings[i].1)
    }
}

pub struct Player {
    pub settings: Settings,
    controls: Controls,
    control_tick: u64,
    digital: [u64; 4],
    switches: Vec<(usize, u16, AttackState)>,
    voices: observations::SnapshotVoices,
    touched: Vec<usize>,
    pub meter: Meter,
}
impl Player {
    pub fn new(settings: Settings) -> Self {
        Self {
            switches: settings.bindings.iter()
                .filter(|&&(_, code, _, _)| usize::from(code) > ADDRESSES)
                .map(|&(hid, code, _, _)| (hid, code, AttackState::default()))
                .collect(),
            voices: observations::SnapshotVoices::new(&settings.bindings),
            settings,
            controls: Controls::default(),
            control_tick: 0,
            digital: [0; 4],
            touched: Vec::with_capacity(ADDRESSES),
            meter: Meter::default(),
        }
    }

    pub fn snapshot(&self, output: &Delivery) -> Meter {
        let mut meter = self.generated();
        output.annotate(&mut meter);
        meter
    }

    pub fn generated(&self) -> Meter {
        let mut meter = self.meter;
        (meter.capacity_loss, meter.invalid) = self.voices.counters();
        for &address in &self.touched {
            let note = self.voices.note(address);
            meter.notes.push(address as u16, note.velocity, note.pressure, false);
        }
        meter
    }

    pub fn frame(&mut self, depths: Option<&Depths>, now: u64, emit: impl FnMut(u32)) {
        self.frame_sources(depths, depths.map(|d| (1, d)), Some(1), now, emit);
    }

    /// The merged keyboard owns the modifier and pedal gates. Individual
    /// connections own their independent note attacks and latched layers.
    pub fn frame_sources<'a>(
        &mut self,
        combined: Option<&Depths>,
        sources: impl IntoIterator<Item = (u64, &'a Depths)>,
        sampled: Option<u64>,
        now: u64,
        emit: impl FnMut(u32),
    ) {
        self.observed_frame(combined, sources, sampled, now, emit, &|_| {});
    }

    /// Call on the control thread, before attaching the new player.
    pub fn enable_diagnostics(&mut self) -> bool {
        self.voices.enable_diagnostics()
    }

    /// A physical keyboard-mode pedal or modifier can participate in the
    /// control gate only. It cannot supply note travel, speed or pressure.
    pub fn digital_control(&mut self, hid: u16, down: bool, now: u64) -> u32 {
        if !(4..=231).contains(&hid) { return 0; }
        let Some((_, code, gate)) = self.switches.iter().find(|(h, _, _)| *h == hid as usize) else {
            return 0;
        };
        let word = &mut self.digital[hid as usize / 64];
        let bit = 1u64 << (hid % 64);
        if down { *word |= bit; } else { *word &= !bit; }
        self.control_tick = self.control_tick.max(now);
        self.controls.apply(hid, *code, down || gate.down, self.control_tick).message
    }

    pub fn release_digital(&mut self, now: u64, mut send: impl FnMut(u32)) {
        for (i, mut bits) in self.digital.into_iter().enumerate() {
            while bits != 0 {
                let key = i as u16 * 64 + bits.trailing_zeros() as u16;
                let message = self.digital_control(key, false, now);
                if message != 0 { send(message); }
                bits &= bits - 1;
            }
        }
    }

    pub fn observed_frame<'a>(
        &mut self,
        combined: Option<&Depths>,
        sources: impl IntoIterator<Item = (u64, &'a Depths)>,
        sampled: Option<u64>,
        now: u64,
        mut emit: impl FnMut(u32),
        capture: &dyn Fn(Attack),
    ) {
        self.meter.samples += u64::from(combined.is_some() && sampled.is_some());
        let mut modifiers = 0;
        self.control_tick = self.control_tick.max(now);
        if combined.is_none() { self.digital = [0; 4]; }
        for (hid, code, attack) in &mut self.switches {
            let input = Input {
                milli: 0,
                depth: combined.map_or(0., |d| d[*hid].clamp(0., 1.)),
                snapshot: true, timestamp_known: true, available: combined.is_some(),
                acquired_unchanged: true,
            };
            observe(attack, &self.settings.config, now, &input, &mut 0, None);
            let physical = *hid < 232 && self.digital[*hid / 64] & (1u64 << (*hid % 64)) != 0;
            let state = self.controls.apply(*hid as u16, *code, attack.down || physical, self.control_tick);
            if state.message != 0 { emit(state.message); }
            modifiers = state.modifiers;
        }
        let report = self.voices.frame(
            sources, sampled, &self.settings.bindings, &self.settings.config,
            self.settings.pressure, modifiers, now,
            |msg| {
                if msg & 0xf0 == 0x90 {
                    let i = (msg & 15) as usize * 128 + ((msg >> 8) & 127) as usize;
                    self.touched.push(i);
                    self.meter.last_generated = packed(i, (msg >> 16) as u8);
                }
                emit(msg);
            },
            capture,
        );
        self.touched.retain(|&i| self.voices.note(i).velocity != 0);
        self.meter.active = self.touched.len();
        self.meter.speed = report.speed;
        self.meter.velocity = report.velocity as u8;
        self.meter.quality = report.quality;
        self.meter.interval_us = report.interval_us;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ump_preserves_channels_notes_pressure_pedal_and_velocity() {
        for channel in 0..16 {
            for (input, output) in [
                (0x7f3c90, 0x20903c7f), (0x003c80, 0x20803c00),
                (0x103ca0, 0x20a03c10), (0x7f40b0, 0x20b0407f),
            ] {
                assert_eq!(ump_note_or_control(input | channel), Some(output | (channel << 16)));
            }
        }
        for invalid in [0x904090, 0x0080a0, 0x1234c0, 0x1234f0, 0x01000090] {
            assert_eq!(ump_note_or_control(invalid), None);
        }
    }

    #[test]
    fn profile_curve_matches_windows_during_zoom_and_conversion() {
        let mut d = ProfileDocument::default();
        d.set("Midi", "Enabled", 1);
        d.set("Midi", "Touch", 2);
        d.set("Midi", "FullSpeedMilli", 0);
        let c = Settings::from_profile(&d).unwrap();
        assert_eq!(c.config.full_speed, 65000);
        assert_eq!(velocity_for_speed(16250., &c.config), 64);
        d.set("Midi", "VelocityAxisMaximum", 15000);
        assert!(c == Settings::from_profile(&d).unwrap());
        let points = CurveEditor::load(&d);
        assert!(points.legacy);
        assert_eq!(points.speed[1], 16250);
        CurveEditor::save_points(&mut d, points.speed, points.level);
        let edited = Settings::from_profile(&d).unwrap();
        for v in points.speed {
            assert_eq!(
                velocity_for_speed(v as f64, &edited.config),
                velocity_for_speed(v as f64, &c.config)
            );
        }
        d = ProfileDocument::default();
        d.set("Midi", "TouchVersion", 2);
        assert_eq!(CurveEditor::load(&d).speed[4], 100000);
        CurveEditor::save_points(&mut d, DEFAULT_SPEED, DEFAULT_LEVEL);
        assert_eq!(CurveEditor::load(&d).speed[4], 70000);
    }

    #[test]
    fn profile_controls_obey_windows_touch_limits() {
        let mut d = ProfileDocument::default();
        for (k, v) in [
            ("Enabled", 1),
            ("AttackMilli", 2),
            ("ReleaseMilli", 40),
            ("NoiseMilli", 99),
            ("VelocityY1", 900),
        ] {
            d.set("Midi", k, v);
        }
        let c = Settings::from_profile(&d).unwrap().config;
        assert_eq!((c.attack, c.release, c.noise), (2, 1, 0));
        assert_eq!(c.level, [0, 250, 500, 750, 1000]);
        d.set("Midi", "AttackMilli", 200);
        assert_eq!(Settings::from_profile(&d).unwrap().config.noise, 50);
    }
    #[test]
    fn held_note_and_pedal_survive_velocity_curve_edits_only() {
        let mut doc = ProfileDocument::default();
        for (k, v) in [
            ("Enabled", 1), ("K4", 61), ("ControlBindings", 1),
            ("ControlK44", 2051), ("DepthPressure", 0), ("QwertyLayers", 1),
        ] {
            doc.set("Midi", k, v);
        }
        let mut p = Player::new(Settings::from_profile(&doc).unwrap());
        let mut keys = [0.; KEY_COUNT];
        let mut out = vec![];
        p.frame(Some(&keys), 1, |m| out.push(m));
        keys[4] = 1.;
        keys[44] = 1.;
        p.frame(Some(&keys), 1000, |m| out.push(m));
        assert_eq!(out, [0x7f40b0, 0x7f3c90]);
        doc.set("Midi", "VelocityY4", 800);
        let next = Settings::from_profile(&doc).unwrap();
        assert_ne!(p.settings.config.level, next.config.level);
        assert!(p.settings.retains_voices(&next));
        p.settings = next;
        out.clear();
        p.frame(Some(&keys), 2000, |m| out.push(m));
        assert!(out.is_empty());
        keys[4] = 0.;
        keys[44] = 0.;
        p.frame(Some(&keys), 3000, |m| out.push(m));
        assert_eq!(out, [0x40b0, 0x3c80]);
        out.clear();
        keys[4] = 1.;
        p.frame(Some(&keys), 4000, |m| out.push(m));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0] & 0xffff, 0x3c90);
        assert!((1..127).contains(&(out[0] >> 16)));
        for (k, v) in [
            ("AttackMilli", 300), ("ReleaseMilli", 30), ("NoiseMilli", 19),
            ("DepthPressure", 1), ("K4", 62), ("ControlK44", 0), ("ShiftK4", 62),
        ] {
            let mut other = doc.clone();
            other.set("Midi", k, v);
            assert!(!p.settings.retains_voices(&Settings::from_profile(&other).unwrap()), "{k}");
        }
    }

    #[test]
    fn ordinary_controls_join_analog_gates_without_changing_note_travel_or_ownership() {
        let mut doc = ProfileDocument::default();
        for (k,v) in [
            ("Enabled", 1), ("K4", 61), ("K5", 63), ("QwertyLayers", 1), ("ShiftK4", 62),
            ("ControlBindings", 1), ("ControlK225", 2049), ("ControlK44", 2053),
            ("ControlK45", 2053), ("DepthPressure", 0),
        ] { doc.set("Midi", k, v); }
        let mut p = Player::new(Settings::from_profile(&doc).unwrap());
        assert_eq!(p.settings.digital_controls().collect::<Vec<_>>(), [44, 45, 225]);
        let mut d = [0.; KEY_COUNT];
        let mut sent = vec![];
        p.frame(Some(&d), 0, |m| sent.push(m));
        assert_eq!(p.digital_control(4, true, 1), 0);
        assert_eq!(p.digital_control(225, true, 20), 0);
        assert_eq!(p.digital_control(44, true, 30), 0x7f40b2);
        assert_eq!(p.digital_control(45, true, 40), 0);
        p.frame(Some(&d), 50, |m| sent.push(m));
        assert!(sent.is_empty());
        assert_eq!(p.meter.active, 0);
        d[4] = 1.;
        d[44] = 1.;
        p.frame(Some(&d), 1_000, |m| sent.push(m));
        assert_eq!(sent, [0x7f3d90]);
        p.release_digital(1_100, |m| sent.push(m));
        assert_eq!(sent, [0x7f3d90]);
        d[4] = 0.;
        d[44] = 0.;
        p.frame(Some(&d), 2_000, |m| sent.push(m));
        assert_eq!(sent, [0x7f3d90, 0x40b2, 0x3d80]);
        assert_eq!(p.digital_control(45, true, 2_100), 0x7f40b2);
        p.release_digital(2_101, |m| sent.push(m));
        p.release_digital(2_102, |m| sent.push(m));
        assert_eq!(&sent[3..], &[0x40b2]);
    }

    #[test]
    fn separate_keyboards_latch_different_notes_on_the_same_key() {
        let mut doc = ProfileDocument::default();
        for (k,v) in [
            ("Enabled", 1), ("K4", 61), ("QwertyLayers", 1), ("ShiftK4", 62),
            ("ControlBindings", 1), ("ControlK225", 2049), ("DepthPressure", 0),
        ] { doc.set("Midi", k, v); }
        let mut p = Player::new(Settings::from_profile(&doc).unwrap());
        let mut a = [0.; KEY_COUNT];
        let mut b = a;
        let mut output = vec![];
        p.frame_sources(Some(&a), [(7, &a), (42, &b)], None, 1, |m| output.push(m));
        a[4] = 1.;
        p.frame_sources(Some(&a), [(7, &a), (42, &b)], Some(7), 1000, |m| output.push(m));
        b[4] = 1.;
        b[225] = 1.;
        p.frame_sources(Some(&b), [(7, &a), (42, &b)], Some(42), 2000, |m| output.push(m));
        assert_eq!(output, [0x7f3c90, 0x7f3d90]);
        p.frame_sources(Some(&b), [(42, &b)], None, 3000, |m| output.push(m));
        assert_eq!(output.last(), Some(&0x3c80));
        assert_eq!(p.meter.active, 1);
        // Reconnecting with a key already held seeds a new owner silently.
        p.frame_sources(Some(&b), [(43, &a), (42, &b)], Some(43), 4000, |m| output.push(m));
        p.frame_sources(Some(&a), [(43, &a)], None, 5000, |m| output.push(m));
        assert_eq!(output, [0x7f3c90, 0x7f3d90, 0x3c80, 0x3d80]);
        assert_eq!(p.meter.active, 0);
    }

    #[test]
    fn simultaneous_owner_transfer_does_not_retrigger_or_drop_a_note() {
        let mut doc = ProfileDocument::default();
        for (k,v) in [("Enabled", 1), ("K4", 61), ("K5", 61), ("DepthPressure", 1)] {
            doc.set("Midi", k, v);
        }
        let mut p = Player::new(Settings::from_profile(&doc).unwrap());
        let mut a = [0.; KEY_COUNT];
        let mut out = vec![];
        p.frame(Some(&a), 1, |m| out.push(m));
        a[4] = 1.;
        p.frame(Some(&a), 1000, |m| out.push(m));
        a[4] = 0.;
        a[5] = 0.5;
        p.frame(Some(&a), 2000, |m| out.push(m));
        assert_eq!(out, [0x7f3c90, 0x7f3ca0, 0x403ca0]);
        p.frame(None, 3000, |m| out.push(m));
        assert_eq!(out.last(), Some(&0x3c80));
        assert_eq!(p.meter.active, 0);
    }

    #[test]
    fn layer_is_latched_and_aliases_release_once() {
        let mut doc = ProfileDocument::default();
        assert!(Settings::from_profile(&doc).is_none());
        for (k, v) in [
            ("Enabled", 1),
            ("K4", 61),
            ("K5", 62),
            ("QwertyLayers", 1),
            ("ShiftK4", 62),
            ("ControlBindings", 1),
            ("ControlK225", 2049),
            ("ControlK44", 2051),
            ("DepthPressure", 0),
        ] {
            doc.set("Midi", k, v)
        }
        let mut p = Player::new(Settings::from_profile(&doc).unwrap());
        let mut keys = [0.; KEY_COUNT];
        let mut out = vec![];
        p.frame(Some(&keys), 1, |m| out.push(m));
        for h in [4, 5, 225, 44] {
            keys[h] = 1.
        }
        p.frame(Some(&keys), 1000, |m| out.push(m));
        assert_eq!(out, [0x7f40b0, 0x7f3d90]);
        keys[225] = 0.;
        keys[5] = 0.;
        p.frame(Some(&keys), 2000, |m| out.push(m));
        assert_eq!(out.len(), 2);
        p.frame(None, 3000, |m| out.push(m));
        assert_eq!(&out[2..], &[0x40b0, 0x3d80]);
        p.frame(Some(&keys), 4000, |m| out.push(m));
        assert_eq!(out.len(), 4);
    }

    #[test]
    fn sent_state_tracks_successful_delivery_and_independent_channels() {
        let mut doc = ProfileDocument::default();
        for (k, v) in [("Enabled", 1), ("K4", 2048), ("K5", 1), ("K6", 1)] {
            doc.set("Midi", k, v);
        }
        let mut player = Player::new(Settings::from_profile(&doc).unwrap());
        let mut output = Delivery::default();
        let mut keys = [0.; KEY_COUNT];
        player.frame(Some(&keys), 1, |_| {});
        keys[4] = 1.;
        keys[5] = 0.7;
        keys[6] = 0.4;
        let mut events = Vec::new();
        player.frame(Some(&keys), 1000, |m| events.push(m));
        let meter = player.snapshot(&output);
        assert_eq!((meter.notes.count, meter.output.active), (2, 0));
        assert_eq!(meter.notes.rows[0].address, 0);
        assert_eq!(meter.notes.rows[1].address, 2047);
        assert_eq!(meter.notes.rows[0].pressure, halljoy_midi_pressure(0.7));
        assert_eq!(meter.notes.rows[0].sent, 0);
        for m in events {
            output.accepted(m);
        }
        let meter = player.snapshot(&output);
        assert_eq!(meter.output.active, 2);
        assert_eq!(meter.notes.rows[1].sent, 1);
        assert_eq!(meter.output.last_sent, meter.last_generated);
        keys[5] = 0.;
        player.frame(Some(&keys), 2000, |m| output.accepted(m));
        assert_eq!(player.snapshot(&output).output.active, 2);
        player.frame(None, 3000, |m| output.accepted(m));
        let meter = player.snapshot(&output);
        assert_eq!((meter.notes.count, meter.output.active), (0, 0));
        assert!(meter.output.messages >= 6);
        assert_eq!(meter.samples, 3);
    }
}
