// Shared policy and output liveness checks. Device selection belongs to each OS.
use halljoy_mapping::{
    gamepad_profile::ProfileDocument, midi_desktop::Settings, remap_index::ActionIndex,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Policy {
    keys: [u64; 4],
    midi: [u64; 4],
    pub(super) mouse: u8,
    // Resolved against the live, single-device map in active(), never a
    // profile's cached layout or factory labels.
    switches: [u8; 2],
    keep_alt_tab: [bool; 2],
}
impl Policy {
    pub fn from_profile(
        doc: &ProfileDocument,
        configs: &[ActionIndex],
        midi: Option<&Settings>,
        keep: [bool; 3],
    ) -> Self {
        let mut policy = Self::default();
        let pads = doc.active_gamepads() != 0;
        let gamepad = pads && doc.get("Input", "BlockBoundKeys") == Some("1");
        let music = doc.get("Midi", "BlockBoundKeys") == Some("1");
        let pointer = pads && doc.get("Input", "BlockBoundMouseButtons") == Some("1");
        if !(gamepad || music || pointer) {
            return policy;
        }
        use halljoy_mapping::{verified_layout::O3C_SWITCHES, wooting::{LEFT_SPACE, RIGHT_SPACE}};
        let bound = |hid| configs.iter().any(|pad| pad.mask(hid) != 0);
        let note = |hid| midi.is_some_and(|s| s.binding(hid) != 0);
        for (i, key) in O3C_SWITCHES.into_iter().enumerate() {
            if gamepad && bound(key) { policy.switches[0] |= 1 << i; }
            if music && note(key) { policy.switches[1] |= 1 << i; }
        }
        policy.keep_alt_tab = [keep[0], keep[1]];
        // Both independently sampled halves send an ordinary digital Space.
        let split_pad = gamepad && (bound(LEFT_SPACE) || bound(RIGHT_SPACE));
        let split_midi = music && (note(LEFT_SPACE) || note(RIGHT_SPACE));
        for hid in 4u16..=231 {
            let i = hid as usize / 64;
            let mask = 1u64 << (hid % 64);
            let alt_tab = matches!(hid, 43 | 226 | 230);
            if gamepad && !(alt_tab && keep[0]) && (bound(hid) || (hid == 44 && split_pad)) {
                policy.keys[i] |= mask;
            }
            if music && !(alt_tab && keep[1]) && (note(hid) || (hid == 44 && split_midi)) {
                policy.midi[i] |= mask;
            }
        }
        if pointer {
            for i in u16::from(keep[2])..7 {
                if bound(halljoy_mapping::mouse_preview::FIRST_HID + i) {
                    policy.mouse |= 1 << i;
                }
            }
        }
        policy
    }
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
        let mut policy = state.filter;
        if policy.switches != [0; 2] {
            policy.resolve_switches(mixer.active_assignments().map_or(&[], |map| map.as_ref()));
        }
        if mixer.output_error.is_some() || !mixer.pads.iter().any(Option::is_some) {
            policy.keys = [0; 4];
            policy.mouse = 0;
        }
        if policy.midi != [0; 4] && state.midi.as_ref().is_some_and(|m| m.connected()) {
            for i in 0..4 {
                policy.keys[i] |= policy.midi[i];
            }
        }
        policy.midi = [0; 4];
        policy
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
        Policy::from_profile(&doc, &[ActionIndex::new(&configs[0])], Some(&music), keep)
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
