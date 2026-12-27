//! Packet codec for native Keychron and Lemokey travel.
//! The transport removes the HID report ID before passing a reply to this codec.

const KEYCHRON_HE: u8 = 0xa9;
const VERSION: u8 = 0x01;
const LEGACY_TRAVEL: u8 = 0x30;
const FAR_TRAVEL: u8 = 0x31;
const FAR_MARKER: u8 = 0x45;
const PACKET_BYTES: usize = 32;
const PAGE_BYTES: usize = PACKET_BYTES - 2;
const MAX_SLOTS: usize = 6 * 22;

pub type Packet = [u8; PACKET_BYTES];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TravelProtocol {
    Far,
    Legacy { version: u8 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Matrix {
    rows: u8,
    columns: u8,
}

impl Matrix {
    pub fn new(rows: u8, columns: u8) -> Option<Self> {
        (rows != 0 && columns != 0).then_some(Self { rows, columns })
    }

    pub fn slots(self) -> usize {
        usize::from(self.rows) * usize::from(self.columns)
    }

    pub fn far_pages(self) -> usize {
        // The firmware also sends a final report when there is no remainder.
        self.slots() / PAGE_BYTES + 1
    }

    pub fn legacy_request(self, slot: usize) -> Option<Packet> {
        if slot >= self.slots() {
            return None;
        }
        let columns = usize::from(self.columns);
        let mut packet = request(LEGACY_TRAVEL);
        packet[2] = (slot / columns) as u8;
        packet[3] = (slot % columns) as u8;
        Some(packet)
    }

    /// Validates a full FAR response before replacing the output. Matrix holes
    /// retain positions for the transport's key map. The final padding is ignored.
    pub fn decode_far(self, pages: &[&[u8]], depths: &mut [f32]) -> bool {
        if pages.len() != self.far_pages()
            || depths.len() != self.slots()
            || pages
                .iter()
                .any(|page| page.len() != PACKET_BYTES || !has_command(page, FAR_TRAVEL))
        {
            return false;
        }
        for (depth, &raw) in depths
            .iter_mut()
            .zip(pages.iter().flat_map(|page| &page[2..]))
        {
            *depth = normalize(raw);
        }
        true
    }
}

const fn request(command: u8) -> Packet {
    let mut packet = [0; PACKET_BYTES];
    packet[0] = KEYCHRON_HE;
    packet[1] = command;
    packet
}

fn has_command(reply: &[u8], command: u8) -> bool {
    reply.starts_with(&[KEYCHRON_HE, command])
}

pub const fn version_request() -> Packet {
    request(VERSION)
}

pub fn decode_version(reply: &[u8]) -> Option<TravelProtocol> {
    if reply.len() < 3 || !has_command(reply, VERSION) {
        return None;
    }
    if reply.last() == Some(&FAR_MARKER) {
        Some(TravelProtocol::Far)
    } else {
        Some(TravelProtocol::Legacy { version: reply[2] })
    }
}

pub const fn far_request() -> Packet {
    request(FAR_TRAVEL)
}

pub fn decode_legacy(reply: &[u8], version: u8) -> Option<f32> {
    legacy_raw(reply, version).map(normalize)
}

fn legacy_raw(reply: &[u8], version: u8) -> Option<u8> {
    if !has_command(reply, LEGACY_TRAVEL) {
        return None;
    }
    let travel_index = if version >= 4 { 6 } else { 3 };
    reply.get(travel_index).copied()
}

// Only these catalogued variants use the reviewed model-specific stock routes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StockProfile {
    Existing,
    K3,
    He8k,
}

fn stock_profile(id: (u16, u16)) -> StockProfile {
    match id {
        (0x3434, 0x0e30..=0x0e32) => StockProfile::K3,
        (0x3434, 0x1010..=0x1012 | 0x1030..=0x1032 | 0x1050 | 0x1060) => StockProfile::He8k,
        _ => StockProfile::Existing,
    }
}

// Transferred by value through the C ABI. A max of zero identifies the
// existing byte decoder, whose framing and response curve are retained.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct StockTravel {
    version: u8,
    floor: u8,
    pub maximum: u16,
}

impl StockTravel {
    pub fn open(
        id: (u16, u16),
        version_reply: &Packet,
        mut exchange: impl FnMut(&Packet) -> Option<Packet>,
    ) -> Option<Self> {
        let TravelProtocol::Legacy { version } = decode_version(version_reply)? else {
            return None;
        };
        let (floor, maximum) = match stock_profile(id) {
            StockProfile::Existing => (0, 0),
            StockProfile::K3 if version == 4 => (5, 174),
            StockProfile::He8k if version == 5 => {
                // Both the depth and axis maximum are expressed in the
                // device's native unit. A valid maximum needs no conversion.
                let axis_maximum = (version_reply[4] & 1 != 0)
                    .then(|| exchange(&request(0x50)))
                    .flatten()
                    .filter(|reply| has_command(reply, 0x50))
                    .map(|reply| u16::from_le_bytes([reply[3], reply[4]]))
                    .filter(|&value| value != 0);
                let maximum = match axis_maximum {
                    Some(value) => value,
                    None => {
                        let info = exchange(&request(0x10))?;
                        if !has_command(&info, 0x10) {
                            return None;
                        }
                        // The Launcher supplies 3.35 mm for these exact models.
                        match info[8] {
                            2 => 335,
                            3 => 3350,
                            _ => return None,
                        }
                    }
                };
                (0, maximum)
            }
            _ => return None,
        };
        Some(Self { version, floor, maximum })
    }

    pub fn sample(self, request: &Packet, reply: &Packet) -> Option<(u8, f32)> {
        if self.maximum == 0 {
            let raw = legacy_raw(reply, self.version)?;
            return Some((u8::from(raw != 0), normalize(raw)));
        }
        // A delayed reply for a different position may have the same opcode.
        if !has_command(reply, LEGACY_TRAVEL) || reply[3..5] != request[2..4] {
            return None;
        }
        let raw = match self.version {
            4 => u16::from(reply[6]),
            5 => u16::from_le_bytes([reply[5], reply[6]]),
            _ => return None,
        };
        let depth = if raw < u16::from(self.floor) {
            0.0
        } else {
            f32::from(raw.min(self.maximum)) / f32::from(self.maximum)
        };
        Some((u8::from(depth > 0.0), depth))
    }
}

/// Open a stock decoder using the version report and a read-only exchange.
/// The packets and output must be live, disjoint storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_keychron_stock_open_v1(
    vid: u16,
    pid: u16,
    version: *const Packet,
    context: *mut std::ffi::c_void,
    exchange: extern "C" fn(*mut std::ffi::c_void, *const Packet, *mut Packet) -> u32,
    output: *mut StockTravel,
) -> u32 {
    let (Some(version), Some(output)) = (unsafe { version.as_ref() }, unsafe { output.as_mut() })
    else {
        return 0;
    };
    let Some(stock) = StockTravel::open((vid, pid), version, |request| {
        let mut reply = [0; PACKET_BYTES];
        (exchange(context, request, &mut reply) != 0).then_some(reply)
    }) else {
        return 0;
    };
    *output = stock;
    1
}

/// Read one requested stock position. A rejected reply writes neither output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_keychron_stock_sample_v1(
    stock: *const StockTravel,
    request: *const Packet,
    reply: *const Packet,
    active: *mut u8,
    depth: *mut f32,
) -> u32 {
    let (Some(stock), Some(request), Some(reply), Some(active), Some(depth)) = (
        unsafe { stock.as_ref() },
        unsafe { request.as_ref() },
        unsafe { reply.as_ref() },
        unsafe { active.as_mut() },
        unsafe { depth.as_mut() },
    ) else {
        return 0;
    };
    let Some((new_active, new_depth)) = stock.sample(request, reply) else {
        return 0;
    };
    *active = new_active;
    *depth = new_depth;
    1
}

// Saturation point shared by FAR and the original byte format.
pub const BYTE_FULL: u16 = 235;

fn normalize(travel: u8) -> f32 {
    if travel < 5 {
        0.0
    } else {
        (f32::from(travel) / f32::from(BYTE_FULL)).min(1.0)
    }
}

/// Writes a read-only FAR or version request into a writable 32-byte packet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_keychron_far_request_v1(travel: u32, output: *mut Packet) -> u32 {
    let Some(output) = (unsafe { output.as_mut() }) else {
        return 0;
    };
    *output = match travel {
        0 => version_request(),
        1 => far_request(),
        _ => return 0,
    };
    1
}

/// Returns 1 for FAR, 2 for legacy, and 0 for an invalid reply.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_keychron_version_v1(
    packet: *const Packet,
    version: *mut u8,
) -> u32 {
    let Some(version) = (unsafe { version.as_mut() }) else {
        return 0;
    };
    match unsafe { packet.as_ref() }.and_then(|packet| decode_version(packet)) {
        None => 0,
        Some(TravelProtocol::Far) => 1,
        Some(TravelProtocol::Legacy { version: raw }) => {
            *version = raw;
            2
        }
    }
}

/// Reads count complete packets and writes slots depths in thousandths.
/// The readable packet array and writable result storage must not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_keychron_far_decode_v1(
    rows: u8,
    columns: u8,
    packets: *const Packet,
    count: u32,
    output: *mut u16,
    slots: u32,
) -> u32 {
    const MAX_PAGES: usize = MAX_SLOTS / PAGE_BYTES + 1;
    let Some(matrix) = Matrix::new(rows, columns) else {
        return 0;
    };
    if packets.is_null()
        || output.is_null()
        || slots as usize != matrix.slots()
        || matrix.slots() > MAX_SLOTS
        || count as usize != matrix.far_pages()
    {
        return 0;
    }

    let packets = unsafe { std::slice::from_raw_parts(packets, count as usize) };
    let mut pages: [&[u8]; MAX_PAGES] = [&[]; MAX_PAGES];
    for (page, packet) in pages.iter_mut().zip(packets) {
        *page = packet;
    }
    let mut depths = [0.0; MAX_SLOTS];
    let depths = &mut depths[..matrix.slots()];
    if !matrix.decode_far(&pages[..packets.len()], depths) {
        return 0;
    }
    let output = unsafe { std::slice::from_raw_parts_mut(output, matrix.slots()) };
    for (milli, depth) in output.iter_mut().zip(depths) {
        *milli = (*depth * 1000.0).round() as u16;
    }
    1
}

/// Reads count complete packets and writes full-resolution depths.
/// The readable packet array and writable result storage must not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_keychron_far_decode_depth_v2(
    rows: u8,
    columns: u8,
    packets: *const Packet,
    count: u32,
    output: *mut f32,
    slots: u32,
) -> u32 {
    const MAX_PAGES: usize = MAX_SLOTS / PAGE_BYTES + 1;
    let Some(matrix) = Matrix::new(rows, columns) else {
        return 0;
    };
    if packets.is_null()
        || output.is_null()
        || slots as usize != matrix.slots()
        || matrix.slots() > MAX_SLOTS
        || count as usize != matrix.far_pages()
    {
        return 0;
    }

    let packets = unsafe { std::slice::from_raw_parts(packets, count as usize) };
    let mut pages: [&[u8]; MAX_PAGES] = [&[]; MAX_PAGES];
    for (page, packet) in pages.iter_mut().zip(packets) {
        *page = packet;
    }
    let depths = unsafe { std::slice::from_raw_parts_mut(output, matrix.slots()) };
    if !matrix.decode_far(&pages[..packets.len()], depths) {
        return 0;
    }
    1
}

/// Lists the due slots for one pass, in row-major order. Each buffer has
/// `slots` entries. Zero HID denotes a hole. All buffers must be disjoint.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_keychron_legacy_schedule_v1(
    slots: u32,
    group: u32,
    hids: *const u16,
    down: *const u8,
    cached: *const u8,
    output: *mut u8,
) -> u32 {
    let slots = slots as usize;
    if slots == 0
        || slots > MAX_SLOTS
        || group as usize > slots / 4
        || hids.is_null()
        || down.is_null()
        || cached.is_null()
        || output.is_null()
    {
        return 0;
    }
    let hids = unsafe { std::slice::from_raw_parts(hids, slots) };
    let down = unsafe { std::slice::from_raw_parts(down, slots) };
    let cached = unsafe { std::slice::from_raw_parts(cached, slots) };
    let output = unsafe { std::slice::from_raw_parts_mut(output, slots) };
    let mut count = 0;
    for (slot, &hid) in hids.iter().enumerate() {
        if hid != 0 && (down[slot] != 0 || cached[slot] != 0 || slot / 4 == group as usize) {
            output[count] = slot as u8;
            count += 1;
        }
    }
    count as u32
}

/// Writes the read-only request for one legacy matrix position.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_keychron_legacy_request_v1(
    rows: u8,
    columns: u8,
    slot: u32,
    output: *mut Packet,
) -> u32 {
    let Some(request) =
        Matrix::new(rows, columns).and_then(|matrix| matrix.legacy_request(slot as usize))
    else {
        return 0;
    };
    let Some(output) = (unsafe { output.as_mut() }) else {
        return 0;
    };
    *output = request;
    1
}

/// Returns the wire value and normalized depth. A rejected reply writes neither.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_keychron_legacy_reply_v1(
    packet: *const Packet,
    version: u8,
    raw: *mut u8,
    milli: *mut u16,
) -> u32 {
    let Some(value) = unsafe { packet.as_ref() }.and_then(|packet| legacy_raw(packet, version))
    else {
        return 0;
    };
    let (Some(raw), Some(milli)) = (unsafe { raw.as_mut() }, unsafe { milli.as_mut() }) else {
        return 0;
    };
    *raw = value;
    *milli = (normalize(value) * 1000.0).round() as u16;
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_keychron_legacy_reply_depth_v2(
    packet: *const Packet, version: u8, raw: *mut u8, depth: *mut f32,
) -> u32 {
    let Some(value) = unsafe { packet.as_ref() }.and_then(|packet| legacy_raw(packet, version)) else { return 0; };
    let (Some(raw), Some(depth)) = (unsafe { raw.as_mut() }, unsafe { depth.as_mut() }) else { return 0; };
    *raw = value;
    *depth = normalize(value);
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_wire_format_and_legacy_index_like_uap() {
        assert_eq!(&version_request()[..3], &[0xa9, 0x01, 0]);
        assert_eq!(&far_request()[..3], &[0xa9, 0x31, 0]);
        assert_eq!(
            decode_version(&[0xa9, 0x01, 4]),
            Some(TravelProtocol::Legacy { version: 4 })
        );
        let mut version = version_request();
        version[2] = 4;
        version[31] = 0x45;
        assert_eq!(decode_version(&version), Some(TravelProtocol::Far));
        assert_eq!(decode_version(&[0xa9, 0x01]), None);
        assert_eq!(decode_version(&[0xa9, 0x31, 4]), None);

        assert!(Matrix::new(0, 19).is_none());
        let matrix = Matrix::new(6, 19).unwrap();
        assert_eq!(
            &matrix.legacy_request(113).unwrap()[..5],
            &[0xa9, 0x30, 5, 18, 0]
        );
        assert!(matrix.legacy_request(114).is_none());
        let mut reply = [0xa9, 0x30, 0, 235, 0, 0, 47];
        assert_eq!(decode_legacy(&reply, 3), Some(1.0));
        assert_eq!(decode_legacy(&reply, 4), Some(0.2));
        reply[6] = 4;
        assert_eq!(decode_legacy(&reply, 4), Some(0.0));
        assert_eq!(decode_legacy(&reply[..6], 4), None);
        reply[1] = 0x31;
        assert_eq!(decode_legacy(&reply, 4), None);
    }

    #[test]
    fn stock_scale_preserves_native_wide_values_and_k3_full_press() {
        let mut version = version_request();
        version[2] = 4;
        let k3 = StockTravel::open((0x3434, 0x0e31), &version, |_| {
            panic!("K3 uses its fixed factory range");
        }).unwrap();
        let command = Matrix::new(6, 16).unwrap().legacy_request(17).unwrap();
        let mut reply = [0; PACKET_BYTES];
        reply[..2].copy_from_slice(&command[..2]);
        reply[3..5].copy_from_slice(&command[2..4]);
        for (raw, expected) in [(0, 0.0), (4, 0.0), (5, 5.0 / 174.0), (173, 173.0 / 174.0), (174, 1.0)] {
            reply[6] = raw;
            assert_eq!(k3.sample(&command, &reply), Some((u8::from(expected > 0.0), expected)));
        }
        reply[3] += 1;
        assert!(k3.sample(&command, &reply).is_none());
        reply[3] -= 1;

        version[2] = 5;
        version[4] = 1;
        let wide = StockTravel::open((0x3434, 0x1060), &version, |request| {
            assert_eq!(request[1], 0x50);
            let mut answer = *request;
            answer[3..5].copy_from_slice(&3700u16.to_le_bytes());
            Some(answer)
        }).unwrap();
        for raw in [0u16, 1, 255, 256, 2001, 3700] {
            reply[5..7].copy_from_slice(&raw.to_le_bytes());
            assert_eq!(wide.sample(&command, &reply), Some((u8::from(raw != 0), f32::from(raw) / 3700.0)));
        }
        version[4] = 0;
        for (unit, maximum) in [(2, 335), (3, 3350)] {
            let fallback = StockTravel::open((0x3434, 0x1010), &version, |request| {
                assert_eq!(request[1], 0x10);
                let mut answer = *request;
                answer[8] = unit;
                Some(answer)
            }).unwrap();
            assert_eq!(fallback.maximum, maximum);
        }
        assert!(StockTravel::open((0x3434, 0x1010), &version, |_| None).is_none());
        assert!(StockTravel::open((0x3434, 0x0e31), &version, |_| None).is_none());
    }

    #[test]
    fn far_decodes_all_current_catalog_matrix_shapes() {
        // Independently model the firmware's emit-on-full loop and final flush.
        for (rows, cols) in [
            (5, 14),
            (5, 15),
            (6, 15),
            (6, 16),
            (6, 17),
            (6, 18),
            (6, 19),
            (6, 20),
            (6, 21),
            (6, 22),
        ] {
            let matrix = Matrix::new(rows, cols).unwrap();
            let raw: Vec<_> = (0..matrix.slots()).map(|slot| (slot * 19) as u8).collect();
            let mut reports = Vec::new();
            let mut report = [0; 32];
            report[..2].copy_from_slice(&[0xa9, 0x31]);
            let mut index = 2;
            for &value in &raw {
                report[index] = value;
                index += 1;
                if index == report.len() {
                    reports.push(report);
                    report[2..].fill(0);
                    index = 2;
                }
            }
            reports.push(report);
            let pages = reports
                .iter()
                .map(|report| report.as_slice())
                .collect::<Vec<_>>();
            let mut depths = vec![-1.0; raw.len()];
            assert!(matrix.decode_far(&pages, &mut depths));
            for (&actual, &travel) in depths.iter().zip(&raw) {
                let expected = if travel < 5 {
                    0.0
                } else {
                    f32::from(travel.min(235)) / 235.0
                };
                assert_eq!(actual, expected);
            }
            assert!(!matrix.decode_far(&pages[..pages.len() - 1], &mut depths));
        }
    }

    #[test]
    fn far_releases_and_rejects_partial_updates() {
        let matrix = Matrix::new(6, 15).unwrap();
        let mut down = far_request();
        down[2] = 235;
        down[31] = 47;
        let idle = far_request();
        let mut depths = [0.0; 90];
        assert!(matrix.decode_far(&[&down, &down, &idle, &idle], &mut depths));
        assert_eq!(
            [depths[0], depths[29], depths[30], depths[59]],
            [1.0, 0.2, 1.0, 0.2]
        );
        let before = depths;
        assert!(!matrix.decode_far(&[&idle, &idle, &idle[..31], &idle], &mut depths));
        assert!(!matrix.decode_far(&[&idle, &idle, &version_request(), &idle], &mut depths));
        assert_eq!(depths, before);
        assert!(matrix.decode_far(&[idle.as_slice(); 4], &mut depths));
        assert_eq!(depths, [0.0; 90]);
    }

    #[test]
    fn legacy_schedule_keeps_cached_below_threshold_and_sweeps_holes_safely() {
        let hids = [1, 0, 3, 4, 5, 6, 7, 8, 9];
        let down = [0, 1, 0, 0, 0, 0, 0, 0, 1];
        let cached = [0, 0, 0, 0, 0, 0, 4, 0, 0];
        let mut output = [0; 9];
        for (group, expect) in [
            (0, &[0, 2, 3, 6, 8][..]),
            (1, &[4, 5, 6, 7, 8]),
            (2, &[6, 8]),
        ] {
            let count = unsafe {
                halljoy_keychron_legacy_schedule_v1(
                    9,
                    group,
                    hids.as_ptr(),
                    down.as_ptr(),
                    cached.as_ptr(),
                    output.as_mut_ptr(),
                )
            };
            assert_eq!(&output[..count as usize], expect);
        }
    }
}
