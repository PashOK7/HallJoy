fn analog(report: &[u8], index: u8) -> Option<&[u8]> {
    let size = match report.first()? {
        0x10 => 7,
        0x11 => 20,
        _ => return None,
    };
    let report = report.get(..size)?;
    (index != 0 && report[1..4] == [0xff, index, 0]).then_some(report)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_logitech_event(
    index: u8,
    wide: bool,
    bytes: *const u8,
    size: usize,
    output: &mut [u16; 3],
) -> bool {
    if bytes.is_null() || size < 7 {
        return false;
    }
    // Neither HID++ report variant consumes more than twenty bytes.
    let data = unsafe { std::slice::from_raw_parts(bytes, size.min(20)) };
    let Some(report) = analog(data, index) else {
        return false;
    };
    let depth = if wide {
        u16::from_be_bytes([report[5], report[6]])
    } else {
        report[5].into()
    };
    let tail = if wide { 7 } else { 6 };
    *output = [
        report[4].into(),
        depth,
        u16::from(report[tail..].iter().any(|&byte| byte != 0)),
    ];
    true
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_logitech_frame(
    index: u8,
    travel: u16,
    bytes: *const u8,
    size: usize,
    ids: &mut [u8; 128],
    depths: &mut [u16; 128],
    count: &mut usize,
) -> u32 {
    if bytes.is_null() || size < 20 {
        return 0;
    }
    // V2 data is present only in complete long reports.
    let data = unsafe { std::slice::from_raw_parts(bytes, 20) };
    let Some(report) = analog(data, index).filter(|report| report[0] == 0x11) else {
        return 0;
    };
    if report[4] > 1 || *count > ids.len() {
        return 2;
    }
    let mut empty = false;
    for slot in report[5..].chunks_exact(3) {
        let id = slot[0];
        let depth = u16::from_be_bytes([slot[1], slot[2]]);
        if id == 0xff {
            if depth != 0 {
                return 2;
            }
            empty = true;
            continue;
        }
        if empty || depth == 0 || u32::from(depth) * 10 > u32::from(travel) * 11 {
            return 2;
        }
        if ids[..*count].contains(&id) {
            *count = 0;
        }
        if *count < ids.len() {
            ids[*count] = id;
            depths[*count] = depth;
            *count += 1;
        }
    }
    if report[4] != 0 { 0 } else { 1 }
}

/// Live travel from feature version 1, in the unit of the event.
///
/// The keyboard sends one report per change. Up to five keys fit in a report.
/// With more, the parts take turns: a change sends the first five keys, the
/// next change sends the rest. The second part can be more than a second late,
/// so every listed depth counts at once. Only a finished list can show that a
/// key was released, because released keys are left out without a zero.
pub(crate) struct Live {
    pub depth: [u16; 256],
    listed: [bool; 256],
    /// The key was in the second part when it was last listed.
    behind: [bool; 256],
    missed: [bool; 256],
    length: usize,
    open: bool,
}

impl Live {
    pub fn new() -> Self {
        Self {
            depth: [0; 256], listed: [false; 256], behind: [false; 256], missed: [false; 256],
            length: 0, open: false,
        }
    }

    /// Returns whether a depth changed, or None for a report outside the layout.
    pub fn feed(&mut self, report: &[u8; 20], travel: u16) -> Option<bool> {
        let keys = || report[5..].chunks_exact(3).filter(|slot| slot[0] != 0xff)
            .map(|slot| (usize::from(slot[0]), u16::from_be_bytes([slot[1], slot[2]])));
        if report[4] > 1 || keys().any(|(_, depth)| u32::from(depth) * 10 > u32::from(travel) * 11) {
            self.open = false;
            return None;
        }
        let more = report[4] == 1;
        // A first part instead of the awaited second one. Start a new list.
        if more && keys().any(|(id, _)| self.listed[id]) { self.open = false; }
        let second = self.open;
        if !second {
            self.listed = [false; 256];
            self.length = 0;
        }
        self.open = more;
        let mut changed = false;
        for (id, depth) in keys() {
            changed |= self.depth[id] != depth;
            self.depth[id] = depth;
            self.length += usize::from(depth != 0 && !self.listed[id]);
            self.listed[id] = true;
            self.behind[id] = second;
            self.missed[id] = false;
        }
        if more { return Some(changed); }
        // The parts describe two different moments. If a key of the first part
        // is released in between, the keys behind it move up, and one of them
        // is in neither part although it is still down.
        for id in 0..256 {
            if self.depth[id] == 0 || self.listed[id] { continue; }
            if second && self.behind[id] && !self.missed[id] {
                self.missed[id] = true;
            } else {
                self.depth[id] = 0;
                changed = true;
            }
        }
        // The length of the list still shows that a key is gone. It is the one
        // closest to rest, since every key passes through the shallow end.
        while second && self.depth.iter().filter(|&&depth| depth != 0).count() > self.length {
            let id = (0..256).filter(|&id| self.depth[id] != 0).min_by_key(|&id| self.depth[id])?;
            self.depth[id] = 0;
            changed = true;
        }
        Some(changed)
    }
}

/// A pending key-down is scoped to the same physical keyboard and session.
/// The client never needs to publish the digital event as analog travel.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Press {
    pub hid: u16,
    pub time: u64,
}

/// Match one unambiguous moving position at a time. A competing use of
/// the same position in the same batch is ambiguous in both directions.
/// Returns flattened (id, HID) pairs, and retains only unexpired retries.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_logitech_resolve_v1(
    table: &[u16; 256],
    started: &[u64; 256],
    depth: &[u16; 256],
    now: u64,
    learned: &mut [u16; 256],
    pending: &mut [Press; 32],
    count: &mut usize,
    pairs: &mut [u16; 64],
) -> usize {
    const BEFORE: u64 = 400;
    const AFTER: u64 = 60;
    let length = (*count).min(pending.len());
    *count = 0;
    if length == 0 { return 0; }
    let mut candidates = [0u16; 256];
    let mut positions = [0u8; 32];
    let mut found = 0;
    for i in 0..length {
        let p = pending[i];
        if p.hid == 0 || table.contains(&p.hid) || learned.contains(&p.hid) { continue; }
        let mut ids = (0..256).filter(|&id| {
            table[id] == 0 && learned[id] == 0 && depth[id] != 0 && started[id] != 0
                && started[id].saturating_add(BEFORE) >= p.time
                && started[id] <= p.time.saturating_add(AFTER)
        });
        if let Some(id) = ids.next() {
            if ids.next().is_some() { continue; }
            let slot = &mut candidates[id];
            if *slot == 0 {
                positions[found] = id as u8;
                found += 1;
                *slot = p.hid;
            } else if *slot != p.hid {
                *slot = u16::MAX;
            }
        } else if now <= p.time.saturating_add(AFTER) {
            pending[*count] = p;
            *count += 1;
        }
    }
    let mut written = 0;
    for &id in &positions[..found] {
        let hid = candidates[usize::from(id)];
        if hid == u16::MAX || positions[..found].iter()
            .any(|&other| other != id && candidates[usize::from(other)] == hid)
        {
            continue;
        }
        learned[usize::from(id)] = hid;
        pairs[written * 2] = u16::from(id);
        pairs[written * 2 + 1] = hid;
        written += 1;
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    // Reports of a G512 X 75 with firmware 81.05.B0020, slots and depths only.
    // D, A, the arrows and W are held. The left arrow moves.
    fn list(more: u8, keys: &[(u8, u16)]) -> [u8; 20] {
        let mut report = [0; 20];
        report[..5].copy_from_slice(&[0x11, 0xff, 12, 0, more]);
        for (i, slot) in report[5..].chunks_exact_mut(3).enumerate() {
            let (id, depth) = keys.get(i).copied().unwrap_or((0xff, 0));
            slot[0] = id;
            slot[1..].copy_from_slice(&depth.to_be_bytes());
        }
        report
    }
    fn six(left: u16) -> [u8; 20] {
        list(1, &[(0x1b, 40), (0x19, 40), (0x3f, 40), (0x3c, 40), (0x3d, left)])
    }

    #[test]
    fn split_list_reports_travel_before_its_second_part() {
        let mut live = Live::new();
        let w = list(0, &[(0x10, 40)]);
        assert_eq!(live.feed(&six(34), 40), Some(true));
        assert_eq!(live.feed(&w, 40), Some(true));
        assert_eq!(live.feed(&six(40), 40), Some(true));
        assert_eq!((live.depth[0x3d], live.depth[0x10]), (40, 40));
        assert_eq!(live.feed(&w, 40), Some(false));
    }

    #[test]
    fn split_list_keeps_a_key_that_moved_between_the_parts() {
        let mut live = Live::new();
        for report in [six(5), list(0, &[(0x10, 40)]), six(3)] { live.feed(&report, 40).unwrap(); }
        assert_eq!(live.feed(&list(0, &[]), 40), Some(true));
        assert_eq!((live.depth[0x3d], live.depth[0x10]), (0, 40));
        // The same empty part, but now W itself is what left the list.
        for report in [six(40), list(0, &[(0x10, 2)]), six(40)] { live.feed(&report, 40).unwrap(); }
        assert_eq!(live.feed(&list(0, &[]), 40), Some(true));
        assert_eq!((live.depth[0x3d], live.depth[0x10]), (40, 0));
    }

    #[test]
    fn a_short_list_is_complete_and_releases_at_once() {
        let mut live = Live::new();
        for report in [six(40), list(0, &[(0x10, 40)])] { live.feed(&report, 40).unwrap(); }
        assert_eq!(live.feed(&list(0, &[(0x1b, 20), (0x10, 39)]), 40), Some(true));
        assert_eq!(live.depth.iter().filter(|&&depth| depth != 0).count(), 2);
        assert_eq!(live.feed(&list(0, &[]), 40), Some(true));
        assert_eq!(live.depth, [0; 256]);
        assert_eq!(live.feed(&list(0, &[]), 40), Some(false));
    }

    #[test]
    fn a_released_first_key_beats_a_resting_finger() {
        let mut live = Live::new();
        let seven = |a| list(1, &[(1, 2), (2, a), (3, 40), (4, 40), (5, 40)]);
        for report in [seven(40), list(0, &[(6, 40), (7, 40)])] { live.feed(&report, 40).unwrap(); }
        // Key 2 is gone, key 1 only rests. The next complete list settles it.
        live.feed(&list(1, &[(1, 2), (3, 40), (4, 40), (5, 40), (6, 40)]), 40).unwrap();
        assert_eq!(live.depth[2], 40);
        assert_eq!(live.feed(&list(0, &[(7, 40)]), 40), Some(true));
        assert_eq!([1, 2, 3, 4, 5, 6, 7].map(|id: usize| live.depth[id]), [2, 0, 40, 40, 40, 40, 40]);
    }

    #[test]
    fn list_restarts_after_a_lost_part_and_refuses_impossible_travel() {
        let mut live = Live::new();
        for report in [six(10), six(20)] { live.feed(&report, 40).unwrap(); }
        assert_eq!(live.feed(&list(0, &[(0x10, 7)]), 40), Some(true));
        assert_eq!((live.depth[0x3d], live.depth[0x10], live.depth[0x1b]), (20, 7, 40));
        // The part after this one is lost, and D is released meanwhile.
        live.feed(&six(20), 40).unwrap();
        live.feed(&list(1, &[(0x19, 40), (0x3f, 40), (0x3c, 40), (0x3d, 20), (0x10, 7)]), 40).unwrap();
        assert_eq!(live.feed(&list(0, &[(0x3e, 9)]), 40), Some(true));
        assert_eq!((live.depth[0x1b], live.depth[0x10], live.depth[0x3e]), (0, 7, 9));
        let before = live.depth;
        assert_eq!(live.feed(&list(0, &[(0x10, 45)]), 40), None);
        assert_eq!(live.feed(&list(2, &[(0x10, 5)]), 40), None);
        assert_eq!(live.depth, before);
    }

    #[test]
    fn key_learning_rejects_ambiguous_pairs_in_either_direction_and_expired_events() {
        let mut table = [0; 256];
        table[12] = 4;
        let mut learned = [0; 256];
        let mut travel = [0; 256];
        let mut started = [0; 256];
        let mut pending = [Press::default(); 32];
        let mut count = 0;
        let mut pairs = [0; 64];
        let mut step = |time, analog: &[(usize, u64)], keys: &[u16]| {
            travel.fill(0);
            for &(id, start) in analog { started[id] = start; travel[id] = 40; }
            for &hid in keys { pending[count] = Press { hid, time }; count += 1; }
            let n = halljoy_logitech_resolve_v1(&table, &started, &travel, time, &mut learned,
                &mut pending, &mut count, &mut pairs);
            pairs[..2 * n].to_vec()
        };
        assert!(step(1000, &[(33, 995)], &[7, 9]).is_empty());
        assert!(step(1100, &[(33, 995), (44, 1002)], &[7]).is_empty());
        assert!(step(1300, &[(33, 1200)], &[4]).is_empty());
        assert!(step(1601, &[(33, 1200)], &[7]).is_empty());
        assert_eq!(step(1700, &[(33, 1300)], &[7]), [33, 7]);
        assert!(step(1800, &[(44, 1790)], &[7]).is_empty());
        assert!(step(2000, &[(12, 1900)], &[9]).is_empty());
        assert_eq!(step(2060, &[(44, 2060)], &[]), [44, 9]);
        assert!(step(2200, &[], &[10]).is_empty());
        assert!(step(2261, &[], &[]).is_empty());
        assert!(step(2270, &[(11, 2261)], &[]).is_empty());
    }

    #[test]
    fn logitech_long_frames_handle_missing_terminal_and_empty_releases() {
        let mut report = [0; 20];
        report[..5].copy_from_slice(&[0x11, 0xff, 5, 0, 1]);
        for slot in report[5..].chunks_exact_mut(3) {
            slot[0] = 0xff;
        }
        report[5..11].copy_from_slice(&[7, 0, 100, 8, 0, 200]);
        let mut ids = [0; 128];
        let mut depths = [0; 128];
        let mut count = 0;
        let mut feed = |packet: &[u8; 20]| unsafe {
            let result = halljoy_logitech_frame(
                5,
                400,
                packet.as_ptr(),
                packet.len(),
                &mut ids,
                &mut depths,
                &mut count,
            );
            (result, count, ids[0], depths[0])
        };
        assert_eq!(feed(&report), (0, 2, 7, 100));
        report[4] = 0;
        report[5..11].copy_from_slice(&[8, 0, 150, 0xff, 0, 0]);
        assert_eq!(feed(&report), (1, 1, 8, 150));
        assert_eq!(feed(&report), (1, 1, 8, 150));
        report[5..8].copy_from_slice(&[0xff, 0, 10]);
        assert_eq!(feed(&report).0, 2);
        let short = [0x10, 0xff, 5, 0, 7, 200, 1];
        let mut sample = [0; 3];
        assert!(unsafe {
            halljoy_logitech_event(5, false, short.as_ptr(), short.len(), &mut sample)
        });
        assert_eq!(sample, [7, 200, 1]);
    }
}
