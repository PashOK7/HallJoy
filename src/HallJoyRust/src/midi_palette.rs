//! The same one-based MIDI binding IDs drive the palette, drop targets,
//! profile, and rendering. Indices above G9 are not empty note buttons:
//! Shift, Ctrl and the channel's sustain pedal immediately follow the notes.
use crate::midi_performance::{NOTES, CHANNELS, ADDRESSES, SHIFT_BINDING, CTRL_BINDING, SUSTAIN_FIRST};
use crate::remap_edit::MIDI_BASE;

const MAX_NOTES: usize = 25;
const CONTROLS: usize = 3;
pub const CAPACITY: usize = MAX_NOTES + CONTROLS;
pub const DEFAULT_HINT: &str = "Drag MIDI actions onto the keyboard.";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Binding(u16);

impl Binding {
    pub fn from_code(code: u16) -> Option<Self> {
        (1..SUSTAIN_FIRST+CHANNELS).contains(&usize::from(code)).then_some(Self(code))
    }
    pub fn from_action(action: usize) -> Option<Self> {
        let address = action.checked_sub(MIDI_BASE)?;
        Self::from_code(u16::try_from(address.checked_add(1)?).ok()?)
    }
    pub fn code(self) -> u16 { self.0 }
    pub fn action(self) -> usize { MIDI_BASE + usize::from(self.0 - 1) }
    pub fn control(self) -> bool { usize::from(self.0) > ADDRESSES }
    pub fn label(self) -> String {
        match usize::from(self.0) {
            SHIFT_BINDING => "Shift".into(),
            CTRL_BINDING => "Ctrl".into(),
            SUSTAIN_FIRST.. => "CC64".into(),
            code => {
                let note = (code - 1) % NOTES;
                let names = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
                format!("{}{}", names[note % 12], (note / 12) as i32 - 1)
            }
        }
    }
    pub fn hint(self) -> &'static str {
        match usize::from(self.0) {
            SHIFT_BINDING => "Shift layer: black keys",
            CTRL_BINDING => "Ctrl layer: low and high notes",
            SUSTAIN_FIRST.. => "Sustain pedal (CC64)",
            _ => DEFAULT_HINT,
        }
    }
    pub(super) fn rgb(self, bright: bool) -> [u8; 3] {
        let color = if self.control() { [158,194,240] } else { [178,150,240] };
        color.map(|x| x + if bright { 15 } else { 0 })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    base: usize,
    channel: usize,
    notes: usize,
}

impl Palette {
    pub fn new(octave: i32, channel: u32) -> Option<Self> {
        if !(-1..=9).contains(&octave) || channel >= CHANNELS as u32 { return None; }
        let base = ((octave + 1) * 12) as usize;
        Some(Self { base, channel: channel as usize, notes: MAX_NOTES.min(NOTES - base) })
    }

    pub fn count(self) -> usize { self.notes + CONTROLS }

    pub fn binding(self, index: usize) -> Option<Binding> {
        let code = match index.checked_sub(self.notes) {
            None => self.channel * NOTES + self.base + index + 1,
            Some(0) => SHIFT_BINDING,
            Some(1) => CTRL_BINDING,
            Some(2) => SUSTAIN_FIRST + self.channel,
            _ => return None,
        };
        Binding::from_code(code as u16)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_midi_palette_code_v1(octave: i32, channel: u32, index: u32) -> u16 {
    Palette::new(octave, channel).and_then(|p| p.binding(index as usize)).map_or(0, Binding::code)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn channels_edges_and_three_controls_are_one_address_space() {
        for channel in 0..16 {
            for octave in -1..=9 {
                let p = Palette::new(octave, channel).unwrap();
                let first = ((octave + 1) * 12) as u16;
                let count = usize::from((128 - first).min(25));
                assert_eq!(p.count(), count + 3);
                for i in 0..p.count() {
                    let b = p.binding(i).unwrap();
                    assert_eq!(Binding::from_action(b.action()), Some(b));
                    assert_eq!(b.code(), halljoy_midi_palette_code_v1(octave, channel, i as u32));
                    if i < count {
                        assert_eq!(b.code(), channel as u16 * 128 + first + i as u16 + 1);
                        assert_eq!(b.hint(), DEFAULT_HINT);
                    } else {
                        assert_eq!(b.code(), [2049,2050,2051+channel as u16][i-count]);
                        assert_ne!(b.hint(), DEFAULT_HINT);
                    }
                }
                assert_eq!(halljoy_midi_palette_code_v1(octave, channel, p.count() as u32), 0);
            }
        }
        assert!(Palette::new(-2, 0).is_none());
        assert!(Palette::new(4, 16).is_none());
        assert!(Palette::new(10, 0).is_none());
        assert_eq!(halljoy_midi_palette_code_v1(0, 0, u32::MAX), 0);
    }

    #[test]
    fn labels_and_active_colors_match_windows() {
        for (code, expected) in [(1,"C-1"),(2,"C#-1"),(61,"C4"),(2048,"G9"),
            (2049,"Shift"),(2050,"Ctrl"),(2051,"CC64"),(2066,"CC64")] {
            let b = Binding::from_code(code).unwrap();
            assert_eq!(b.label(), expected);
            assert_eq!(b.rgb(false), if code > 2048 { [158,194,240] } else { [178,150,240] });
            assert_eq!(b.rgb(true), b.rgb(false).map(|c| c+15));
        }
        assert!(Binding::from_code(0).is_none());
        assert!(Binding::from_code(2067).is_none());
        for a in [0, MIDI_BASE-1, MIDI_BASE+2066, usize::MAX] {
            assert!(Binding::from_action(a).is_none());
        }
    }
}
