#[path = "rongyuan_reconcile.rs"]
mod reconcile;
#[path = "rongyuan_radio.rs"]
pub mod radio;
#[path = "rongyuan_assignments.rs"]
pub mod assignments;

const REPORT_SIZE: usize = 65;
pub type Report = [u8; REPORT_SIZE];

type WiredIdentity = (u32, u32, u32);
pub(crate) const AKKO_TMR_ID: WiredIdentity = (3800, 0x38ee, 1);
pub const TAC75_RY_PRESET: &str = "Akko TAC75 HE RongYuan ANSI";
#[cfg(any(feature = "portable-hid-catalog", test))]
pub(crate) const TAC75_RY_ID: WiredIdentity = (2782, 0x3151, 0x502d);
pub const AKKO_TMR_PRESET: &str = "Akko 5075 V5 TMR ANSI";

pub const MX82_USB: (u16, u16) = (0x046a, 0x012d);
pub const MX82_ANSI: &str = "CHERRY MX 8.2 Pro TMR Wireless ANSI";
pub const MX82_ISO: &str = "CHERRY MX 8.2 Pro TMR Wireless ISO-DE";

pub fn trace_wired(id: (u16, u16)) -> bool {
    matches!(id, (0x38ee, 1) | (0x3151, 0x502d) | MX82_USB)
}

pub(crate) fn is_mx82(id: WiredIdentity) -> bool {
    matches!(id, (2494 | 3098, 0x046a, 0x012d))
}

// MagCrate Common87 and Common88_de share 17 columns of six channels.
// v321 uses board straps, not the USB product string or active remaps,
// to distinguish ANSI and DE. Keep both holes in the shared scan order.
#[cfg(any(feature = "portable-hid-catalog", test))]
const fn mx82(iso: bool) -> WiredProfile {
    let columns = [
        [41, 53, 43, 57, 225, 224],
        [0, 30, 20, 4, if iso { 100 } else { 0 }, 227],
        [58, 31, 26, 22, 29, 226],
        [59, 32, 8, 7, 27, 0],
        [60, 33, 21, 9, 6, 0],
        [61, 34, 23, 10, 25, 0],
        [62, 35, 28, 11, 5, 44],
        [63, 36, 24, 13, 17, 0],
        [64, 37, 12, 14, 16, 0],
        [65, 38, 18, 15, 54, 0],
        [66, 39, 19, 51, 55, 230],
        [67, 45, 47, 52, 56, 0x409],
        [68, 46, 48, if iso { 50 } else { 0 }, 229, 101],
        [69, 42, if iso { 0 } else { 49 }, 40, 0, 228],
        [70, 73, 76, 0, 0, 80],
        [71, 74, 77, 0, 82, 81],
        [72, 75, 78, 0, 0, 79],
    ];
    let mut keys = [0; 128];
    let mut i = 0;
    while i < columns.len() * 6 {
        keys[i] = columns[i / 6][i % 6];
        i += 1;
    }
    WiredProfile {
        board: if iso { 3098 } else { 2494 },
        vendor: MX82_USB.0 as u32,
        product: MX82_USB.1 as u32,
        // The MagCrate travel monitor divides by maxCalibrationTravel (3 mm).
        range_um: 3000,
        precision_enum: false,
        layout: Some(if iso { MX82_ISO } else { MX82_ANSI }),
        keys,
    }
}

#[cfg(any(feature = "portable-hid-catalog", test))]
static CHERRY_ANSI: WiredProfile = mx82(false);
#[cfg(any(feature = "portable-hid-catalog", test))]
static CHERRY_DE: WiredProfile = mx82(true);

// Ry5088 J8. Common82_SG9000 has 82 physical switches including Fn.
// The encoder, layer functions and empty positions are not depth channels.
#[cfg(any(feature = "portable-hid-catalog", test))]
static AKKO_TMR: WiredProfile = WiredProfile {
    board: AKKO_TMR_ID.0,
    vendor: AKKO_TMR_ID.1,
    product: AKKO_TMR_ID.2,
    range_um: 3400,
    precision_enum: false,
    layout: Some(AKKO_TMR_PRESET),
    keys: {
        let mut keys = [0; 128];
        let columns = [
            [41, 53, 43, 57, 225, 224],
            [58, 30, 20, 4, 0, 227],
            [59, 31, 26, 22, 29, 226],
            [60, 32, 8, 7, 27, 0],
            [61, 33, 21, 9, 6, 0],
            [62, 34, 23, 10, 25, 0],
            [63, 35, 28, 11, 5, 44],
            [64, 36, 24, 13, 17, 0],
            [65, 37, 12, 14, 16, 0],
            [66, 38, 18, 15, 54, 230],
            [67, 39, 19, 51, 55, 0x409],
            [68, 45, 47, 52, 56, 228],
            [69, 46, 48, 0, 229, 80],
            [76, 42, 49, 40, 82, 81],
            [0, 74, 75, 78, 77, 79],
        ];
        let mut i = 0;
        while i < columns.len() * 6 {
            keys[i] = columns[i / 6][i % 6];
            i += 1;
        }
        keys
    },
};

#[cfg(any(feature = "portable-hid-catalog", test))]
pub struct WiredProfile {
    pub board: u32,
    pub vendor: u32,
    pub product: u32,
    pub range_um: u32,
    pub precision_enum: bool,
    pub layout: Option<&'static str>,
    pub keys: [u16; 128],
}

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/rongyuan_wired_catalog.rs"));

// MonsGeek legacy wireless catalog (20518). F4a and kMa match the 61
// switches of the reviewed 2785 profile, including Fn at slot 71. Use the
// paired identities only on this radio, leaving wired USB admission unchanged.
#[cfg(feature = "portable-hid-catalog")]
pub(crate) fn fun60_radio(board: u32) -> Option<&'static WiredProfile> {
    const fn model(board: u32, product: u32) -> WiredProfile {
        let mut i = 0;
        while MODELS[i].board != 2785 { i += 1; }
        let base = &MODELS[i];
        assert!(base.vendor == 0x3151 && base.product == 0x5030 && base.keys[71] == 0x409);
        WiredProfile { board, product, ..*base }
    }
    static PRO_ARGB: WiredProfile = model(2463, 0x5030);
    static PRO_B: WiredProfile = model(2600, 0x502f);
    match board {
        2463 => Some(&PRO_ARGB),
        2600 => Some(&PRO_B),
        2785 => wired_profile(2785, 0x3151, 0x5030),
        _ => None,
    }
}

// Akko Common83_SG9015. The shared firmware matrix also carries two
// ISO placeholders. Preserve its slot numbering and the frozen ABI catalog.
#[cfg(any(feature = "portable-hid-catalog", test))]
static TAC75_RY: WiredProfile = {
    let mut i = 0;
    while MODELS[i].board != TAC75_RY_ID.0 { i += 1; }
    let base = &MODELS[i];
    assert!(base.vendor == TAC75_RY_ID.1 && base.product == TAC75_RY_ID.2);
    let mut keys = base.keys;
    assert!(keys[10] == 100 && keys[75] == 50);
    keys[10] = 0;
    keys[75] = 0;
    WiredProfile { keys, layout: Some(TAC75_RY_PRESET), ..*base }
};

fn profile_index(id: WiredIdentity) -> Option<usize> {
    INDEX
        .binary_search_by_key(&id, |(wire_id, _)| *wire_id)
        .ok()
        .map(|found| INDEX[found].1)
}

#[cfg(any(feature = "portable-hid-catalog", test))]
pub fn wired_profile(board: u32, vendor: u32, product: u32) -> Option<&'static WiredProfile> {
    // Native additions have no index in the frozen C++ ABI table.
    if is_mx82((board, vendor, product)) {
        return Some(if board == 2494 { &CHERRY_ANSI } else { &CHERRY_DE });
    }
    if (board, vendor, product) == AKKO_TMR_ID {
        return Some(&AKKO_TMR);
    }
    if (board, vendor, product) == TAC75_RY_ID {
        return Some(&TAC75_RY);
    }
    profile_index((board, vendor, product)).map(|index| &MODELS[index])
}

#[cfg(feature = "portable-hid-catalog")]
pub fn wired_usb_candidate(vendor: u16, product: u16) -> bool {
    (vendor, product) == MX82_USB || INDEX
        .iter()
        .any(|&((_, vid, pid), _)| (vid, pid) == (vendor.into(), product.into()))
}

#[cfg(feature = "portable-hid-catalog")]
pub fn wired_assignment(profile: &WiredProfile, assignment: &[u8]) -> u16 {
    match assignment {
        [0, 0, hid, 0] => u16::from(*hid),
        [10, 1, _, _] => 0x409,
        [3, 0, 0x92, 1]
            if (profile.board, profile.vendor, profile.product) == (4088, 0x38ee, 1) =>
        {
            0x403
        }
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_wired_profile_index(board: u32, vendor: u32, product: u32) -> usize {
    profile_index((board, vendor, product)).unwrap_or(usize::MAX)
}

/// Borrow the same physical channel map as the portable reader. The pointer
/// remains valid for the lifetime of the program, including after hot unplug.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_ronin_keys(board: u32, vendor: u32, product: u32) -> *const u16 {
    match (board, vendor, product) {
        (3669 | 3934, 0x3151, 0x5029) => RONIN_KEYS.as_ptr(),
        _ => core::ptr::null(),
    }
}

/// Owns the subscription made on a verified wired RongYuan control interface.
/// A failed USB write may have reached the device. Keep cleanup pending until
/// the stop write succeeds or the adapter discards the disconnected device.
#[derive(Default)]
#[repr(transparent)]
pub struct WiredSubscription(bool);

impl WiredSubscription {
    pub fn start(&mut self) -> Report {
        self.0 = true;
        Self::command(true)
    }

    pub fn stop(&self) -> Option<Report> {
        self.0.then(|| Self::command(false))
    }

    pub fn finish_stop(&mut self, sent: bool) {
        self.0 &= !sent;
    }

    fn command(enable: bool) -> Report {
        let mut report = [0; REPORT_SIZE];
        halljoy_ry_request(0x1b, u8::from(enable), 0, 0, false, false, &mut report);
        report
    }
}

const PAGE_SLOTS: usize = 32;
const TRAVEL_PAGES: usize = 4;

struct PendingTravelPage {
    page: usize,
    newer: u32,
}

/// Recovery for a wired, change-driven stream. Only positions already known
/// to be active can be corrected, and a newer interrupt report always wins.
#[derive(Default)]
pub struct WiredTravel {
    active: [u32; TRAVEL_PAGES],
    next_page: usize,
    pending: Option<PendingTravelPage>,
    full_pages: [u32; TRAVEL_PAGES],
    snapshot_tail: bool,
}

impl WiredTravel {
    #[cfg(feature = "portable-hid-catalog")]
    pub fn for_stream(snapshot_tail: bool, scan_all: Option<&[u16; 128]>) -> Self {
        let mut state = Self {
            snapshot_tail,
            ..Self::default()
        };
        if let Some(keys) = scan_all {
            for (slot, &key) in keys.iter().enumerate() {
                if key != 0 {
                    state.full_pages[slot / PAGE_SLOTS] |= 1 << (slot % PAGE_SLOTS);
                }
            }
        }
        state
    }

    #[cfg(feature="portable-hid-catalog")]
    pub(crate) fn pending_page(&self)->Option<(usize,u32)>{
        self.pending.as_ref().map(|p|(p.page,p.newer))
    }

    #[cfg(feature = "portable-hid-catalog")]
    pub(crate) fn active_count(&self) -> u32 {
        self.active.iter().map(|page| page.count_ones()).sum()
    }

    pub fn observe(&mut self, slot: u8, raw: u16) {
        let page = usize::from(slot) / PAGE_SLOTS;
        let bit = 1 << (usize::from(slot) % PAGE_SLOTS);
        let Some(active) = self.active.get_mut(page) else {
            return;
        };
        if raw == 0 {
            *active &= !bit;
        } else {
            *active |= bit;
        }
        if let Some(pending) = &mut self.pending
            && pending.page == page
        {
            pending.newer |= bit;
        }
    }

    /// Enqueue at most one read. Keep checking held pages even after a
    /// matching reply, since a subsequent release can still go missing.
    pub fn begin_page(&mut self) -> Option<Report> {
        if self.pending.is_some() {
            return None;
        }
        let page = (0..TRAVEL_PAGES)
            .map(|offset| (self.next_page + offset) % TRAVEL_PAGES)
            .find(|&page| self.active[page] | self.full_pages[page] != 0)?;
        self.pending = Some(PendingTravelPage { page, newer: 0 });
        self.next_page = (page + 1) % TRAVEL_PAGES;
        let mut report = [0; REPORT_SIZE];
        halljoy_ry_request(
            0xe5,
            0xfe,
            1,
            page as u8,
            false,
            self.snapshot_tail,
            &mut report,
        );
        Some(report)
    }

    pub fn finish_page(
        &mut self,
        reply: Option<&Report>,
        units: u32,
        mut correct: impl FnMut(u8, u16),
    ) -> bool {
        let Some(pending) = self.pending.take() else {
            return false;
        };
        let mut values = [0; PAGE_SLOTS];
        if !reply.is_some_and(|report| halljoy_ry_travel(report, units, &mut values)) {
            return false;
        }
        let active = &mut self.active[pending.page];
        let eligible = (*active | self.full_pages[pending.page]) & !pending.newer;
        reconcile::apply_page(&values, eligible, |index, raw| {
            if raw == 0 {
                *active &= !(1 << index);
            }
            correct((pending.page * PAGE_SLOTS + index) as u8, raw);
        });
        true
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_wired_start(state: &mut WiredSubscription, output: &mut Report) {
    *output = state.start();
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_wired_stop(state: &WiredSubscription, output: &mut Report) -> bool {
    let Some(report) = state.stop() else {
        return false;
    };
    *output = report;
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_wired_finish_stop(state: &mut WiredSubscription, sent: bool) {
    state.finish_stop(sent);
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_request(
    command: u8,
    a: u8,
    b: u8,
    page: u8,
    receiver: bool,
    snapshot_tail: bool,
    output: &mut Report,
) {
    *output = [0; REPORT_SIZE];
    output[1..5].copy_from_slice(&[command, a, b, page]);
    if !receiver {
        output[8] = 255u8.wrapping_sub(command.wrapping_add(a).wrapping_add(b).wrapping_add(page));
    }
    if snapshot_tail && matches!(command, 0xe5 | 0x8a) {
        output[9..].fill(255);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_board(report: &Report) -> u32 {
    if report[..2] == [0, 0x8f] {
        u32::from_le_bytes([report[2], report[3], report[4], report[5]])
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_units(
    version: u32,
    features: &Report,
    board: u32,
    vendor: u32,
    product: u32,
    required: bool,
    snapshot: bool,
) -> u32 {
    // MX8.2 v321 has no E6 precision response. Never use a stale
    // feature buffer as a scale, even on an earlier shared interface.
    if !snapshot && is_mx82((board, vendor, product)) {
        return match version {
            0 | 0xffff => 0,
            0x500.. => 200,
            0x300.. => 100,
            _ => 10,
        };
    }
    // The J8 class inherits Ry5088 version scaling, unlike V5 HE's E6 enum.
    if !snapshot && (board, vendor, product) == AKKO_TMR_ID {
        return match version {
            0xffff => 0,
            0x500.. => 200,
            0x300.. => 100,
            _ => 10,
        };
    }
    let version_scaled = !snapshot
        && matches!(
            (board, vendor, product),
            (2807, 0x3151, 0x502f) | (2536, 0x3151, 0x5030)
        );
    if !version_scaled && features[1..3] == [0xe6, 0xaa] {
        return [100, 200, 1000]
            .get(features[3] as usize)
            .copied()
            .unwrap_or(0);
    }
    if !snapshot {
        match (vendor, product, board) {
            (0x39ab, 0x9016, 4175 | 4248 | 4325) => {
                return if (1..0x300).contains(&version) { 10 } else { 0 };
            }
            (0x38ee, 1, board) if board != 4158 => return 100,
            (_, _, 3793) | (0x3151, 0x5030, 4226) if version != 0 && version != 65535 => {
                return if version >= 0x300 { 100 } else { 10 };
            }
            _ if required || version == 0 || version == 65535 => return 0,
            _ => {}
        }
    }
    match version {
        0x500.. => 200,
        0x300..=0x4ff => 100,
        _ => 10,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_travel(report: &Report, units: u32, output: &mut [u16; 32]) -> bool {
    if report[0] != 0 || units == 0 {
        return false;
    }
    let mut values = [0; 32];
    for (bytes, value) in report[1..].chunks_exact(2).zip(&mut values) {
        *value = u16::from_le_bytes([bytes[0], bytes[1]]);
        if u32::from(*value) > units.saturating_mul(6) {
            return false;
        }
    }
    *output = values;
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_valid_assignments(report: &Report) -> bool {
    report[0] == 0
        && report[1..]
            .chunks_exact(4)
            .all(|value| value[0] <= 0x20 && value[3] != 255 && (value[0] != 0 || value[3] == 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_normalize(value: u32, units: u32, range_um: u32) -> u16 {
    let divisor = u64::from(units) * u64::from(range_um);
    if divisor == 0 {
        return 0;
    }
    ((u64::from(value) * 1_000_000 + divisor / 2) / divisor).min(1000) as u16
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_depth(value: u32, units: u32, range_um: u32) -> f32 {
    let full = u64::from(units) * u64::from(range_um);
    if full == 0 { return 0.0; }
    ((f64::from(value) * 1000.0 / full as f64).min(1.0)) as f32
}

pub fn stream_sample(report: &[u8], alternate: bool) -> Option<(u8, u16)> {
    let valid_size = if alternate {
        (5..=REPORT_SIZE).contains(&report.len())
    } else {
        report.len() == 32
    };
    if !valid_size || report[..2] != [5, 0x1b] || report[4] >= 128 {
        return None;
    }
    Some((report[4], u16::from_le_bytes([report[2], report[3]])))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_ry_stream(
    bytes: *const u8,
    size: usize,
    alternate: bool,
    slot: &mut u32,
    raw: &mut u32,
) -> bool {
    if bytes.is_null() || size > REPORT_SIZE {
        return false;
    }
    // The adapter passes the bytes actually received from the validated HID collection.
    let report = unsafe { std::slice::from_raw_parts(bytes, size) };
    let Some((index, depth)) = stream_sample(report, alternate) else {
        return false;
    };
    *slot = index.into();
    *raw = depth.into();
    true
}

// Only after a remote 8F response. Receiver PIDs are shared by unrelated boards.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_stream_first_rf(vid: u32, pid: u32, board: u32) -> bool {
    matches!(
        (vid, pid, board),
        (0x3151, 0x5038, 2807 | 3365 | 4226) | (0x3151, 0x502b, 2306) | (0x3151, 0x5026, 2463 | 2600 | 2785)
    )
}

#[test]
fn stream_first_requires_the_exact_receiver_and_remote_board() {
    for (pid, board) in [(0x5038, 2807), (0x5038, 4226), (0x5038, 3365), (0x502b, 2306), (0x5026, 2463), (0x5026, 2600), (0x5026, 2785)] {
        assert!(halljoy_ry_stream_first_rf(0x3151, pid, board));
        assert!(!halljoy_ry_stream_first_rf(0x3150, pid, board));
        assert!(!halljoy_ry_stream_first_rf(0x3151, 0x5030, board));
        assert!(!halljoy_ry_stream_first_rf(0x3151, pid, board + 1));
    }
    for board in [0, 2306, 2785, 3590, 3591, 3793, 4227] {
        assert!(!halljoy_ry_stream_first_rf(0x3151, 0x5038, board));
    }
    assert!(!halljoy_ry_stream_first_rf(0x3151, 0x502b, 4226));
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_receiver_status(report: &Report, output: &mut [u8; 6]) -> bool {
    if report[0] != 0
        || report[1] > 1
        || report[6] > 1
        || report[9] > 1
        || !(1..=3).contains(&report[7])
    {
        return false;
    }
    *output = [
        u8::from(report[7] & 1 != 0 && report[4] == 0),
        report[6],
        report[1],
        report[9],
        report[7],
        report[4],
    ];
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_shark_depth(report: &Report, output: &mut [u32; 32]) -> bool {
    if report[0] != 0 || report[1..4] == [0xe5, 0xfe, 1] {
        return false;
    }
    for (bytes, sample) in report[1..].chunks_exact(2).zip(output) {
        *sample = u16::from_le_bytes([bytes[0], bytes[1]]).into();
        if *sample > 4096 {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shark_drops_echo_and_keeps_its_own_adc_limit() {
        let mut frame = [0; 65];
        frame[1..3].copy_from_slice(&4096u16.to_le_bytes());
        let mut samples = [0; 32];
        assert!(halljoy_shark_depth(&frame, &mut samples));
        assert_eq!(samples[0], 4096);
        frame[1] = 1;
        assert!(!halljoy_shark_depth(&frame, &mut samples));
        frame[1..4].copy_from_slice(&[0xe5, 0xfe, 1]);
        assert!(!halljoy_shark_depth(&frame, &mut samples));
    }

    #[test]
    fn shared_wired_catalog_resolves_every_board_and_alias() {
        for (index, model) in MODELS.iter().enumerate() {
            assert_eq!(
                halljoy_ry_wired_profile_index(model.board, model.vendor, model.product),
                index
            );
            assert!(wired_profile(model.board, model.vendor ^ 0x10000, model.product).is_none());
        }
        for &((board, vendor, product), index) in INDEX {
            let actual = wired_profile(board, vendor, product).unwrap();
            if (board, vendor, product) == TAC75_RY_ID {
                assert!(std::ptr::eq(actual, &TAC75_RY));
                let base = &MODELS[index];
                assert_eq!((base.board, base.vendor, base.product), TAC75_RY_ID);
                let mut expected = base.keys;
                expected[10] = 0;
                expected[75] = 0;
                assert_eq!(actual.keys, expected);
            } else {
                assert!(std::ptr::eq(actual, &MODELS[index]));
            }
        }
        assert_eq!(wired_profile(3627, 0x379a, 0x1803).unwrap().board, 2857);
        assert_eq!(wired_profile(3629, 0x379a, 0x1803).unwrap().board, 2858);
        assert!(wired_profile(3629, 0x379a, 0x1809).is_none());
        for board in [2853, 2856] {
            let ultra = wired_profile(board, 0x379a, 0x1809).unwrap();
            assert!(std::ptr::eq(ultra, wired_profile(board, 0x379a, 0x1803).unwrap()));
            assert_eq!(ultra.layout, Some("HATOR Skyfall 80 MAG Ultra 8K ANSI"));
            assert_eq!(ultra.keys.iter().filter(|&&key| key != 0).count(), 82);
            assert_eq!([14, 9, 15, 21, 41].map(|i| ultra.keys[i]), [26, 4, 22, 7, 44]);
            assert!(wired_profile(board, 0x379a, 0x1804).is_none());
        }
        assert!(
            wired_profile(4088, 0x38ee, 1)
                .unwrap()
                .keys
                .contains(&0x403)
        );
    }

    #[test]
    fn wired_subscription_cleans_up_an_uncertain_start_and_retries_failed_stop() {
        let mut subscription = WiredSubscription::default();
        assert_eq!(subscription.stop(), None);
        let start = subscription.start();
        assert_eq!(&start[..9], &[0, 0x1b, 1, 0, 0, 0, 0, 0, 0xe3]);

        // No success acknowledgement is needed to require cleanup.
        let stop = subscription.stop().unwrap();
        assert_eq!(&stop[..9], &[0, 0x1b, 0, 0, 0, 0, 0, 0, 0xe4]);
        assert!(stop[9..].iter().all(|&b| b == 0));
        subscription.finish_stop(false);
        assert_eq!(subscription.stop(), Some(stop));
        subscription.finish_stop(true);
        assert_eq!(subscription.stop(), None);

        // A later Pause/Resume or re-open begins a separate subscription.
        assert_eq!(subscription.start(), start);
        assert_eq!(subscription.stop(), Some(stop));
        assert_eq!(WiredSubscription::default().stop(), None);
    }

    #[test]
    fn wired_recovery_rechecks_confirmed_holds_and_ignores_idle_positions() {
        let mut travel = WiredTravel::default();
        assert_eq!(travel.begin_page(), None);
        travel.observe(38, 210);
        travel.observe(127, 500);
        let first = travel.begin_page().unwrap();
        assert_eq!(first[..9], [0, 0xe5, 0xfe, 1, 1, 0, 0, 0, 0x1a]);
        assert!(first[9..].iter().all(|&byte| byte == 0));
        assert_eq!(travel.begin_page(), None);
        let mut reply = [0; REPORT_SIZE];
        reply[13..15].copy_from_slice(&210u16.to_le_bytes());
        reply[17..19].copy_from_slice(&300u16.to_le_bytes());
        let mut applied = Vec::new();
        assert!(travel.finish_page(Some(&reply), 200, |slot, raw| applied.push((slot, raw))));
        assert_eq!(applied, [(38, 210)]);
        assert_eq!(travel.begin_page().unwrap()[4], 3);
        assert!(
            travel.finish_page(Some(&[0; REPORT_SIZE]), 200, |slot, raw| applied
                .push((slot, raw)))
        );
        assert_eq!(travel.begin_page(), Some(first));
        assert!(
            travel.finish_page(Some(&[0; REPORT_SIZE]), 200, |slot, raw| applied
                .push((slot, raw)))
        );
        assert_eq!(applied, [(38, 210), (127, 0), (38, 0)]);
        assert_eq!(travel.begin_page(), None);
    }

    #[test]
    fn wired_recovery_cannot_override_newer_stream_or_accept_an_echo() {
        let mut travel = WiredTravel::default();
        travel.observe(1, 210);
        travel.observe(5, 310);
        let command = travel.begin_page().unwrap();
        assert!(!travel.finish_page(Some(&command), 200, |_, _| panic!("echo accepted")));
        assert_eq!(travel.begin_page(), Some(command));
        travel.observe(1, 400);
        let mut applied = Vec::new();
        assert!(
            travel.finish_page(Some(&[0; REPORT_SIZE]), 200, |slot, raw| applied
                .push((slot, raw)))
        );
        assert_eq!(applied, [(5, 0)]);
        assert_eq!(travel.begin_page(), Some(command));
        assert!(!travel.finish_page(None, 200, |_, _| panic!("missing reply accepted")));
        assert_eq!(travel.begin_page(), Some(command));
    }

    #[test]
    fn commands_distinguish_snapshot_hator_and_receiver() {
        let mut report = [0; REPORT_SIZE];
        halljoy_ry_request(0xe5, 0xfe, 1, 3, false, true, &mut report);
        assert_eq!(&report[..9], &[0, 0xe5, 0xfe, 1, 3, 0, 0, 0, 0x18]);
        assert!(report[9..].iter().all(|&b| b == 255));
        halljoy_ry_request(0xe5, 0xfe, 1, 3, false, false, &mut report);
        assert_eq!(report[8], 0x18);
        assert!(report[9..].iter().all(|&b| b == 0));
        halljoy_ry_request(0xf6, 1, 0, 0, true, false, &mut report);
        assert_eq!(&report[..3], &[0, 0xf6, 1]);
        assert!(report[3..].iter().all(|&b| b == 0));
        report[..6].copy_from_slice(&[0, 0x8f, 0xff, 0x10, 0, 0]);
        assert_eq!(halljoy_ry_board(&report), 4351);
        report[0] = 5;
        assert_eq!(halljoy_ry_board(&report), 0);
    }

    #[test]
    fn checks_pages_updates_and_releases() {
        let mut report = [0; REPORT_SIZE];
        let mut values = [0; 32];
        report[1..3].copy_from_slice(&120u16.to_le_bytes());
        report[63..65].copy_from_slice(&321u16.to_le_bytes());
        assert!(halljoy_ry_travel(&report, 100, &mut values));
        assert_eq!((values[0], values[31]), (120, 321));
        assert!(!halljoy_ry_travel(&report, 10, &mut values));
        assert_eq!((values[0], values[31]), (120, 321));
        assert!(halljoy_ry_travel(&[0; REPORT_SIZE], 100, &mut values));
        assert_eq!(values, [0; 32]);
        let mut event = [0xff; 32];
        event[..5].copy_from_slice(&[5, 0x1b, 0, 0, 127]);
        assert_eq!(stream_sample(&event, false), Some((127, 0)));
        assert_eq!(stream_sample(&event[..5], true), Some((127, 0)));
        assert_eq!(stream_sample(&event[..5], false), None);
        event[4] = 128;
        assert_eq!(stream_sample(&event, false), None);
    }

    #[test]
    fn board_units_and_radio_status_preserve_wire_variants() {
        let mut report = [0; REPORT_SIZE];
        assert_eq!(halljoy_ry_units(0x500, &report, 0, 0, 0, false, true), 200);
        assert_eq!(
            halljoy_ry_units(0x500, &report, 3793, 0, 0, false, false),
            100
        );
        assert_eq!(
            halljoy_ry_units(0x500, &report, 4175, 0x39ab, 0x9016, true, false),
            0
        );
        assert_eq!(
            halljoy_ry_units(0x100, &report, 4325, 0x39ab, 0x9016, true, false),
            10
        );
        assert_eq!(
            halljoy_ry_units(0, &report, 3951, 0x38ee, 1, true, false),
            100
        );
        report[1..4].copy_from_slice(&[0xe6, 0xaa, 2]);
        assert_eq!(halljoy_ry_units(0, &report, 0, 0, 0, true, false), 1000);
        report[3] = 3;
        assert_eq!(halljoy_ry_units(0x500, &report, 0, 0, 0, false, true), 0);
        assert_eq!(halljoy_ry_normalize(201, 100, 4000), 503);
        assert_eq!(halljoy_ry_normalize(401, 100, 4000), 1000);
        report = [0; REPORT_SIZE];
        assert!(halljoy_ry_valid_assignments(&report));
        report[4] = 0xff;
        assert!(!halljoy_ry_valid_assignments(&report));
        report[4] = 0;
        report[1] = 1;
        report[6] = 1;
        report[7] = 3;
        let mut status = [0; 6];
        assert!(halljoy_ry_receiver_status(&report, &mut status));
        assert_eq!(status, [1, 1, 1, 0, 3, 0]);
        report[7] = 0;
        assert!(!halljoy_ry_receiver_status(&report, &mut status));
    }
}
