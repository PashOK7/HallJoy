use crate::{KEY_COUNT, midi::message};

pub(crate) const NOTES: usize = 128;
pub(crate) const CHANNELS: usize = 16;
pub(crate) const ADDRESSES: usize = NOTES * CHANNELS;
pub(crate) const SHIFT_BINDING: usize = ADDRESSES + 1;
pub(crate) const CTRL_BINDING: usize = SHIFT_BINDING + 1;
pub(crate) const SUSTAIN_FIRST: usize = CTRL_BINDING + 1;
const CONTROL_COUNT: usize = 2 + CHANNELS;
pub(crate) const CLEANUP_CAPACITY: usize = ADDRESSES + CHANNELS;
const SILENT_LAYER: usize = ADDRESSES + 1;
const SHIFT: u8 = 1;
const CTRL: u8 = 2;

pub fn resolve_note(base: u16, shift: u16, control: u16, modifiers: u8) -> u16 {
    if base == 0 || usize::from(base) > ADDRESSES {
        return 0;
    }
    let use_control = modifiers & CTRL != 0;
    let layer = if use_control {
        control
    } else if modifiers != 0 {
        shift
    } else {
        0
    };
    match usize::from(layer) {
        0 => base,
        1..=ADDRESSES => layer,
        // Older Virtual Piano files marked absent black notes as silent.
        SILENT_LAYER if !use_control => base,
        _ => 0,
    }
}

fn sustain(channel: usize, down: bool) -> u32 {
    message(
        0xb0,
        (channel * NOTES + 64) as u32,
        if down { 127 } else { 0 },
    )
}

#[repr(C)]
pub struct Controls {
    last_edges: [u64; KEY_COUNT],
    held: [u16; KEY_COUNT],
    owners: [u16; CONTROL_COUNT],
    last_reset: u64,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            last_edges: [0; KEY_COUNT],
            held: [0; KEY_COUNT],
            owners: [0; CONTROL_COUNT],
            last_reset: 0,
        }
    }
}

#[repr(C)]
#[derive(Default)]
pub struct ControlUpdate {
    pub(crate) message: u32,
    pub(crate) modifiers: u8,
}

impl Controls {
    fn modifiers(&self) -> u8 {
        (u8::from(self.owners[0] != 0) * SHIFT) | (u8::from(self.owners[1] != 0) * CTRL)
    }

    pub fn apply(&mut self, hid: u16, code: u16, down: bool, tick: u64) -> ControlUpdate {
        let hid = usize::from(hid);
        let code_index = usize::from(code).wrapping_sub(SHIFT_BINDING);
        if hid == 0
            || hid >= KEY_COUNT
            || code_index >= CONTROL_COUNT
            || tick < self.last_reset
            || tick < self.last_edges[hid]
        {
            return ControlUpdate {
                message: 0,
                modifiers: self.modifiers(),
            };
        }
        self.last_edges[hid] = tick;
        let mut output = 0;
        if down && self.held[hid] == 0 {
            self.held[hid] = code;
            self.owners[code_index] += 1;
            if usize::from(code) >= SUSTAIN_FIRST && self.owners[code_index] == 1 {
                output = sustain(usize::from(code) - SUSTAIN_FIRST, true);
            }
        } else if !down && self.held[hid] == code {
            self.held[hid] = 0;
            self.owners[code_index] -= 1;
            if usize::from(code) >= SUSTAIN_FIRST && self.owners[code_index] == 0 {
                output = sustain(usize::from(code) - SUSTAIN_FIRST, false);
            }
        }
        ControlUpdate {
            message: output,
            modifiers: self.modifiers(),
        }
    }

    pub fn release(&mut self, tick: u64) -> u16 {
        let mut channels = 0;
        for (channel, &holders) in self.owners[2..].iter().enumerate() {
            if holders != 0 {
                channels |= 1 << channel;
            }
        }
        self.held.fill(0);
        self.owners.fill(0);
        self.last_reset = tick;
        channels
    }
}

#[repr(C)]
#[derive(Default)]
pub struct OutputLedger {
    notes: [u64; ADDRESSES / 64],
    channels: u16,
}

fn address(message: u32) -> usize {
    ((message as usize & 15) * NOTES) + ((message as usize >> 8) & 127)
}

impl OutputLedger {
    /// Mark attacks before the driver call so even ambiguous delivery is cleaned up.
    pub fn prepare(&mut self, message: u32) -> bool {
        let addr = address(message);
        let bit = 1 << (addr % 64);
        match message & 0xf0 {
            0x90 => {
                self.notes[addr / 64] |= bit;
                self.channels |= 1 << (addr / NOTES);
                true
            }
            0x80 | 0xa0 => self.notes[addr / 64] & bit != 0,
            _ => {
                if message == sustain(addr / NOTES, true) {
                    self.channels |= 1 << (addr / NOTES);
                }
                true
            }
        }
    }

    pub fn complete(&mut self, message: u32) {
        if message & 0xf0 == 0x80 {
            let addr = address(message);
            self.notes[addr / 64] &= !(1 << (addr % 64));
        }
    }

    pub fn clear(&mut self, out: &mut [u32; CLEANUP_CAPACITY]) -> usize {
        let mut written = 0;
        for (chunk, bits) in self.notes.iter_mut().enumerate() {
            while *bits != 0 {
                let addr = chunk * 64 + bits.trailing_zeros() as usize;
                out[written] = message(0x80, addr as u32, 0);
                written += 1;
                *bits &= *bits - 1;
            }
        }
        for channel in 0..CHANNELS {
            if self.channels & (1 << channel) != 0 {
                out[written] = sustain(channel, false);
                written += 1;
            }
        }
        self.channels = 0;
        written
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_midi_resolve_note(base: u16, shift: u16, control: u16, modifiers: u8) -> u16 {
    resolve_note(base, shift, control, modifiers)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_midi_controls_apply(
    state: *mut Controls,
    hid: u16,
    code: u16,
    down: bool,
    tick: u64,
    update: *mut ControlUpdate,
) {
    // The producer exclusively owns these distinct objects for the call.
    if let (Some(state), Some(update)) = unsafe { (state.as_mut(), update.as_mut()) } {
        *update = state.apply(hid, code, down, tick);
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_midi_controls_release(state: *mut Controls, tick: u64) -> u16 {
    // Same ownership as halljoy_midi_controls_apply.
    unsafe { state.as_mut() }.map_or(0, |state| state.release(tick))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_midi_output_prepare(state: *mut OutputLedger, message: u32) -> bool {
    // The WinMM worker owns a distinct ledger for its output.
    unsafe { state.as_mut() }.is_some_and(|state| state.prepare(message))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_midi_output_complete(state: *mut OutputLedger, message: u32) {
    // The adapter calls this only after a successful driver call.
    if let Some(state) = unsafe { state.as_mut() } {
        state.complete(message);
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_midi_output_clear(
    state: *mut OutputLedger,
    output: *mut [u32; CLEANUP_CAPACITY],
) -> usize {
    // The ledger and fixed-capacity destination are distinct and exclusively borrowed.
    if let (Some(state), Some(output)) = unsafe { (state.as_mut(), output.as_mut()) } {
        state.clear(output)
    } else {
        0
    }
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<Controls>() == 11608);
    assert!(std::mem::offset_of!(Controls, last_reset) == 11600);
    assert!(std::mem::size_of::<ControlUpdate>() == 8);
    assert!(std::mem::size_of::<OutputLedger>() == 264);
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_silent_and_inherited_layers_with_ctrl_priority() {
        assert_eq!(resolve_note(50, 51, 61, SHIFT | CTRL), 61);
        assert_eq!(resolve_note(50, 0, 61, SHIFT), 50);
        assert_eq!(resolve_note(50, SILENT_LAYER as u16, 61, SHIFT), 50);
        assert_eq!(resolve_note(50, 51, SILENT_LAYER as u16, SHIFT | CTRL), 0);
        assert_eq!(resolve_note(SUSTAIN_FIRST as u16, 0, 0, 0), 0);
    }

    #[test]
    fn digital_controls_keep_aliases_and_ignore_older_edges() {
        let mut controls = Controls::default();
        let pedal = (SUSTAIN_FIRST + 15) as u16;
        assert_eq!(
            controls.apply(44, pedal, true, 1).message,
            sustain(15, true)
        );
        assert_eq!(controls.apply(58, pedal, true, 2).message, 0);
        assert_eq!(controls.apply(44, pedal, false, 3).message, 0);
        assert_eq!(controls.apply(44, pedal, true, 1).message, 0);
        assert_eq!(
            controls.apply(58, pedal, false, 4).message,
            sustain(15, false)
        );
        assert_eq!(
            controls.apply(57, SHIFT_BINDING as u16, true, 5).modifiers,
            SHIFT
        );
        assert_eq!(
            controls.apply(58, CTRL_BINDING as u16, true, 6).modifiers,
            SHIFT | CTRL
        );
        controls.apply(44, pedal, true, 7);
        assert_eq!(controls.release(8), 1 << 15);
        assert_eq!(controls.apply(44, pedal, true, 7).message, 0);
        assert_eq!(controls.apply(KEY_COUNT as u16, pedal, true, 9).message, 0);
    }

    #[test]
    fn output_cleanup_includes_unacknowledged_attacks_and_pedal_only_channels() {
        let mut delivery = OutputLedger::default();
        let mut cleanup = [0; CLEANUP_CAPACITY];
        assert!(!delivery.prepare(message(0x80, 14, 0)));
        assert!(!delivery.prepare(message(0xa0, 14, 99)));
        assert!(delivery.prepare(message(0x90, 2047, 100)));
        assert!(delivery.prepare(message(0x90, 14, 100)));
        assert!(delivery.prepare(message(0x80, 14, 0)));
        delivery.complete(message(0x80, 14, 0));
        assert!(delivery.prepare(sustain(5, true)));
        assert_eq!(delivery.clear(&mut cleanup), 4);
        assert_eq!(
            cleanup[..4],
            [
                message(0x80, 2047, 0),
                sustain(0, false),
                sustain(5, false),
                sustain(15, false)
            ]
        );
        assert_eq!(delivery.clear(&mut cleanup), 0);
        for address in 0..ADDRESSES as u32 {
            assert!(delivery.prepare(message(0x90, address, 1)));
        }
        assert_eq!(delivery.clear(&mut cleanup), CLEANUP_CAPACITY);
        for (address, &off) in cleanup[..ADDRESSES].iter().enumerate() {
            assert_eq!(off, message(0x80, address as u32, 0));
        }
        for (channel, &off) in cleanup[ADDRESSES..].iter().enumerate() {
            assert_eq!(off, sustain(channel, false));
        }
    }
}
