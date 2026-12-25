//! Native matrix snapshots share the observed-source engine used by Windows.
//! One input contributes an independent voice per physical key. Removing an
//! input retires only that input, including a key hidden by another keyboard.
use super::*;
use crate::Depths;
use std::cell::{Cell, RefCell};

use super::super::desktop::Attack;
struct Frame<'a, F> {
    touch: &'a TouchConfig,
    capture: &'a dyn Fn(Attack),
    waiting: Cell<bool>,
    addresses: [Cell<u64>; ADDRESSES / 64],
    emit: RefCell<F>,
}

impl<F: FnMut(u32)> Events for Frame<'_, F> {
    fn emit(&self, message: u32) {
        (self.emit.borrow_mut())(message);
    }

    fn attack(&self, state: &AttackState, motion: &MotionTrace, event: &Event, code: u16) {
        (self.capture)(Attack::capture(
            state,
            motion,
            self.touch,
            event.source,
            event.sequence,
            event.hid,
            code,
        ));
    }

    fn defer(&self, address: usize) -> bool {
        if !self.waiting.get() {
            return false;
        }
        let bits = &self.addresses[address / 64];
        bits.set(bits.get() | (1 << (address % 64)));
        true
    }
}

pub(in super::super) struct SnapshotVoices {
    engine: Engine,
    keys: [u16; KEY_COUNT],
    shift: [u16; LAYER_KEYS],
    control: [u16; LAYER_KEYS],
}

impl SnapshotVoices {
    pub(in super::super) fn new(bindings: &[(usize, u16, u16, u16)]) -> Self {
        let mut player = Self {
            engine: Engine::create().expect("MIDI voice storage"),
            keys: [0; KEY_COUNT],
            shift: [0; LAYER_KEYS],
            control: [0; LAYER_KEYS],
        };
        for &(hid, code, shift, ctrl) in bindings {
            if usize::from(code) > ADDRESSES {
                continue;
            }
            player.keys[hid] = code;
            if (FIRST_LAYER_HID..FIRST_LAYER_HID + LAYER_KEYS).contains(&hid) {
                player.shift[hid - FIRST_LAYER_HID] = shift;
                player.control[hid - FIRST_LAYER_HID] = ctrl;
            }
        }
        player
    }

    pub(in super::super) fn enable_diagnostics(&mut self) -> bool {
        self.engine.traces.is_some() || self.engine.enable_diagnostics()
    }

    pub(in super::super) fn note(&self, address: usize) -> Note {
        self.engine.notes[address]
    }

    pub(in super::super) fn counters(&self) -> (u64, u64) {
        (self.engine.capacity_loss, self.engine.invalid)
    }

    #[allow(clippy::too_many_arguments)]
    pub(in super::super) fn frame<'a>(
        &mut self,
        sources: impl IntoIterator<Item = (u64, &'a Depths)>,
        sampled: Option<u64>,
        bindings: &[(usize, u16, u16, u16)],
        touch: &TouchConfig,
        pressure: bool,
        modifiers: u8,
        now: u64,
        emit: impl FnMut(u32),
        capture: &dyn Fn(Attack),
    ) -> Report {
        let sink = Frame {
            touch,
            capture,
            waiting: Cell::new(true),
            addresses: std::array::from_fn(|_| Cell::new(0)),
            emit: RefCell::new(emit),
        };
        // Config borrows only self's immutable arrays for the synchronous calls below.
        let config = Config {
            touch: touch.clone(),
            depth_pressure: pressure,
            valid_touch: true,
            keys: &self.keys,
            shift: &self.shift,
            control: &self.control,
        };
        let engine = &mut self.engine;
        engine.begin_frame();
        for (source, depths) in sources {
            for &(hid, code, _, _) in bindings {
                if usize::from(code) > ADDRESSES {
                    continue;
                }
                let raw = depths[hid];
                let available = raw.is_finite();
                let mut event = Event {
                    source,
                    connection: source,
                    sequence: engine.frame,
                    time_us: now,
                    physical: hid as u16,
                    hid: hid as u16,
                    milli: 0,
                    previous: 0,
                    kind: SAMPLE,
                    timing: HOST_SNAPSHOT,
                    _key_space: 0,
                    previous_valid: false,
                    available,
                    depth: if available { raw.clamp(0., 1.) } else { 0. },
                    previous_depth: 0.,
                };
                let Some(i) = engine.route(&event, &config, &sink) else {
                    continue;
                };
                let voice = &engine.voices[i];
                if voice.seeded {
                    event.previous_valid = true;
                    event.previous_depth = voice.depth;
                    // A frame from B is not an acquisition timestamp for A.
                    if sampled != Some(source) && event.depth == voice.depth {
                        continue;
                    }
                }
                engine.replay(&event, &config, modifiers, &sink);
            }
        }
        engine.end_frame(&config, &sink);
        sink.waiting.set(false);
        for (chunk, pending) in sink.addresses.iter().enumerate() {
            let mut bits = pending.get();
            while bits != 0 {
                let address = chunk * 64 + bits.trailing_zeros() as usize;
                engine.render((address + 1) as u16, pressure, &sink);
                bits &= bits - 1;
            }
        }
        engine.touch
    }
}
