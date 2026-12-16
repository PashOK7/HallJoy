use std::collections::VecDeque;
use std::ffi::{CStr, c_char, c_void};
use std::io::{self, Write};
use std::slice;

const HISTORY_LINES: usize = 512;
const STATE_LINES: usize = 512;
const TRACE_LINES: usize = 4000;
const LINE_BYTES: usize = 1024;
const RESEARCH: &[u8] = b" redsquare.research ";

const CONTINUOUS: u32 = 1 << 0;
const INCIDENT: u32 = 1 << 1;
const PREVIOUS_CONTINUOUS: u32 = 1 << 2;
const PREVIOUS_INCIDENT: u32 = 1 << 3;
const REQUESTED: u32 = 1 << 4;
const FAILURE: u32 = 1 << 5;

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_support_plan_v1(flags: u32, ticks: u32) -> u32 {
    const TRIGGER: u32 = 1 << 0;
    const SHOULD_WRITE: u32 = 1 << 1;
    const MIRROR: u32 = 1 << 2;
    const PERIODIC: u32 = 1 << 3;
    let has = |flag| flags & flag != 0;
    let trigger = has(REQUESTED | FAILURE)
        || (has(CONTINUOUS) && !has(PREVIOUS_CONTINUOUS))
        || (has(INCIDENT) && !has(PREVIOUS_INCIDENT));
    (if trigger { TRIGGER } else { 0 })
        | (if flags != 0 { SHOULD_WRITE } else { 0 })
        | (if has(CONTINUOUS | PREVIOUS_CONTINUOUS) {
            MIRROR
        } else {
            0
        })
        | (if ticks.is_multiple_of(30) {
            PERIODIC
        } else {
            0
        })
}

fn contains(bytes: &[u8], part: &[u8]) -> bool {
    bytes.windows(part.len()).any(|window| window == part)
}

fn state_line(line: &[u8]) -> bool {
    const PREFIXES: [&[u8]; 8] = [
        b"hid.candidate ",
        b"inventory.complete ",
        b"snapshot.begin ",
        b"snapshot.end ",
        b"diagnostics.coverage ",
        b"uap seq=",
        b"input.config seq=",
        b"native seq=",
    ];
    line.iter().position(|&c| c == b' ').is_some_and(|space| {
        PREFIXES
            .iter()
            .any(|prefix| line[space + 1..].starts_with(prefix))
    })
}

struct Line {
    data: [u8; LINE_BYTES],
    len: usize,
}

impl Line {
    fn new(line: &[u8]) -> Self {
        let mut data = [0; LINE_BYTES];
        data[..line.len()].copy_from_slice(line);
        Self {
            data,
            len: line.len(),
        }
    }

    fn bytes(&self) -> &[u8] {
        &self.data[..self.len]
    }
}

#[derive(Default)]
pub struct History {
    order: u64,
    events: VecDeque<(u64, Line)>,
    states: VecDeque<(u64, Line)>,
    trace: VecDeque<Line>,
}

fn push_bounded<T>(window: &mut VecDeque<T>, value: T, limit: usize) -> bool {
    if window.len() == limit {
        window.pop_front();
    } else if window.try_reserve(1).is_err() {
        return false;
    }
    window.push_back(value);
    true
}

impl History {
    pub fn push(&mut self, line: &[u8]) -> bool {
        if line.len() >= LINE_BYTES {
            return false;
        }
        let stored = Line::new(line);
        if contains(line, b" trace.") {
            return push_bounded(&mut self.trace, stored, TRACE_LINES);
        }
        self.order += 1;
        if state_line(line) {
            push_bounded(&mut self.states, (self.order, stored), STATE_LINES)
        } else {
            push_bounded(&mut self.events, (self.order, stored), HISTORY_LINES)
        }
    }

    pub fn emit(&self, mut write: impl FnMut(&[u8]) -> bool) -> bool {
        let mut events = self.events.iter().peekable();
        let mut states = self.states.iter().peekable();
        loop {
            let from_events = match (events.peek(), states.peek()) {
                (Some(e), Some(s)) => e.0 < s.0,
                (None, None) => break,
                (event, _) => event.is_some(),
            };
            let next = if from_events {
                events.next()
            } else {
                states.next()
            };
            if let Some((_, line)) = next {
                let bytes = line.bytes();
                // Scoped research lines already precede these windows.
                if !contains(bytes, RESEARCH) && !write(bytes) {
                    return false;
                }
            }
        }
        self.trace.iter().all(|line| write(line.bytes()))
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_support_history_new_v1() -> *mut History {
    Box::into_raw(Box::new(History::default()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_support_history_free_v1(history: *mut History) {
    drop(unsafe { Box::from_raw(history) });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_support_history_push_v1(
    history: &mut History,
    line: *const c_char,
) -> u32 {
    u32::from(history.push(unsafe { CStr::from_ptr(line) }.to_bytes()))
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_support_history_emit_v1(
    history: &History,
    context: *mut c_void,
    write: extern "C" fn(*mut c_void, *const u8, usize) -> u32,
) -> u32 {
    u32::from(history.emit(|line| write(context, line.as_ptr(), line.len()) != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_support_sanitize_name_v1(
    name: *const u16,
    length: usize,
    output: *mut u8,
    capacity: usize,
) {
    let source = unsafe { slice::from_raw_parts(name, length) };
    let target = unsafe { slice::from_raw_parts_mut(output, capacity) };
    let Some((end, body)) = target.split_last_mut() else {
        return;
    };
    *end = 0;
    let cleaned = source
        .iter()
        .copied()
        .take_while(|&c| c != 0)
        .take(48)
        .map(|c| match c {
            0..=0x1f | 0x7f | 0x22 | 0x5c => u16::from(b'_'),
            c => c,
        });
    let mut buffer = io::Cursor::new(body);
    for ch in char::decode_utf16(cleaned) {
        let ch = ch.unwrap_or(char::REPLACEMENT_CHARACTER);
        if buffer
            .write_all(ch.encode_utf8(&mut [0; 4]).as_bytes())
            .is_err()
        {
            target[0] = 0;
            return;
        }
    }
    let bytes = buffer.position() as usize;
    target[bytes] = 0;
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_support_event_v1(
    category: *const c_char,
    value: u64,
    detail: u64,
    kind: u32,
    output: *mut u8,
    capacity: usize,
) {
    let category = unsafe { CStr::from_ptr(category) }.to_bytes();
    let buffer = unsafe { slice::from_raw_parts_mut(output, capacity) };
    let Some((end, body)) = buffer.split_last_mut() else {
        return;
    };
    *end = 0;
    let (name, error) = match kind {
        1 => ("data", 0),
        2 => ("win32", detail),
        3 => ("protocol", detail),
        _ => ("none", 0),
    };
    let mut writer = io::Cursor::new(body);
    if writer.write_all(category).is_ok() {
        let _ = write!(
            writer,
            " value={value} error={error} detail={detail} detail_kind={name}"
        );
    }
    let bytes = writer.position() as usize;
    buffer[bytes] = 0;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn report_policy_keeps_final_mirror_and_never_opens_for_idle_ticks() {
        assert_eq!(halljoy_support_plan_v1(0, 0), 8);
        assert_eq!(halljoy_support_plan_v1(REQUESTED, 1), 3);
        assert_eq!(halljoy_support_plan_v1(FAILURE, 1), 3);
        assert_eq!(halljoy_support_plan_v1(PREVIOUS_CONTINUOUS, 1), 6);
        assert_eq!(halljoy_support_plan_v1(INCIDENT, 1), 3);
        assert_eq!(halljoy_support_plan_v1(PREVIOUS_INCIDENT, 1), 2);
    }

    #[test]
    fn bounded_windows_merge_order_skip_scoped_research_and_keep_trace() {
        let mut history = History::default();
        for index in 0..513 {
            assert!(history.push(format!("uptime_ms={index} ordinary {index}").as_bytes()));
            assert!(history.push(format!("uptime_ms={index} native seq={index}").as_bytes()));
        }
        assert!(history.push(b"uptime_ms=520 redsquare.research sample"));
        assert!(history.push(b"uptime_ms=521 trace.release"));
        let mut result = Vec::new();
        assert!(history.emit(|line| {
            result.push(line.to_vec());
            true
        }));
        assert_eq!(result.len(), 1024);
        assert_eq!(result[0], b"uptime_ms=1 native seq=1");
        assert_eq!(result[1], b"uptime_ms=2 ordinary 2");
        assert_eq!(result.last().unwrap(), b"uptime_ms=521 trace.release");
        assert!(!history.emit(|_| false));
    }

    #[test]
    fn inventory_constrains_firmware_label_and_preserves_utf8() {
        let name = "Клава\t\"\\\r?".encode_utf16().collect::<Vec<_>>();
        let mut out = [0; 160];
        unsafe {
            halljoy_support_sanitize_name_v1(
                name.as_ptr(),
                name.len(),
                out.as_mut_ptr(),
                out.len(),
            );
        }
        let result = CStr::from_bytes_until_nul(&out).unwrap();
        assert_eq!(result.to_str().unwrap(), "Клава____?");
    }
}
