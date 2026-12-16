pub(crate) const REPORT_SIZE: usize = 64;
pub(crate) const CELLS: usize = 6 * 21;
pub(crate) type Report = [u8; REPORT_SIZE];
type MilliDepths = [u16; CELLS];
pub(crate) type Depths = [f32; CELLS];

#[derive(Clone, Copy)]
pub(crate) enum Tracking {
    Legacy,
    HighPrecision,
    Wide,
}

impl Tracking {
    fn from_wire(mode: u8) -> Option<Self> {
        match mode {
            0 => Some(Self::Legacy),
            1 => Some(Self::HighPrecision),
            2 => Some(Self::Wide),
            _ => None,
        }
    }

    fn chunk(self, report: &Report) -> Option<usize> {
        match self {
            Self::Wide if report[..3] == [4, 0xfd, 6] && report[3] < 5 => {
                Some(usize::from(report[3]))
            }
            Self::Legacy | Self::HighPrecision if report[..2] == [4, 0xb7] && report[4] < 3 => {
                Some(usize::from(report[4]))
            }
            _ => None,
        }
    }

    fn chunk_count(self) -> usize {
        if matches!(self, Self::Wide) { 5 } else { 3 }
    }

    fn depth(self, raw: u16) -> f32 {
        let (floor, scale) = match self {
            Self::Legacy => (1, 40),
            Self::HighPrecision => (2, 200),
            Self::Wide => (40, 660),
        };
        if raw < floor {
            return 0.0;
        }
        crate::halljoy_depth_ratio(raw.into(), scale)
    }

    fn fill_chunk(self, index: usize, report: &Report, depths: &mut Depths) {
        let (offset, per_chunk) = match self {
            Self::Wide => (4, 30),
            _ => (5, 59),
        };
        let start = index * per_chunk;
        for (i, depth) in depths[start..(start + per_chunk).min(CELLS)]
            .iter_mut()
            .enumerate()
        {
            let raw = match self {
                Self::Wide => u16::from_le_bytes([report[offset + i * 2], report[offset + i * 2 + 1]]),
                _ => u16::from(report[offset + i]),
            };
            *depth = self.depth(raw);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Status {
    Incomplete = 0,
    Invalid = 1,
    Ready = 2,
}

pub(crate) fn decode_depth(mode: Tracking, reports: &[Report], output: &mut Depths) -> Status {
    let limit = mode.chunk_count();
    let skip_limit = if matches!(mode, Tracking::Wide) { 3 } else { 0 };
    if reports.len() > limit + skip_limit {
        return Status::Invalid;
    }
    let mut skipped = 0;
    let mut seen = 0u8;
    let mut depths = [0.0; CELLS];
    for report in reports {
        let Some(chunk) = mode.chunk(report) else {
            skipped += 1;
            if skipped > skip_limit {
                return Status::Invalid;
            }
            continue;
        };
        let bit = 1 << chunk;
        if seen & bit != 0 {
            return Status::Invalid;
        }
        seen |= bit;
        mode.fill_chunk(chunk, report, &mut depths);
    }
    if seen != (1 << limit) - 1 {
        return Status::Incomplete;
    }
    *output = depths;
    Status::Ready
}

fn decode(mode: Tracking, reports: &[Report], output: &mut MilliDepths) -> Status {
    let mut depths = [0.0; CELLS];
    let status = decode_depth(mode, reports, &mut depths);
    if status == Status::Ready { *output = depths.map(|depth| (depth * 1000.0).round() as u16); }
    status
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_drunkdeer_decode_depth_v2(
    mode: u8, reports: *const Report, count: usize, output: *mut Depths,
) -> u8 {
    let Some(mode) = Tracking::from_wire(mode) else { return Status::Invalid as u8; };
    if reports.is_null() || output.is_null() || count > 8 { return Status::Invalid as u8; }
    unsafe { decode_depth(mode, core::slice::from_raw_parts(reports, count), &mut *output) as u8 }
}

/// # Safety
/// Reports must point to count consecutive 64-byte reports. Output must point
/// to a writable initialized 126-element u16 array disjoint from the reports.
#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_drunkdeer_decode_v1(
    mode: u8,
    reports: *const Report,
    count: usize,
    output: *mut MilliDepths,
) -> u8 {
    let Some(mode) = Tracking::from_wire(mode) else {
        return Status::Invalid as u8;
    };
    if reports.is_null() || output.is_null() || count > 8 {
        return Status::Invalid as u8;
    }
    // SAFETY: See the caller contract. Count is bounded before slicing.
    unsafe { decode(mode, core::slice::from_raw_parts(reports, count), &mut *output) as u8 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b7_reassembles_across_boundaries_and_stays_atomic_on_error() {
        let mut reports = [
            [4, 0xb7, 0x11, 0, 2],
            [4, 0xb7, 0, 0x11, 0],
            [4, 0xb7, 0, 0, 1],
        ].map(|header| std::array::from_fn(|i| header.get(i).copied().unwrap_or(0)));
        reports[1][63] = 20;
        reports[2][5] = 100;
        reports[2][63] = 200;
        reports[0][5] = 1;
        reports[0][12] = 39;
        reports[0][13] = 250;
        let mut output = [7; CELLS];
        assert_eq!(decode(Tracking::Legacy, &reports[..2], &mut output), Status::Incomplete);
        assert_eq!(output, [7; CELLS]);
        assert_eq!(decode(Tracking::HighPrecision, &reports, &mut output), Status::Ready);
        assert_eq!([output[58], output[59], output[117], output[118], output[125]], [100, 500, 1000, 0, 195]);
        assert_eq!(decode(Tracking::Legacy, &reports, &mut output), Status::Ready);
        assert_eq!([output[58], output[59], output[117], output[118], output[125]], [500, 1000, 1000, 25, 975]);
        let previous = output;
        reports[0][4] = 1;
        assert_eq!(decode(Tracking::Legacy, &reports, &mut output), Status::Invalid);
        reports[0][4] = 3;
        assert_eq!(decode(Tracking::Legacy, &reports, &mut output), Status::Invalid);
        assert_eq!(output, previous);
    }

    #[test]
    fn fd_decodes_little_endian_and_ignores_only_three_unrelated_reports() {
        let mut reports = [[0; REPORT_SIZE]; 8];
        for (slot, chunk) in [1, 2, 4, 6, 7].into_iter().zip([4, 0, 3, 1, 2]) {
            reports[slot][..4].copy_from_slice(&[4, 0xfd, 6, chunk]);
        }
        reports[2][4..6].copy_from_slice(&39u16.to_le_bytes());
        reports[2][62..64].copy_from_slice(&40u16.to_le_bytes());
        reports[6][4..6].copy_from_slice(&330u16.to_le_bytes());
        reports[1][14..16].copy_from_slice(&700u16.to_le_bytes());
        let mut output = [7; CELLS];
        assert_eq!(decode(Tracking::Wide, &reports[..7], &mut output), Status::Incomplete);
        assert_eq!(decode(Tracking::Wide, &reports, &mut output), Status::Ready);
        assert_eq!([output[0], output[29], output[30], output[125]], [0, 61, 500, 1000]);
        let previous = output;
        reports[7][3] = 4;
        assert_eq!(decode(Tracking::Wide, &reports, &mut output), Status::Invalid);
        reports[7][3] = 5;
        assert_eq!(decode(Tracking::Wide, &reports, &mut output), Status::Invalid);
        assert_eq!(output, previous);
    }
}
