// Shared policy and output liveness checks. Device selection belongs to each OS.
use halljoy_mapping::{
    gamepad_profile::ProfileDocument, midi_desktop::Settings, remap_index::ActionIndex,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Policy {
    keys: [u64; 4],
    midi: [u64; 4],
    pub(super) mouse: u8,
    // Opt in only while the main window is handling gameplay. Mouse
    // filtering and shortcut dispatch still use the real focus state.
    pub(super) main_window: bool,
    // Resolved against the live, single-device map in active(), never a
    // profile's cached layout or factory labels.
    switches: [u8; 2],
    keep_alt_tab: [bool; 2],
}

// Compile bindings on profile changes, never inside a native hook. Keep
// individual slots here so an attaching or failed pad cannot swallow its
// bindings or expose a different player's keys.
#[derive(Clone, Copy, Default)]
struct PadMask {
    keys: [u64; 4],
    switches: u8,
    mouse: u8,
}

#[derive(Clone, Copy, Default)]
pub struct Plan {
    pads: [PadMask; 4],
    base: Policy,
}

fn bound_keys(bound: impl Fn(u16) -> bool, keep_alt_tab: bool) -> ([u64; 4], u8) {
    use halljoy_mapping::{verified_layout::O3C_SWITCHES, wooting::{LEFT_SPACE, RIGHT_SPACE}};
    let mut switches = 0;
    for (i, key) in O3C_SWITCHES.into_iter().enumerate() {
        if bound(key) { switches |= 1 << i; }
    }
    // Both independently sampled halves send an ordinary digital Space.
    let split = bound(LEFT_SPACE) || bound(RIGHT_SPACE);
    let mut keys = [0; 4];
    for hid in 4u16..=231 {
        if keep_alt_tab && matches!(hid, 43 | 226 | 230) { continue; }
        if bound(hid) || (hid == 44 && split) {
            keys[hid as usize / 64] |= 1u64 << (hid % 64);
        }
    }
    (keys, switches)
}

impl Plan {
    pub fn from_profile(
        doc: &ProfileDocument,
        configs: &[ActionIndex],
        midi: Option<&Settings>,
        keep: [bool; 3],
    ) -> Self {
        let mut plan = Self::default();
        let pads = doc.active_gamepads();
        let gamepad = pads != 0 && doc.get("Input", "BlockBoundKeys") == Some("1");
        let pointer = pads != 0 && doc.get("Input", "BlockBoundMouseButtons") == Some("1");
        if gamepad || pointer {
            plan.base.keep_alt_tab[0] = keep[0];
            for (slot, pad) in plan.pads.iter_mut().zip(configs).take(pads) {
                if gamepad {
                    (slot.keys, slot.switches) = bound_keys(|hid| pad.mask(hid) != 0, keep[0]);
                }
                if pointer {
                    for i in u16::from(keep[2])..7 {
                        if pad.mask(halljoy_mapping::mouse_preview::FIRST_HID + i) != 0 {
                            slot.mouse |= 1 << i;
                        }
                    }
                }
            }
        }
        if let Some(settings) = midi && doc.get("Midi", "BlockBoundKeys") == Some("1") {
            plan.base.keep_alt_tab[1] = keep[1];
            (plan.base.midi, plan.base.switches[1]) =
                bound_keys(|hid| settings.binding(hid) != 0, keep[1]);
        }
        plan
    }

    pub(crate) fn in_main_window(mut self, gameplay: bool) -> Self {
        self.base.main_window = gameplay;
        self
    }

    fn for_slots(&self, live: u8) -> Policy {
        let mut policy = self.base;
        for (i, slot) in self.pads.iter().enumerate() {
            if live & (1 << i) == 0 { continue; }
            for (keys, other) in policy.keys.iter_mut().zip(slot.keys) {
                *keys |= other;
            }
            policy.mouse |= slot.mouse;
            policy.switches[0] |= slot.switches;
        }
        policy
    }

    pub(super) fn keyboard_enabled(&self) -> bool {
        self.for_slots(0b1111).keyboard_enabled()
    }
}

impl Policy {
    pub(super) fn keyboard_enabled(&self) -> bool {
        self.keys != [0; 4] || self.midi != [0; 4] || self.switches != [0; 2]
    }
    fn resolve_switches(&mut self, map: &[(u16, u16)]) {
        let bound = std::mem::take(&mut self.switches);
        let Some(labels) = halljoy_mapping::verified_layout::o3c_labels(map) else { return };
        for (i, hid) in labels.into_iter().enumerate() {
            if !(4..=231).contains(&hid) { continue; }
            for (output, mask) in [&mut self.keys, &mut self.midi].into_iter().enumerate() {
                if bound[output] & (1 << i) == 0
                    || (self.keep_alt_tab[output] && matches!(hid, 43 | 226 | 230)) { continue; }
                mask[hid as usize / 64] |= 1 << (hid % 64);
            }
        }
    }
    // Both readers must use the same output availability. A mixed event
    // node is captured once, even when both sets of bindings are enabled.
    pub(super) fn active(mixer: &Mixer) -> Self {
        let state = mixer.desktop.as_ref().unwrap();
        if PAUSE.load(Relaxed) || state.failure.is_some() {
            return Self::default();
        }
        let live = if mixer.onboard.reserved { 0 } else {
            mixer.pads.iter().take(mixer.profile.pad_count()).enumerate()
                .fold(0u8, |mask, (i, pad)| mask | (u8::from(pad.is_some()) << i))
        };
        let mut policy = state.filter.for_slots(live);
        if policy.switches != [0; 2] {
            policy.resolve_switches(mixer.active_assignments().map_or(&[], |map| map.as_ref()));
        }
        if policy.midi != [0; 4] && state.midi.as_ref().is_some_and(|m| m.connected()) {
            for i in 0..4 {
                policy.keys[i] |= policy.midi[i];
            }
        }
        policy.midi = [0; 4];
        policy
    }

    pub(super) fn passthrough(&self, focused: bool) -> bool {
        focused && !self.main_window
    }

    // Native digital reports can arrive independently of the OS filter.
    // Keep ownership and releases intact, masking only the displayed dots.
    pub(super) fn preview_mask(&self, focused: bool) -> [u64; 4] {
        if self.passthrough(focused) { [0; 4] } else { self.keys }
    }

    fn blocked(self, hid: usize) -> bool {
        hid < 232 && self.keys[hid / 64] & (1u64 << (hid % 64)) != 0
    }
}


#[cfg(test)]
mod physical_alias_tests {
    use super::*;
    use halljoy_mapping::mouse_preview::FIRST_HID;
    use halljoy_mapping::wooting::{LEFT_SPACE, RIGHT_SPACE};

    fn policy(game: u16, midi: u16, keep: [bool; 3]) -> Policy {
        let mut doc = ProfileDocument::default();
        doc.set("Main", "VirtualGamepadsEnabled", 1);
        doc.set("Input", "BlockBoundKeys", 1);
        doc.set("Input", "BlockBoundMouseButtons", 1);
        doc.set("Midi", "Enabled", 1);
        doc.set("Midi", "BlockBoundKeys", 1);
        doc.set("Midi", &format!("K{midi}"), 61);
        doc.drop_binding(0, 0, 0, game, false, false).unwrap();
        let music = Settings::from_profile(&doc).unwrap();
        let (_, _, configs) = doc.prepare_bundle().unwrap();
        Plan::from_profile(&doc, &[ActionIndex::new(&configs[0])], Some(&music), keep).for_slots(1)
    }

    #[test]
    fn foreground_gameplay_blocks_live_bindings_but_editing_does_not() {
        let doc = ProfileDocument::parse(
            b"[Main]\nVirtualGamepads=1\nVirtualGamepadsEnabled=1\n[Input]\nBlockBoundKeys=1"
        ).unwrap();
        let mut config = doc.configurations().unwrap().remove(0);
        config.sides[0][..2].copy_from_slice(&[26, 43]);
        let plan = Plan::from_profile(&doc, &[ActionIndex::new(&config)], None, [true; 3]);
        let play = plan.in_main_window(true).for_slots(1);
        let edit = plan.in_main_window(false).for_slots(1);
        assert!(edit.passthrough(true) && !play.passthrough(true));
        assert_eq!(play.preview_mask(true), [1 << 26, 0, 0, 0]);
        assert_eq!(edit.preview_mask(true), [0; 4]);
        assert_eq!(edit.preview_mask(false), play.preview_mask(false));
        assert_eq!(plan.in_main_window(true).for_slots(0).preview_mask(true), [0; 4]);
        assert!(!play.blocked(43) && !play.blocked(25));
    }

    #[test]
    fn only_ready_players_contribute_and_shared_keys_stay_blocked() {
        let doc = ProfileDocument::parse(
            b"[Main]\nVirtualGamepads=4\nVirtualGamepadsEnabled=1\n[Input]\nBlockBoundKeys=1\nBlockBoundMouseButtons=1\n[Midi]\nEnabled=1\nBlockBoundKeys=1\nK18=60"
        ).unwrap();
        let music = Settings::from_profile(&doc).unwrap();
        let mut configs = doc.configurations().unwrap();
        for (i, cfg) in configs.iter_mut().enumerate() {
            cfg.sides[0][..3].copy_from_slice(&[4 + i as u16, FIRST_HID + i as u16, 8]);
        }
        configs[2].sides[0][3] = 0x470;
        configs[3].sides[0][3] = LEFT_SPACE;
        let indexes: Vec<_> = configs.iter().map(ActionIndex::new).collect();
        let plan = Plan::from_profile(&doc, &indexes, Some(&music), [false; 3]);
        for live in 0u8..16 {
            let mut active = plan.for_slots(live);
            active.resolve_switches(&[(0x470, 21), (0x471, 0), (0x472, 0)]);
            for i in 0..4 {
                assert_eq!(active.blocked(4 + i), live & (1 << i) != 0);
            }
            assert_eq!(active.mouse, live);
            assert_eq!(active.blocked(8), live != 0);
            assert_eq!(active.blocked(21), live & 4 != 0);
            assert_eq!(active.blocked(44), live & 8 != 0);
            assert_ne!(active.midi[0] & (1 << 18), 0);
        }
    }

    #[test]
    fn split_space_and_exceptions_are_independent_for_each_output() {
        for hid in [LEFT_SPACE, RIGHT_SPACE] {
            let pad = policy(hid, 43, [false, true, true]);
            assert!(pad.blocked(44));
            assert_eq!(pad.midi, [0; 4]);
            let music = policy(230, hid, [true, false, true]);
            assert!(!music.blocked(230));
            assert_ne!(music.midi[0] & (1 << 44), 0);
        }
        assert_eq!(policy(FIRST_HID, 4, [false; 3]).mouse & 1, 1);
        assert_eq!(policy(FIRST_HID, 4, [true; 3]).mouse & 1, 0);
        assert_ne!(policy(FIRST_HID + 5, 4, [true; 3]).mouse & 32, 0);
    }

    #[test]
    fn o3c_only_a_live_alias_can_filter_an_ordinary_key() {
        let mut current = policy(0x470, 0x471, [false, true, false]);
        assert!(current.keyboard_enabled());
        let mut missing = current;
        missing.resolve_switches(&[(0x470, 0x470), (0x471, 0), (0x472, 4)]);
        assert!(!missing.keyboard_enabled());
        let mut detached = current;
        detached.resolve_switches(&[]);
        assert!(!detached.keyboard_enabled());
        current.resolve_switches(&[(0x470, 4), (0x471, 43), (0x472, 4)]);
        assert!(current.blocked(4));
        assert_eq!(current.midi, [0; 4]);
        let mut shared = policy(0x472, 0x471, [true, false, false]);
        shared.resolve_switches(&[(0x470, 4), (0x471, 43), (0x472, 43)]);
        assert!(!shared.blocked(43));
        assert_ne!(shared.midi[0] & (1 << 43), 0);
    }
}
