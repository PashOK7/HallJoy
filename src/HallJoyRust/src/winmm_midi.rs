use std::{ffi::c_void, ptr, slice};

const NAME_CAPACITY: usize = 32;
const BAD_DEVICE_ID: u32 = 2;
const INVALID_HANDLE: u32 = 5;

type Handle = *mut c_void;
type PortName = [u16; NAME_CAPACITY];

#[repr(C)]
#[derive(Default)]
struct Caps {
    manufacturer: u16,
    product: u16,
    version: u32,
    name: PortName,
    technology: u16,
    voices: u16,
    notes: u16,
    channels: u16,
    support: u32,
}

const _: () = assert!(size_of::<Caps>() == 84);

#[link(name = "winmm")]
unsafe extern "system" {
    fn midiOutGetNumDevs() -> u32;
    fn midiOutGetDevCapsW(id: usize, caps: *mut Caps, size: u32) -> u32;
    fn midiOutOpen(port: *mut Handle, id: u32, callback: usize, instance: usize, flags: u32)
    -> u32;
    fn midiOutShortMsg(port: Handle, message: u32) -> u32;
    fn midiOutClose(port: Handle) -> u32;
}

fn name(id: u32) -> Option<PortName> {
    let mut caps = Caps::default();
    let result = unsafe { midiOutGetDevCapsW(id as usize, &mut caps, size_of::<Caps>() as u32) };
    (result == 0 && caps.name.contains(&0)).then_some(caps.name)
}

fn find_id(
    selected: &[u16],
    count: u32,
    mut read_name: impl FnMut(u32) -> Option<PortName>,
) -> Option<u32> {
    let mut matched = None;
    for id in 0..count {
        if let Some(name) = read_name(id) {
            let end = name
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(name.len());
            if selected == &name[..end] && matched.replace(id).is_some() {
                return None;
            }
        }
    }
    matched
}

fn open(selected: &[u16]) -> Result<usize, u32> {
    let id = find_id(selected, halljoy_winmm_count_v1(), name).ok_or(BAD_DEVICE_ID)?;
    let mut port = ptr::null_mut();
    let result = unsafe { midiOutOpen(&mut port, id, 0, 0, 0) };
    if result != 0 {
        return Err(result);
    }
    if port.is_null() {
        return Err(INVALID_HANDLE);
    }
    Ok(port as usize)
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_winmm_count_v1() -> u32 {
    unsafe { midiOutGetNumDevs() }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_winmm_name_v1(id: u32, output: &mut PortName) -> bool {
    if let Some(value) = name(id) {
        *output = value;
        return true;
    }
    false
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_winmm_open_v1(
    selected: *const u16,
    length: usize,
    output: &mut usize,
) -> u32 {
    *output = 0;
    if selected.is_null() || !selected.is_aligned() || length == 0 || length >= NAME_CAPACITY {
        return BAD_DEVICE_ID;
    }
    let selected = unsafe { slice::from_raw_parts(selected, length) };
    match open(selected) {
        Ok(port) => {
            *output = port;
            0
        }
        Err(error) => error,
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_winmm_send_v1(port: usize, message: u32) -> u32 {
    unsafe { midiOutShortMsg(port as Handle, message) }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_winmm_close_v1(port: usize) {
    unsafe { midiOutClose(port as Handle) };
}

/// Open only an unambiguous, explicitly chosen output. WinMM numeric indices
/// can change whenever a USB device leaves, so never persist an index.
pub fn devices() -> Vec<String> {
    (0..halljoy_winmm_count_v1()).filter_map(|id| {
        let units = name(id)?;
        let n = units.iter().position(|&v| v == 0)?;
        String::from_utf16(&units[..n]).ok().filter(|s| !s.is_empty() && !s.contains(char::is_control))
    }).collect()
}

pub struct Output(usize);
impl Output {
    pub fn connect(selected: &str) -> Result<Self, u32> {
        let units: Vec<_> = selected.encode_utf16().collect();
        if units.is_empty() || units.len() >= NAME_CAPACITY || units.contains(&0) {
            return Err(BAD_DEVICE_ID);
        }
        open(&units).map(Self)
    }
    pub fn send(&mut self, message: u32) -> bool {
        halljoy_winmm_send_v1(self.0, message) == 0
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        halljoy_winmm_close_v1(self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_selection_rejects_duplicate_and_missing_names() {
        fn wide(value: &str) -> PortName {
            let mut output = [0; NAME_CAPACITY];
            for (slot, unit) in output.iter_mut().zip(value.encode_utf16()) {
                *slot = unit;
            }
            output
        }
        let selected = &[b'A' as u16];
        let ports = [None, Some(wide("B")), Some(wide("A")), Some(wide("A"))];
        assert_eq!(find_id(selected, 3, |id| ports[id as usize]), Some(2));
        assert_eq!(find_id(selected, 4, |id| ports[id as usize]), None);
        assert_eq!(find_id(&[b'a' as u16], 4, |id| ports[id as usize]), None);
    }

    #[test]
    #[ignore = "opens a real local WinMM port without sounding a note"]
    fn real_port_accepts_neutral_message() {
        let count = halljoy_winmm_count_v1();
        assert_ne!(count, 0, "WinMM has no destination on this machine");
        let name = (0..count)
            .filter_map(name)
            .find(|port| {
                let length = port
                    .iter()
                    .position(|&unit| unit == 0)
                    .expect("terminated port name");
                String::from_utf16_lossy(&port[..length]) == "Microsoft GS Wavetable Synth"
            })
            .expect("Microsoft GS Wavetable Synth is unavailable");
        let length = name.iter().position(|&unit| unit == 0).unwrap();
        let port = open(&name[..length]).expect("open the stock WinMM synth");
        let sent = halljoy_winmm_send_v1(port, 0x40b0); // CC64 off, no Note On
        halljoy_winmm_close_v1(port);
        assert_eq!(sent, 0);
    }
}
