//! W669 wire protocol and reversible analog session shared by Rust hosts.

use std::{
    io,
    time::{Duration, Instant},
};

use crate::{Depths, KEY_COUNT, aula};

pub mod dharma;
pub mod fizz;

pub const USB_ID: (u16, u16) = (0x2e3c, 0xc365);
pub const REPORT_ID: u8 = 1;
pub const REPORT_BYTES: usize = 64;
pub const COLLECTION: u32 = 0xff1b_0091;
pub type Report = [u8; REPORT_BYTES];

const ROWS: usize = 6;
const COLS: usize = 22;
const SLOTS: usize = ROWS * COLS;
const IDENTITY_WAIT: Duration = Duration::from_millis(400);
const PROOF_WAIT: Duration = Duration::from_millis(1200);
pub use crate::aula::stream::Transport;
type Matrix = [u8; SLOTS];

#[derive(Clone, Copy)]
struct Profile {
    matrix: &'static Matrix,
    win68: bool,
}

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/w669_catalog.rs"));

fn command(opcode: u8) -> Report {
    let mut report = [0; REPORT_BYTES];
    report[..2].copy_from_slice(&[REPORT_ID, opcode]);
    report
}

fn analog(subcommand: u8, win68: bool) -> Report {
    let mut report = [0; REPORT_BYTES];
    aula::halljoy_w669_analog_control(subcommand, win68, &mut report);
    report
}

fn product(report: &Report) -> Option<String> {
    if report[..3] != [REPORT_ID, 0x0d, 0] || report[4] != 0 || !(6..64).contains(&report[5]) {
        return None;
    }
    let text = &report[6..=usize::from(report[5])];
    let text = text.split(|&byte| byte == 0).next()?;
    let mut fields = text.split(|&byte| byte == b',');
    if !(0..4).all(|_| {
        fields
            .next()
            .is_some_and(|field| field.iter().all(|b| (0x20..=0x7e).contains(b)))
    }) {
        return None;
    }
    let field = fields.next()?;
    if field.is_empty() || field.len() >= 32 || !field.iter().all(|b| (0x20..=0x7e).contains(b)) {
        return None;
    }
    Some(
        field
            .iter()
            .filter(|b| !b.is_ascii_whitespace())
            .map(|b| char::from(b.to_ascii_uppercase()))
            .collect(),
    )
}

fn profile(product: &str) -> Option<Profile> {
    if let Some(matrix) = fizz::matrix(product) {
        return Some(Profile { matrix, win68: false });
    }
    if product == dharma::PRODUCT {
        return Some(Profile { matrix: &dharma::MATRIX, win68: false });
    }
    let index = PRODUCTS
        .binary_search_by_key(&product, |&(product, _)| product)
        .ok()?;
    Some(PRODUCTS[index].1)
}

fn fallback(name: &str) -> Option<&'static str> {
    match name.trim().to_ascii_uppercase().as_str() {
        dharma::USB_NAME => Some(dharma::PRODUCT),
        "WIN 60 HE" => Some("SI2825HEARGB"),
        "WIN 68 HE" => Some("SI2828HEARGB"),
        "KP-TE153" => Some("SI2851UKKZHEARGB"),
        upper => fizz::descriptor(upper),
    }
}

fn check_cancel(transport: &impl Transport) -> io::Result<()> {
    if transport.cancelled() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    Ok(())
}

fn stage(name: &str, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("W669 {name}: {error}"))
}

fn replies(
    transport: &mut impl Transport,
    timeout: Duration,
    mut accept: impl FnMut(&Report) -> bool,
) -> io::Result<bool> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        check_cancel(transport)?;
        let Some(report) = transport.read_until(deadline)? else {
            break;
        };
        if accept(&report) {
            return Ok(true);
        }
    }
    check_cancel(transport)?;
    Ok(false)
}

fn assignments(transport: &mut impl Transport, factory: Matrix) -> io::Result<Option<Matrix>> {
    let mut request = command(0x18);
    request[2] = 0x80;
    transport.send(&request)?;
    let mut mapped = factory;
    let mut fragments: [Option<Report>; 10] = [None; 10];
    let mut inconsistent = false;
    let all = replies(transport, PROOF_WAIT, |report| {
        if report[..3] != [REPORT_ID, 0x18, 0x80] {
            return false;
        }
        let index = usize::from(u16::from_be_bytes([report[3], report[4]]));
        let Some(fragment) = fragments.get_mut(index) else {
            return false;
        };
        let expected = if index == 9 { 24 } else { 56 };
        if usize::from(report[5]) != expected {
            return false;
        }
        let records = &report[6..6 + expected];
        if let Some(previous) = fragment {
            inconsistent |= &previous[6..6 + expected] != records;
            return inconsistent;
        }
        *fragment = Some(*report);
        for (i, record) in records.chunks_exact(4).enumerate() {
            if !matches!(record[0], 0 | 0xff) {
                mapped[index * 14 + i] = if record[1] == 0xff { 0 } else { record[1] };
            }
        }
        fragments.iter().all(Option::is_some)
    })?;
    Ok((all && !inconsistent).then_some(mapped))
}

pub struct Verified {
    layout: Option<String>,
    matrix: Matrix,
    win68: bool,
    maximum: u16,
    floor: u16,
}

impl Verified {
    pub fn physical_channels(&self) -> usize {
        self.matrix.iter().filter(|&&key| key != 0).count()
    }

    pub fn travel_range(&self) -> (u16, u16) {
        (self.floor, self.maximum)
    }

    pub fn layout_product(&self) -> Option<&str> {
        self.layout.as_deref()
    }
}

/// Called only on the already fingerprinted HID interface. All commands here
/// are read-only. The same open handle is used for proof and subscription.
pub fn prove(transport: &mut impl Transport, name: &str) -> io::Result<Verified> {
    prove_observed(transport, name, |_, _| {})
}

/// Report only a classification and the allowlisted model code. Never
/// forward arbitrary firmware fields (a different board may send a serial).
pub fn prove_observed(
    transport: &mut impl Transport, name: &str,
    identify: impl FnOnce(&'static str, Option<&str>),
) -> io::Result<Verified> {
    check_cancel(transport)?;
    let mut identity = None;
    if transport.send(&command(0x0d)).is_ok() {
        replies(transport, IDENTITY_WAIT, |report| {
            identity = product(report);
            identity.is_some()
        })
        .map_err(|error| stage("identity", error))?;
    }
    let identified = identity.is_some();
    let product = identity.as_deref().or_else(|| fallback(name));
    let profile = product.and_then(profile);
    let source = match (identified, profile.is_some()) {
        (true, true) => "firmware",
        (false, true) => "descriptor",
        (true, false) if product.is_some_and(|p| p.starts_with("7153")) => "unlisted_7153",
        (true, false) => "unlisted",
        (false, false) => "unresolved",
    };
    identify(source, product.filter(|_| profile.is_some()));
    let win68 = profile.is_some_and(|profile| profile.win68);
    check_cancel(transport)?;
    transport
        .send(&analog(4, win68))
        .map_err(|error| stage("travel query", error))?;
    let mut info = [0; 3];
    let mut matched = false;
    let ready = replies(transport, PROOF_WAIT, |report| {
        matched |= report[..2] == [REPORT_ID, 0x21] && report[6] == 4;
        aula::halljoy_w669_travel_info(report, win68, &mut info)
    })
    .map_err(|error| stage("travel query", error))?;
    if !ready {
        let (kind, message) = if matched {
            (io::ErrorKind::InvalidData, "invalid range descriptor")
        } else {
            (io::ErrorKind::TimedOut, "no range reply")
        };
        return Err(io::Error::new(
            kind,
            format!("W669 travel query: {message}"),
        ));
    }
    let factory = profile.map_or([0; SLOTS], |profile| *profile.matrix);
    // These boards report physical coordinates even when the optional 0x18
    // digital map is empty or contains disabled/duplicate assignments.
    let physical = win68 || product == Some(dharma::PRODUCT)
        || product.and_then(fizz::preset).is_some();
    let matrix = if physical {
        factory
    } else {
        check_cancel(transport)?;
        let reported = match assignments(transport, factory) {
            Ok(map) => map,
            Err(error)
                if profile.is_some()
                    && matches!(
                        error.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::InvalidData
                    ) =>
            {
                None
            }
            Err(error) => return Err(stage("assignment query", error)),
        };
        if profile.is_none()
            && !reported
                .as_ref()
                .is_some_and(|map| map.iter().filter(|&&key| key != 0).count() >= 20)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "W669 identity: no reviewed profile or complete explicit map",
            ));
        }
        reported.unwrap_or(factory)
    };
    let floor = if info[2] * 5 < info[0] { info[2] } else { 0 };
    Ok(Verified {
        layout: product
            .filter(|_| profile.is_some() && (identified || physical))
            .map(str::to_owned),
        matrix,
        win68,
        maximum: info[0],
        floor,
    })
}

/// Once the enable was attempted, drop the published frame and send the RAM
/// disable command on every exit. A failed enable may still have reached USB.
pub fn stream(
    transport: &mut impl Transport,
    verified: Verified,
    publish: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    stream_observed(transport, verified, publish, |_| {})
}

fn stream_observed(
    transport: &mut impl Transport,
    verified: Verified,
    mut publish: impl FnMut(&Depths) -> io::Result<()>,
    mut observe: impl FnMut(usize),
) -> io::Result<()> {
    use aula::stream::Event;
    let mut active = 0usize;
    let mut output = [0.0; KEY_COUNT];
    let mut positions = [0; SLOTS];
    let mut published = false;
    let mut counts = [0u8; 256];
    for key in verified.matrix {
        counts[key as usize] += 1;
    }
    aula::stream::drive(transport, &verified.matrix, verified.win68, verified.floor, |event, data| {
        if event == Event::Neutral && published {
            return publish(&[0.0; KEY_COUNT]);
        }
        if event != Event::Sample { return Ok(()); }
        let [row, column, _, depth] = data;
        let slot = usize::from(row) * COLS + usize::from(column);
        let key = verified.matrix[slot];
        if key == 0 { return Ok(()); }
        active = active - usize::from(positions[slot] != 0) + usize::from(depth != 0);
        positions[slot] = depth;
        let value = if counts[key as usize] == 1 {
            depth
        } else {
            positions.iter().zip(&verified.matrix)
                .filter_map(|(&value, &assigned)| (assigned == key).then_some(value))
                .max().unwrap_or(0)
        };
        output[usize::from(key)] = crate::halljoy_depth_ratio(value.into(), verified.maximum.into());
        published = true;
        publish(&output)?;
        // A synthesized neutral on disconnect must not count as a key release.
        observe(active);
        Ok(())
    })
}

/// The command endpoint can disappear while identity and range are being read.
/// Never subscribe if the host observed a different attachment meanwhile.
pub fn activate(transport:&mut impl Transport,proof:Verified,same_attachment:bool,
    select:impl FnMut(&'static str),submit:impl FnMut(&Depths)->io::Result<()>)->io::Result<()> {
    activate_observed(transport, proof, same_attachment, select, submit, |_| {})
}

pub fn activate_observed(
    transport: &mut impl Transport, proof: Verified, same_attachment: bool,
    mut select: impl FnMut(&'static str), mut submit: impl FnMut(&Depths) -> io::Result<()>,
    observe: impl FnMut(usize),
) -> io::Result<()> {
    if !same_attachment {return Err(io::Error::new(io::ErrorKind::NotConnected,"W669 attachment changed"));}
    let mut pending=proof.layout_product().and_then(|id|crate::verified_layout::find("aula-w669",id));
    stream_observed(transport,proof,|v|{
        if let Some(layout)=pending.take(){select(layout);}
        submit(v)
    }, observe)
}

pub(crate) mod fixture {
    use super::*;
    use std::{cell::Cell, collections::VecDeque};

    struct Replay {
        firmware: Option<&'static str>,
        queued: VecDeque<Report>,
        live: Vec<Report>,
        writes: Vec<Report>,
        overrides: Matrix,
        max: u16,
        short_range: bool,
        zero_range: bool,
        denied: bool,
        complete_map: bool,
        bad_enable: bool,
        streaming: bool,
        cancelled: Cell<bool>,
    }

    impl Replay {
        fn new(firmware: Option<&'static str>) -> Self {
            Self {
                firmware,
                queued: VecDeque::new(),
                live: vec![],
                writes: vec![],
                overrides: [0; SLOTS],
                max: 340,
                short_range: false,
                zero_range: false,
                denied: false,
                complete_map: true,
                bad_enable: false,
                streaming: false,
                cancelled: Cell::new(false),
            }
        }
    }

    impl Transport for Replay {
        fn cancelled(&self) -> bool {
            self.cancelled.get()
        }

        fn send(&mut self, report: &Report) -> io::Result<()> {
            if self.denied{return Err(io::ErrorKind::PermissionDenied.into());}
            self.writes.push(*report);
            match report[1] {
                0x0d => {
                    if let Some(product) = self.firmware {
                        let mut report = command(0x0d);
                        let csv = format!("a,b,c,d,{product},e");
                        report[5] = 5 + csv.len() as u8;
                        report[6..6 + csv.len()].copy_from_slice(csv.as_bytes());
                        self.queued.push_back(report);
                    }
                }
                0x18 => {
                    crate::qualification::ensure(report[2]==0x80,"W669 assignment request")?;
                    for index in (0..if self.complete_map { 10 } else { 6 }).rev() {
                        let mut report = command(0x18);
                        report[2..6].copy_from_slice(&[
                            0x80,
                            0,
                            index as u8,
                            if index == 9 { 24 } else { 56 },
                        ]);
                        let start = index * 14;
                        for (i, &key) in self.overrides[start..(start + 14).min(SLOTS)]
                            .iter()
                            .enumerate()
                        {
                            if key != 0 {
                                report[6 + i * 4..8 + i * 4].copy_from_slice(&[1, key]);
                            }
                        }
                        self.queued.push_back(report);
                    }
                }
                0x21 => match report[6] {
                    4 => {
                        let mut range = analog(4, false);
                        range[5] = if self.zero_range{0}else if self.short_range { 3 } else { 6 };
                        [range[7], range[10]] = self.max.to_le_bytes();
                        range[11] = 8;
                        self.queued.push_back(analog(9, false));
                        self.queued.push_back(range);
                    }
                    2 => {
                        crate::qualification::ensure(report[5]==0x18,"W669 mask")?;
                        self.streaming = true;
                        self.queued.extend(self.live.drain(..));
                        if self.bad_enable {
                            return Err(io::ErrorKind::TimedOut.into());
                        }
                    }
                    3 => self.streaming = false,
                    _ => return Err(io::ErrorKind::Unsupported.into()),
                },
                _ => return Err(io::ErrorKind::Unsupported.into()),
            }
            Ok(())
        }

        fn read_until(&mut self, _: Instant) -> io::Result<Option<Report>> {
            let report = self.queued.pop_front();
            if report.is_none() && self.streaming {
                self.cancelled.set(true);
            }
            Ok(report)
        }
    }

    fn event(slot: usize, depth: u16, length: u8) -> Report {
        let mut report = analog(1, false);
        report[5] = length;
        report[7..9].copy_from_slice(&[(slot / COLS) as u8, (slot % COLS) as u8]);
        report[9..11].copy_from_slice(&depth.to_le_bytes());
        report
    }

    include!("qualification/w669.rs");

    #[cfg(test)]
    fn run(replay: &mut Replay, name: &str) -> io::Result<Vec<(f32, f32)>> {
        let mut frames = vec![];
        let proof = prove(replay, name)?;
        stream(replay, proof, |depths| {
            frames.push((depths[4], depths[7]));
            Ok(())
        })?;
        Ok(frames)
    }

    #[test]
    fn every_windows_firmware_profile_uses_its_factory_matrix() {
        assert_eq!(PRODUCTS.len(), 19);
        assert_eq!(
            PRODUCTS
                .iter()
                .map(|(_, p)| p.matrix)
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            14
        );
        for &(identity, expected) in PRODUCTS {
            let mut replay = Replay::new(Some(identity));
            replay.short_range = expected.win68;
            let proof = prove(&mut replay, "").unwrap();
            assert_eq!(proof.layout_product(), Some(identity));
            assert_eq!(&proof.matrix, expected.matrix);
            let mask = aula::stream::mask(&proof.matrix);
            for (slot, &key) in proof.matrix.iter().enumerate() {
                assert_eq!(mask[7 + slot % COLS] & (1 << (slot / COLS)) != 0, key != 0);
            }
            assert_eq!(replay.writes.iter().any(|r| r[1] == 0x18), !expected.win68 && fizz::preset(identity).is_none());
        }
    }

    #[test]
    fn win68_uses_exact_fallback_publishes_zero_then_multikey_and_cleans_up() {
        let mut replay = Replay::new(None);
        replay.short_range = true;
        replay.live = vec![
            analog(5, false),
            event(68, 0, 3),
            event(68, 170, 3),
            event(70, 340, 5),
            event(68, 8, 3),
        ];
        let frames = run(&mut replay, "WIN 68 HE").unwrap();
        assert_eq!(
            frames,
            [(0.0, 0.0), (0.5, 0.0), (0.5, 1.0), (0.0, 1.0), (0.0, 0.0)]
        );
        assert_eq!(replay.writes.len(), 4);
        assert_eq!(&replay.writes[1][5..7], &[0x18, 4]);
        assert_eq!(&replay.writes[3][5..7], &[0x18, 3]);
    }

    #[test]
    fn remapped_duplicates_hold_until_both_positions_release() {
        let mut replay = Replay::new(Some("SI2825HEARGB"));
        replay.overrides[70] = 4;
        replay.live = vec![
            event(68, 340, 5),
            event(70, 170, 3),
            event(68, 0, 3),
            event(70, 0, 3),
        ];
        assert_eq!(
            run(&mut replay, "").unwrap(),
            [(1.0, 0.0), (1.0, 0.0), (0.5, 0.0), (0.0, 0.0), (0.0, 0.0)]
        );
    }

    #[test]
    fn known_profiles_tolerate_partial_assignments_and_unknown_ones_need_proof() {
        let mut replay = Replay::new(Some("7272BRHEXYXK673JCARGB"));
        replay.complete_map = false;
        assert_eq!(prove(&mut replay, "").unwrap().matrix[68], 4);
        let mut unknown = Replay::new(Some("different-board"));
        assert_eq!(
            run(&mut unknown, "WIN 68 HE").unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert!(!unknown.writes.iter().any(|r| r[6] == 2));
        unknown.overrides[..30].fill(4);
        let proof = prove(&mut unknown, "").unwrap();
        assert!(!proof.win68 && proof.layout_product().is_none());
    }

    #[test]
    fn bad_range_and_cancellation_block_subscribe_and_uncertain_enable_is_cleaned() {
        let mut replay = Replay::new(Some("SI2828KZHEARGB"));
        replay.max = 0;
        assert_eq!(
            run(&mut replay, "").unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(replay.writes.len(), 2);
        replay.max = 340;
        let proof = prove(&mut replay, "").unwrap();
        replay.cancelled.set(true);
        stream(&mut replay, proof, |_| panic!("cancelled session")).unwrap();
        assert_eq!(replay.writes.len(), 4);
        replay.cancelled.set(false);
        replay.bad_enable = true;
        assert_eq!(
            run(&mut replay, "").unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        assert_eq!(replay.writes.last().unwrap()[6], 3);
        assert!(!replay.streaming);
    }
}
