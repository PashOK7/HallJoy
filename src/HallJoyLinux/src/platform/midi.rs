//! Output-only ALSA sequencer client. No ALSA dependency until MIDI is enabled.
use halljoy_mapping::{
    Depths,
    midi_desktop::{
        CLEANUP_CAPACITY, Delivery, MAX_PRESSURE_BATCH, MAX_QUEUE_AGE_MS, Meter, OutputLedger,
        Player, Settings, same_pressure,
    },
};
use std::{
    ffi::c_void,
    io, ptr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Instant,
};

#[repr(C)]
#[derive(Default)]
struct Event {
    kind: u8,
    flags: u8,
    tag: u8,
    queue: u8,
    time: [u32; 2],
    source: [u8; 2],
    destination: [u8; 2],
    data: [u8; 12],
}
const _: () = assert!(size_of::<Event>() == 28);
impl Event {
    fn from_message(port: u8, word: u32) -> Self {
        let [status, key, value, _] = word.to_le_bytes();
        let mut ev = Self {
            kind: match status & 0xf0 {
                0x90 => 6,
                0x80 => 7,
                0xa0 => 8,
                0xb0 => 10,
                _ => unreachable!(),
            },
            queue: 253,
            source: [0, port],
            destination: [254, 0],
            ..Default::default()
        };
        ev.data[0] = status & 15;
        if ev.kind == 10 {
            ev.data[4..8].copy_from_slice(&u32::from(key).to_ne_bytes());
            ev.data[8..].copy_from_slice(&i32::from(value).to_ne_bytes());
        } else {
            ev.data[1] = key;
            ev.data[2] = value;
        }
        ev
    }
}

struct Library(*mut c_void);
impl Drop for Library {
    fn drop(&mut self) {
        unsafe {
            libc::dlclose(self.0);
        }
    }
}
type Handle = *mut c_void;
type Close = unsafe extern "C" fn(Handle) -> i32;
struct Port {
    _lib: Library,
    seq: Handle,
    port: u8,
    send: unsafe extern "C" fn(Handle, *mut Event) -> i32,
    close: Close,
}
impl Drop for Port {
    fn drop(&mut self) {
        unsafe {
            (self.close)(self.seq);
        }
    }
}
impl Port {
    fn open() -> Option<Self> {
        // ALSA's public seq.h / seqmid.h C ABI. Library outlives every symbol and
        // the sequencer handle never crosses the output thread boundary.
        unsafe {
            let raw = libc::dlopen(
                c"libasound.so.2".as_ptr(),
                libc::RTLD_NOW | libc::RTLD_LOCAL,
            );
            if raw.is_null() {
                return None;
            }
            let lib = Library(raw);
            macro_rules! function {
                ($name:expr,$ty:ty) => {{
                    let symbol = libc::dlsym(lib.0, $name.as_ptr());
                    if symbol.is_null() {
                        return None;
                    }
                    std::mem::transmute::<Handle, $ty>(symbol)
                }};
            }
            let open = function!(
                c"snd_seq_open",
                unsafe extern "C" fn(*mut Handle, *const i8, i32, i32) -> i32
            );
            let name = function!(
                c"snd_seq_set_client_name",
                unsafe extern "C" fn(Handle, *const i8) -> i32
            );
            let create = function!(
                c"snd_seq_create_simple_port",
                unsafe extern "C" fn(Handle, *const i8, u32, u32) -> i32
            );
            let send = function!(
                c"snd_seq_event_output_direct",
                unsafe extern "C" fn(Handle, *mut Event) -> i32
            );
            let close = function!(c"snd_seq_close", Close);
            let mut seq = ptr::null_mut();
            if open(&mut seq, c"default".as_ptr(), 1, 1) < 0 {
                return None;
            }
            let mut result = Self {
                _lib: lib,
                seq,
                port: 0,
                send,
                close,
            };
            if name(seq, c"HallJoy".as_ptr()) < 0 {
                return None;
            }
            result.port =
                u8::try_from(create(seq, c"HallJoy".as_ptr(), 1 | 32, 2 | (1 << 20))).ok()?;
            Some(result)
        }
    }
    fn send(&mut self, msg: u32) -> bool {
        let mut ev = Event::from_message(self.port, msg);
        for _ in 0..4 {
            let rc = unsafe { (self.send)(self.seq, &mut ev) };
            if rc >= 0 {
                return true;
            }
            if rc != -libc::EAGAIN && rc != -libc::EINTR {
                return false;
            }
            thread::sleep(std::time::Duration::from_millis(1));
        }
        false
    }
}

#[derive(Clone, Copy)]
struct Queued {
    epoch: u64,
    tick: Instant,
    message: u32,
}

#[derive(Default)]
struct Output {
    epoch: AtomicU64,
    overflows: AtomicU64,
    status: AtomicU8,
    delivery: Mutex<Delivery>,
}

impl Output {
    fn meter(&self) -> std::sync::MutexGuard<'_, Delivery> {
        self.delivery.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn send(&self, message: u32, write: &mut dyn FnMut(u32) -> bool) -> bool {
        // Never hold the statistics lock across an ALSA call.
        if write(message) {
            self.meter().accepted(message);
            true
        } else {
            self.meter().stats.errors += 1;
            false
        }
    }

    fn drain(&self, rx: mpsc::Receiver<Queued>, mut write: impl FnMut(u32) -> bool) {
        let mut ledger = OutputLedger::default();
        let mut epoch = 0;
        let mut pending = None;
        let cleanup = |ledger: &mut OutputLedger, send: &mut dyn FnMut(u32) -> bool| {
            let mut messages = [0; CLEANUP_CAPACITY];
            let count = ledger.clear(&mut messages);
            // Attempt every release even if one of the messages fails.
            let mut ok = true;
            for &msg in &messages[..count] {
                ok &= self.send(msg, send);
            }
            ok
        };
        while let Some(mut item) = pending.take().or_else(|| rx.recv().ok()) {
            let current = self.epoch.load(Ordering::Acquire);
            if current != epoch {
                if !cleanup(&mut ledger, &mut write) {
                    break;
                }
                epoch = current;
            }
            if item.epoch != epoch || item.message == 0 {
                continue;
            }
            let mut merged = 0;
            if item.message & 0xf0 == 0xa0 {
                for _ in 1..MAX_PRESSURE_BATCH {
                    let Ok(next) = rx.try_recv() else {
                        break;
                    };
                    if next.epoch != epoch || !same_pressure(item.message, next.message) {
                        pending = Some(next);
                        break;
                    }
                    item.message = next.message;
                    merged += 1;
                }
            }
            let age = item.tick.elapsed().as_millis() as u64;
            {
                let mut delivery = self.meter();
                delivery.stats.merged += merged;
                delivery.stats.peak_ms = delivery.stats.peak_ms.max(age);
            }
            if age >= MAX_QUEUE_AGE_MS {
                if self
                    .epoch
                    .compare_exchange(epoch, epoch + 1, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
                {
                    self.meter().stats.expired += 1;
                }
                if !cleanup(&mut ledger, &mut write) {
                    break;
                }
                continue;
            }
            if self.epoch.load(Ordering::Acquire) != epoch || !ledger.prepare(item.message) {
                continue;
            }
            if !self.send(item.message, &mut write) {
                break;
            }
            ledger.complete(item.message);
        }
        cleanup(&mut ledger, &mut write);
        self.meter().disconnected();
        self.status.store(2, Ordering::Release);
    }
}

pub(super) struct Session {
    player: Player,
    start: Instant,
    output: Option<mpsc::SyncSender<Queued>>,
    worker: Option<thread::JoinHandle<()>>,
    state: Arc<Output>,
    has_input: bool,
}
impl Session {
    pub(super) fn open(settings: Settings) -> io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel(4096);
        let state = Arc::new(Output::default());
        let writer = Arc::clone(&state);
        let worker = thread::Builder::new()
            .name("halljoy-midi".into())
            .spawn(move || {
                let Some(mut port) = Port::open() else {
                    writer.status.store(2, Ordering::Release);
                    return;
                };
                writer.status.store(1, Ordering::Release);
                writer.drain(rx, |msg| port.send(msg));
            })?;
        Ok(Self {
            player: Player::new(settings),
            start: Instant::now(),
            output: Some(tx),
            worker: Some(worker),
            state,
            has_input: false,
        })
    }

    pub(super) fn sample(&mut self, depths: Option<&Depths>) {
        let tick = Instant::now();
        let now = tick.duration_since(self.start).as_micros() as u64;
        if depths.is_none() {
            if self.has_input {
                self.has_input = false;
                self.player.frame(None, now, |_| {});
                // Skip queued attacks on pause, unplug or profile replacement.
                // The worker releases exactly the notes and pedals it owns.
                let epoch = self.state.epoch.fetch_add(1, Ordering::AcqRel) + 1;
                if let Some(tx) = &self.output {
                    let _ = tx.try_send(Queued {
                        epoch,
                        tick,
                        message: 0,
                    });
                }
            }
            return;
        }
        self.has_input = true;
        let epoch = self.state.epoch.load(Ordering::Acquire);
        let mut overflow = false;
        self.player.frame(depths, now, |message| {
            if overflow {
                return;
            }
            if let Some(tx) = &self.output {
                match tx.try_send(Queued {
                    epoch,
                    tick,
                    message,
                }) {
                    Ok(()) => {}
                    Err(mpsc::TrySendError::Disconnected(_)) => self.output = None,
                    Err(mpsc::TrySendError::Full(_)) => {
                        overflow = true;
                        let next = self.state.epoch.fetch_add(1, Ordering::AcqRel) + 1;
                        let _ = tx.try_send(Queued {
                            epoch: next,
                            tick,
                            message: 0,
                        });
                        self.state.overflows.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        });
    }
    pub(super) fn connected(&self) -> bool {
        self.state.status.load(Ordering::Acquire) == 1
    }
    pub(super) fn snapshot(&self) -> (Meter, u8) {
        let mut meter = self.player.snapshot(&self.state.meter());
        meter.output.overflows = self.state.overflows.load(Ordering::Relaxed);
        (meter, self.state.status.load(Ordering::Acquire))
    }
    pub(super) fn replace(&mut self, player: Player) {
        self.sample(None);
        self.player = player;
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.state.epoch.fetch_add(1, Ordering::AcqRel);
        self.output.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn alsa_note_pressure_and_sustain() {
        let note = Event::from_message(4, 0x7f3c9f);
        assert_eq!(
            (note.kind, note.source, note.destination, note.queue),
            (6, [0, 4], [254, 0], 253)
        );
        assert_eq!(note.data[..3], [15, 60, 127]);
        assert_eq!(Event::from_message(0, 0x003c80).kind, 7);
        assert_eq!(Event::from_message(0, 0x103ca1).kind, 8);
        let cc = Event::from_message(0, 0x7f40b2);
        assert_eq!(cc.data[0], 2);
        assert_eq!(cc.data[4..8], 64u32.to_ne_bytes());
        assert_eq!(cc.data[8..], 127i32.to_ne_bytes());
    }

    fn queued(messages: &[u32]) -> mpsc::Receiver<Queued> {
        let (tx, rx) = mpsc::channel();
        for &message in messages {
            tx.send(Queued {
                message,
                epoch: 0,
                tick: Instant::now(),
            })
            .unwrap();
        }
        rx
    }

    #[test]
    fn sent_notes_and_pressure_merge_preserve_other_notes_and_releases() {
        let state = Output::default();
        let mut sent = vec![];
        state.drain(
            queued(&[
                0x403c90, 0x103ca0, 0x203ca0, 0x603c91, 0x303ca0, 0x3c80, 0x3c81,
            ]),
            |m| {
                sent.push(m);
                true
            },
        );
        assert_eq!(
            &sent[..6],
            &[0x403c90, 0x203ca0, 0x603c91, 0x303ca0, 0x3c80, 0x3c81]
        );
        let d = state.meter();
        assert_eq!(d.stats.active, 0);
        assert_eq!(d.stats.merged, 1);
        assert_eq!(d.stats.messages, sent.len() as u64);
        assert_eq!(d.stats.last_sent, (96 << 12) + 189);
    }

    #[test]
    fn reset_releases_notes_and_pedal_and_discards_queued_attack() {
        let state = Output::default();
        let mut sent = vec![];
        state.drain(queued(&[0x7f40b2, 0x603c92, 0x643d92]), |m| {
            sent.push(m);
            if m == 0x603c92 {
                state.epoch.store(1, Ordering::Release);
            }
            true
        });
        assert_eq!(sent, [0x7f40b2, 0x603c92, 0x3c82, 0x40b2]);
        assert_eq!(state.meter().stats.active, 0);
    }

    #[test]
    fn failed_attack_is_cleaned_but_not_counted_as_sent() {
        let state = Output::default();
        let mut sent = vec![];
        state.drain(queued(&[0x403c90]), |m| {
            sent.push(m);
            m != 0x403c90
        });
        assert_eq!(sent, [0x403c90, 0x3c80, 0x40b0]);
        let d = state.meter();
        assert_eq!(
            (d.stats.last_sent, d.stats.errors, d.stats.messages),
            (0, 1, 2)
        );
    }

    #[test]
    fn expired_queue_skips_stale_attacks_and_accepts_a_new_epoch() {
        let state = Output::default();
        let (tx, rx) = mpsc::channel();
        let now = Instant::now();
        for (epoch, tick, message) in [
            (
                0,
                now - std::time::Duration::from_millis(MAX_QUEUE_AGE_MS),
                0x703c90,
            ),
            (0, now, 0x703d90),
            (1, now, 0x703e90),
        ] {
            tx.send(Queued {
                epoch,
                tick,
                message,
            })
            .unwrap();
        }
        drop(tx);
        let mut sent = vec![];
        state.drain(rx, |m| {
            sent.push(m);
            true
        });
        assert_eq!(sent, [0x703e90, 0x3e80, 0x40b0]);
        assert_eq!(state.meter().stats.expired, 1);
    }
}
