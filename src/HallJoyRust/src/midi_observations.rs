use super::{
    AttackState, Input, MotionTrace, Note, Report, SPARSE, TouchConfig, message, observe,
    render_note,
};
use crate::{
    KEY_COUNT, MASK_CHUNKS,
    midi_performance::{ADDRESSES, resolve_note},
};
use std::{
    alloc::{Layout, alloc},
    ffi::c_void,
    ptr,
};

#[cfg(feature = "portable-hid-catalog")]
#[path = "midi_observed_frames.rs"]
mod frames;
#[cfg(feature = "portable-hid-catalog")]
pub(super) use frames::SnapshotVoices;

const VOICES: usize = 2048;
const EMPTY: u16 = VOICES as u16;
const DELETED: u16 = EMPTY + 1;
const TABLE: usize = VOICES * 2;
const FIRST_LAYER_HID: usize = 4;
const LAYER_KEYS: usize = 36;
const SAMPLE: u8 = 0;
const DISCONNECT: u8 = 1;
const RETAIN_SNAPSHOT: u8 = 3;
const HOST_SNAPSHOT: u8 = 1;

#[repr(C)]
struct Event {
    source: u64,
    connection: u64,
    sequence: u64,
    time_us: u64,
    physical: u16,
    hid: u16,
    milli: u16,
    previous: u16,
    kind: u8,
    timing: u8,
    _key_space: u8,
    previous_valid: bool,
    available: bool,
    depth: f32,
    previous_depth: f32,
}

impl Event {
    fn depth(&self) -> f32 {
        if self.depth >= 0.0 { self.depth } else { f32::from(self.milli) / 1000.0 }
    }

    fn previous_depth(&self) -> f32 {
        if self.previous_depth >= 0.0 { self.previous_depth } else { f32::from(self.previous) / 1000.0 }
    }
}

#[repr(C)]
struct Config {
    touch: TouchConfig,
    depth_pressure: bool,
    valid_touch: bool,
    keys: *const [u16; KEY_COUNT],
    shift: *const [u16; LAYER_KEYS],
    control: *const [u16; LAYER_KEYS],
}

impl Config {
    fn base(&self, hid: u16) -> u16 {
        // The adapter provides immutable profile storage for this call.
        unsafe { self.keys.as_ref() }
            .and_then(|keys| keys.get(usize::from(hid)))
            .copied()
            .filter(|&code| usize::from(code) <= ADDRESSES)
            .unwrap_or(0)
    }

    fn note(&self, hid: u16, modifiers: u8) -> u16 {
        let base = self.base(hid);
        let slot = usize::from(hid).wrapping_sub(FIRST_LAYER_HID);
        if base == 0 || modifiers == 0 || slot >= LAYER_KEYS {
            return base;
        }
        // Layer storage, when present, belongs to the same immutable profile.
        if let (Some(shift), Some(control)) =
            unsafe { (self.shift.as_ref(), self.control.as_ref()) }
        {
            return resolve_note(base, shift[slot], control[slot], modifiers);
        }
        base
    }
}

#[repr(C)]
struct AttackContext {
    source: u64,
    connection: u64,
    sequence: u64,
    physical: u16,
    hid: u16,
    code: u16,
}

#[repr(C)]
struct Sinks {
    emit_context: *mut c_void,
    emit: Option<unsafe extern "C" fn(*mut c_void, u32)>,
    attack_context: *mut c_void,
    attack: Option<
        unsafe extern "C" fn(
            *mut c_void,
            *const AttackState,
            *const MotionTrace,
            *const AttackContext,
        ),
    >,
}

trait Events {
    fn emit(&self, message: u32);
    fn attack(&self, state: &AttackState, trace: &MotionTrace, event: &Event, code: u16);
    // Timestamped events render immediately. An atomic matrix snapshot
    // consolidates the affected addresses after updating all of its keys.
    fn defer(&self, _address: usize) -> bool { false }
}

impl Events for Sinks {
    fn emit(&self, message: u32) {
        if let Some(emit) = self.emit {
            // Callback and context are borrowed for this call and do not unwind.
            unsafe { emit(self.emit_context, message) };
        }
    }

    fn attack(&self, state: &AttackState, trace: &MotionTrace, event: &Event, code: u16) {
        if let Some(attack) = self.attack {
            let context = AttackContext {
                source: event.source,
                connection: event.connection,
                sequence: event.sequence,
                physical: event.physical,
                hid: event.hid,
                code,
            };
            // The context and the voice's state remain live for the callback.
            unsafe { attack(self.attack_context, state, trace, &context) };
        }
    }
}

#[repr(C)]
struct View {
    notes: *const [Note; ADDRESSES],
    touch: *const Report,
    covered: *const [u64; MASK_CHUNKS],
    sparse: u64,
    invalid: u64,
    capacity_loss: u64,
}

#[derive(Default)]
struct Voice {
    source: u64,
    connection: u64,
    seen: u64,
    last_us: u64,
    physical: u16,
    hid: u16,
    base_code: u16,
    code: u16,
    next: u16,
    attack: AttackState,
    depth: f32,
    baseline_depth: f32,
    baseline_available: bool,
    snapshot: bool,
    seeded: bool,
}

struct Engine {
    voices: Vec<Voice>,
    traces: Option<Vec<MotionTrace>>,
    heads: [u16; ADDRESSES],
    lookup: [u16; TABLE],
    notes: [Note; ADDRESSES],
    covered: [u64; MASK_CHUNKS],
    touch: Report,
    frame: u64,
    sparse: u64,
    invalid: u64,
    capacity_loss: u64,
    used: usize,
    snapshot_routing_deferred: bool,
}

impl Engine {
    fn create() -> Option<Self> {
        let mut voices = Vec::new();
        voices.try_reserve_exact(VOICES).ok()?;
        voices.resize_with(VOICES, Voice::default);
        Some(Self {
            voices,
            traces: None,
            heads: [EMPTY; ADDRESSES],
            lookup: [EMPTY; TABLE],
            notes: [Note::default(); ADDRESSES],
            covered: [0; MASK_CHUNKS],
            touch: Report::default(),
            frame: 0,
            sparse: 0,
            invalid: 0,
            capacity_loss: 0,
            used: 0,
            snapshot_routing_deferred: false,
        })
    }

    fn enable_diagnostics(&mut self) -> bool {
        let mut traces = Vec::new();
        if traces.try_reserve_exact(VOICES).is_err() {
            return false;
        }
        traces.resize_with(VOICES, MotionTrace::default);
        self.traces = Some(traces);
        true
    }

    fn reset_trace(&mut self, index: usize) {
        if let Some(traces) = self.traces.as_mut() {
            traces[index] = MotionTrace::default();
        }
    }

    fn reset(&mut self, sinks: &impl Events) {
        for (address, note) in self.notes.iter_mut().enumerate() {
            if note.velocity != 0 {
                sinks.emit(message(0x80, address as u32, 0));
            }
            *note = Note::default();
        }
        // Unused slots have already been initialized or cleared.
        self.voices[..self.used].fill_with(Voice::default);
        if let Some(traces) = self.traces.as_mut() {
            traces[..self.used].fill_with(MotionTrace::default);
        }
        self.heads.fill(EMPTY);
        self.lookup.fill(EMPTY);
        self.covered.fill(0);
        self.used = 0;
    }

    fn begin_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        self.covered.fill(0);
        self.snapshot_routing_deferred = false;
    }

    fn end_frame(&mut self, config: &Config, sinks: &impl Events) {
        for index in 0..self.used {
            let voice = &mut self.voices[index];
            if voice.seen != self.frame {
                self.release(index, config, sinks);
                self.remove_index(index);
                self.voices[index] = Voice::default();
            } else if !voice.baseline_available {
                self.release(index, config, sinks);
            } else if !voice.seeded {
                // A baseline records a held key as state only.
                seed_released(&mut voice.attack, config, voice.baseline_depth);
                voice.seeded = true;
            }
        }
    }

    fn route(&mut self, event: &Event, config: &Config, sinks: &impl Events) -> Option<usize> {
        if event.kind == RETAIN_SNAPSHOT {
            self.snapshot_routing_deferred = true;
            for voice in &mut self.voices[..self.used] {
                if voice.source != 0 && voice.snapshot {
                    voice.seen = self.frame;
                }
            }
            return None;
        }
        let hid = usize::from(event.hid);
        if event.source == 0
            || event.connection == 0
            || event.physical == 0
            || hid == 0
            || hid >= KEY_COUNT
        {
            return None;
        }
        self.covered[hid / 64] |= 1 << (hid % 64);
        let code = config.base(event.hid);
        if code == 0 {
            return None;
        }
        let index = if let Some(index) = self.find(event) {
            index
        } else {
            if !event.available {
                return None;
            }
            let index = if let Some(free) = self.voices[..self.used]
                .iter()
                .position(|voice| voice.source == 0)
            {
                free
            } else {
                if self.used == VOICES {
                    self.capacity_loss += 1;
                    return None;
                }
                let free = self.used;
                self.used += 1;
                free
            };
            self.reset_trace(index);
            self.voices[index] = Voice {
                source: event.source,
                connection: event.connection,
                physical: event.physical,
                hid: event.hid,
                base_code: code,
                ..Voice::default()
            };
            self.add_index(index);
            index
        };
        if self.voices[index].hid != event.hid || self.voices[index].base_code != code {
            self.release(index, config, sinks);
            let voice = &mut self.voices[index];
            voice.hid = event.hid;
            voice.base_code = code;
            voice.last_us = 0;
        }
        let voice = &mut self.voices[index];
        voice.seen = self.frame;
        voice.baseline_depth = event.depth();
        voice.baseline_available = event.available;
        voice.snapshot = event.timing == HOST_SNAPSHOT;
        Some(index)
    }

    fn replay(&mut self, event: &Event, config: &Config, modifiers: u8, sinks: &impl Events) {
        if event.kind == DISCONNECT {
            for index in 0..self.used {
                let voice = &self.voices[index];
                if voice.source == event.source && voice.connection == event.connection {
                    self.release(index, config, sinks);
                }
            }
            return;
        }
        if event.kind != SAMPLE {
            return;
        }
        let index = self.find(event).or_else(|| {
            // An ordered snapshot sample proves the route while baselines are unavailable.
            if self.snapshot_routing_deferred && event.timing == HOST_SNAPSHOT {
                self.route(event, config, sinks)
            } else {
                None
            }
        });
        let Some(index) = index else { return };
        let voice = &mut self.voices[index];
        if voice.seen != self.frame || voice.hid != event.hid {
            return;
        }
        if !voice.seeded {
            if event.previous_valid {
                seed_released(&mut voice.attack, config, event.previous_depth());
            }
            voice.seeded = true;
        }

        if event.milli > 1000 || (event.time_us != 0 && voice.last_us > event.time_us) {
            self.invalid += 1;
            self.release(index, config, sinks);
            // Require an observed release instead of reseeding from a later baseline.
            self.voices[index].seeded = true;
            return;
        }
        voice.depth = event.depth();
        let was_down = voice.attack.down;
        observe(
            &mut voice.attack,
            &config.touch,
            event.time_us,
            &Input {
                milli: 0,
                depth: voice.depth,
                available: event.available && config.valid_touch,
                snapshot: event.timing == HOST_SNAPSHOT,
                timestamp_known: true,
                acquired_unchanged: event.previous_valid
                    && voice.depth == event.previous_depth()
                    && event.time_us != 0,
            },
            &mut self.sparse,
            self.traces.as_mut().map(|traces| &mut traces[index]),
        );
        voice.last_us = event.time_us;
        let attacked = !was_down && voice.attack.down;
        if attacked {
            self.link(index, config.note(event.hid, modifiers));
        }
        let voice = &self.voices[index];
        let code = voice.code;
        let down = voice.attack.down;
        if attacked && code != 0 {
            let previous = self.touch;
            self.touch = voice.attack.last;
            self.touch.attacks = previous.attacks + 1;
            self.touch.sparse = previous.sparse + u64::from(self.touch.quality >= SPARSE);
            if let Some(traces) = self.traces.as_ref() {
                sinks.attack(&voice.attack, &traces[index], event, code);
            }
        }
        self.render(code, config.depth_pressure, sinks);
        if !down {
            self.unlink(index);
        }
    }

    fn release(&mut self, index: usize, config: &Config, sinks: &impl Events) {
        let voice = &mut self.voices[index];
        voice.attack = AttackState::default();
        voice.seeded = false;
        let code = voice.code;
        self.render(code, config.depth_pressure, sinks);
        self.unlink(index);
        self.reset_trace(index);
    }

    fn render(&mut self, code: u16, depth_pressure: bool, sinks: &impl Events) {
        if code == 0 {
            return;
        }
        let address = usize::from(code - 1);
        if sinks.defer(address) { return; }
        let mut desired = Note::default();
        let mut index = self.heads[address];
        while index != EMPTY {
            let voice = &self.voices[usize::from(index)];
            if voice.attack.down && voice.attack.velocity != 0 {
                desired.velocity = desired.velocity.max(voice.attack.velocity);
                desired.pressure = desired
                    .pressure
                    .max(super::halljoy_midi_pressure(voice.depth));
            }
            index = voice.next;
        }
        let update = render_note(
            address as u32,
            &self.notes[address],
            &mut desired,
            depth_pressure,
        );
        if update.edge != 0 {
            sinks.emit(update.edge);
        }
        if update.pressure != 0 {
            sinks.emit(update.pressure);
        }
        self.notes[address] = desired;
    }

    fn link(&mut self, index: usize, code: u16) {
        if code != 0 {
            let head = &mut self.heads[usize::from(code - 1)];
            self.voices[index].code = code;
            self.voices[index].next = *head;
            *head = index as u16;
        }
    }

    fn unlink(&mut self, index: usize) {
        let code = self.voices[index].code;
        if code == 0 {
            return;
        }
        let next = self.voices[index].next;
        let head = &mut self.heads[usize::from(code - 1)];
        if usize::from(*head) == index {
            *head = next;
        } else {
            let mut cursor = *head;
            while cursor != EMPTY {
                let previous = &mut self.voices[usize::from(cursor)];
                if usize::from(previous.next) == index {
                    previous.next = next;
                    break;
                }
                cursor = previous.next;
            }
        }
        self.voices[index].code = 0;
        self.voices[index].next = EMPTY;
    }

    fn find(&self, event: &Event) -> Option<usize> {
        for slot in candidates(event.source, event.connection, event.physical) {
            let index = self.lookup[slot];
            match index {
                EMPTY => return None,
                DELETED => continue,
                _ => {
                    let voice = &self.voices[usize::from(index)];
                    if (voice.source, voice.connection, voice.physical)
                        == (event.source, event.connection, event.physical)
                    {
                        return Some(usize::from(index));
                    }
                }
            }
        }
        None
    }

    fn add_index(&mut self, index: usize) {
        let voice = &self.voices[index];
        for slot in candidates(voice.source, voice.connection, voice.physical) {
            if self.lookup[slot] >= EMPTY {
                self.lookup[slot] = index as u16;
                break;
            }
        }
    }

    fn remove_index(&mut self, index: usize) {
        let voice = &self.voices[index];
        for slot in candidates(voice.source, voice.connection, voice.physical) {
            let entry = &mut self.lookup[slot];
            if usize::from(*entry) == index {
                *entry = DELETED;
                break;
            }
            if *entry == EMPTY {
                break;
            }
        }
    }
}

fn candidates(source: u64, connection: u64, physical: u16) -> impl Iterator<Item = usize> {
    let value = source.wrapping_mul(0x9E3779B97F4A7C15)
        ^ connection.wrapping_mul(0xBF58476D1CE4E5B9)
        ^ u64::from(physical).wrapping_mul(0x94D049BB133111EB);
    let start = ((value ^ (value >> 32)) as usize) & (TABLE - 1);
    (0..TABLE).map(move |step| (start + step) & (TABLE - 1))
}

fn seed_released(key: &mut AttackState, config: &Config, depth: f32) {
    let depth = depth * 1000.0;
    if depth <= config.touch.release as f32 {
        key.blocked = false;
        key.previous = depth;
        key.anchor = depth;
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_midi_observed_create() -> *mut Engine {
    let Some(engine) = Engine::create() else {
        return ptr::null_mut();
    };
    // Report failure to the host instead of aborting on allocation failure.
    let engine_ptr = unsafe { alloc(Layout::new::<Engine>()).cast::<Engine>() };
    if !engine_ptr.is_null() {
        // This is a fresh, aligned allocation for a single Engine.
        unsafe { engine_ptr.write(engine) };
    }
    engine_ptr
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_midi_observed_destroy(engine: *mut Engine) {
    if !engine.is_null() {
        // Allocated by halljoy_midi_observed_create with the matching global layout.
        drop(unsafe { Box::from_raw(engine) });
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_midi_observed_enable_diagnostics(engine: *mut Engine) -> bool {
    unsafe { engine.as_mut() }.is_some_and(Engine::enable_diagnostics)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_midi_observed_begin(engine: *mut Engine) {
    if let Some(engine) = unsafe { engine.as_mut() } {
        engine.begin_frame();
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_midi_observed_reset(engine: *mut Engine, sinks: *const Sinks) {
    if let (Some(engine), Some(sinks)) = unsafe { (engine.as_mut(), sinks.as_ref()) } {
        engine.reset(sinks);
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_midi_observed_route(
    engine: *mut Engine,
    event: *const Event,
    config: *const Config,
    sinks: *const Sinks,
) {
    // All non-null arguments are live for the call and the host exclusively owns the engine.
    if let (Some(engine), Some(event), Some(config), Some(sinks)) = unsafe {
        (
            engine.as_mut(),
            event.as_ref(),
            config.as_ref(),
            sinks.as_ref(),
        )
    } {
        engine.route(event, config, sinks);
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_midi_observed_replay(
    engine: *mut Engine,
    event: *const Event,
    config: *const Config,
    modifiers: u8,
    sinks: *const Sinks,
) {
    if let (Some(engine), Some(event), Some(config), Some(sinks)) = unsafe {
        (
            engine.as_mut(),
            event.as_ref(),
            config.as_ref(),
            sinks.as_ref(),
        )
    } {
        engine.replay(event, config, modifiers, sinks);
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_midi_observed_end(
    engine: *mut Engine,
    config: *const Config,
    sinks: *const Sinks,
) {
    if let (Some(engine), Some(config), Some(sinks)) =
        unsafe { (engine.as_mut(), config.as_ref(), sinks.as_ref()) }
    {
        engine.end_frame(config, sinks);
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_midi_observed_view(engine: *const Engine, out: *mut View) {
    if let (Some(engine), Some(out)) = unsafe { (engine.as_ref(), out.as_mut()) } {
        // These arrays are inline and stable until the host destroys the engine.
        *out = View {
            notes: &engine.notes,
            touch: &engine.touch,
            covered: &engine.covered,
            sparse: engine.sparse,
            invalid: engine.invalid,
            capacity_loss: engine.capacity_loss,
        };
    }
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<Event>() == 56 && std::mem::offset_of!(Event, depth) == 48 && std::mem::offset_of!(Event, kind) == 40);
    assert!(std::mem::size_of::<Config>() == 88 && std::mem::offset_of!(Config, keys) == 64);
    assert!(
        std::mem::size_of::<AttackContext>() == 32
            && std::mem::offset_of!(AttackContext, physical) == 24
    );
    assert!(std::mem::size_of::<Sinks>() == 32 && std::mem::size_of::<View>() == 48);
};
