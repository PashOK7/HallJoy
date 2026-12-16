//! Adapter for native depth frames. Only bound keys retain attack history.
use super::*;
pub use crate::midi_performance::OutputLedger;
use crate::midi_settings::*;
pub const CLEANUP_CAPACITY: usize = crate::midi_performance::CLEANUP_CAPACITY;
use crate::{
    Depths, KEY_COUNT,
    gamepad_profile::ProfileDocument,
    midi_performance::{ADDRESSES, Controls, resolve_note},
};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub struct Meter {
    pub speed: u32,
    pub velocity: u8,
    pub active: usize,
    pub last_generated: u32,
    pub interval_us: u64,
    pub quality: u32,
    pub samples: u64,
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

    pub fn deepest(&self, depths: &Depths) -> f32 {
        self.bindings
            .iter()
            .filter(|(_, key, _, _)| (1..=2048).contains(key))
            .map(|&(hid, _, _, _)| depths[hid])
            .fold(0., f32::max)
            .clamp(0., 1.)
    }
    pub fn binding(&self, hid: u16) -> u16 {
        self.bindings
            .binary_search_by_key(&(hid as usize), |b| b.0)
            .map_or(0, |i| self.bindings[i].1)
    }
}

#[derive(Default)]
struct Key {
    attack: AttackState,
    latched: u16,
}
pub struct Player {
    pub settings: Settings,
    keys: Vec<Key>,
    controls: Controls,
    old: Vec<Note>,
    new: Vec<Note>,
    touched: Vec<usize>,
    pub meter: Meter,
}
impl Player {
    pub fn new(settings: Settings) -> Self {
        Self {
            keys: (0..settings.bindings.len())
                .map(|_| Key::default())
                .collect(),
            settings,
            controls: Controls::default(),
            old: vec![Note::default(); ADDRESSES],
            new: vec![Note::default(); ADDRESSES],
            touched: Vec::with_capacity(ADDRESSES),
            meter: Meter::default(),
        }
    }
    pub fn snapshot(&self, output: &Delivery) -> Meter {
        let mut meter = self.meter;
        meter.output = output.stats;
        for &address in &self.touched {
            let note = self.old[address];
            let sent = output.sent[address / 64] & (1u64 << (address % 64)) != 0;
            meter
                .notes
                .push(address as u16, note.velocity, note.pressure, sent);
        }
        meter
    }

    pub fn frame(&mut self, depths: Option<&Depths>, now: u64, mut emit: impl FnMut(u32)) {
        self.meter.samples += u64::from(depths.is_some());
        let depth = |hid: usize| depths.map_or(0., |d| d[hid].clamp(0., 1.));
        let mut modifiers = 0;
        for (&(hid, code, _, _), key) in self.settings.bindings.iter().zip(&mut self.keys) {
            let input = Input {
                milli: 0,
                depth: depth(hid),
                snapshot: true,
                timestamp_known: true,
                available: depths.is_some(),
                acquired_unchanged: true,
            };
            observe(
                &mut key.attack,
                &self.settings.config,
                now,
                &input,
                &mut 0,
                None,
            );
            if code > 2048 {
                let state = self.controls.apply(hid as u16, code, key.attack.down, now);
                if state.message != 0 {
                    emit(state.message)
                }
                modifiers = state.modifiers;
            }
        }
        for (&(hid, base, shift, ctrl), key) in self.settings.bindings.iter().zip(&mut self.keys) {
            if base > 2048 {
                continue;
            }
            if !key.attack.down {
                key.latched = 0;
                continue;
            }
            if key.latched == 0 {
                let code = resolve_note(base, shift, ctrl, modifiers);
                key.latched = if code == 0 { u16::MAX } else { code };
                if code != 0 {
                    self.meter.speed = key.attack.last.speed;
                    self.meter.velocity = key.attack.velocity;
                    self.meter.quality = key.attack.last.quality;
                    self.meter.interval_us = key.attack.last.interval_us;
                }
            }
            if key.latched > 2048 || key.attack.velocity == 0 {
                continue;
            }
            let i = usize::from(key.latched - 1);
            let note = &mut self.new[i];
            if self.old[i].velocity == 0 && note.velocity == 0 {
                self.touched.push(i)
            }
            note.velocity = note.velocity.max(key.attack.velocity);
            note.pressure = note.pressure.max(halljoy_midi_pressure(depth(hid)));
        }
        self.touched.retain(|&i| {
            let mut desired = std::mem::take(&mut self.new[i]);
            let delta = render_note(i as u32, &self.old[i], &mut desired, self.settings.pressure);
            if delta.edge & 0xf0 == 0x90 {
                self.meter.last_generated = packed(i, desired.velocity);
            }
            for msg in [delta.edge, delta.pressure] {
                if msg != 0 {
                    emit(msg)
                }
            }
            self.old[i] = desired;
            desired.velocity != 0
        });
        self.meter.active = self.touched.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
