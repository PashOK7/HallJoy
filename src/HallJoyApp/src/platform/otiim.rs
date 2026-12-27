//! Automatic K729 travel recovery, scoped to this reader and attachment.
//! Only run during a quiet interval. Travel is always handled first.
use super::{hidraw::{Candidate, read_raw}, hid_host::{File, lock}};
use crate::descriptor::reports;
use halljoy_mapping::nuphy::otiim::{self, Packet, Outcome, Failure};
use std::{io::{self, Write}, time::{Duration, Instant}};

const SETTLE: Duration = Duration::from_millis(450);

pub(super) struct Recovery {
    observed: Option<u8>,
    due: Option<Instant>,
    retries: u8,
    uncertain: bool,
    last_save: Option<Instant>,
}

impl Recovery {
    pub(super) fn new(now: Instant) -> Self {
        Self { observed: None, due: Some(now + SETTLE), retries: 0, uncertain: false, last_save: None }
    }

    pub(super) fn travel(&mut self) {
        self.due = None;
    }

    pub(super) fn observe(&mut self, packet: &[u8], now: Instant) {
        if self.uncertain { return; }
        if let Some(slot) = otiim::notification(packet) {
            self.observed = Some(slot);
        } else if !matches!(packet, [0xaa, 6, 0, _, 32, 0 | 64 | 128 | 192, 0, 0, ..]) {
            // A vendor profile save can clear the flag while HallJoy is open.
            // Never trigger another attempt from our own single-byte echo.
            return;
        }
        self.retries = 0;
        // Coalesce a utility repeatedly reapplying a profile. Do not start
        // a flash write loop while it is editing the keyboard.
        let mut due = now + SETTLE;
        if let Some(last) = self.last_save {
            due = due.max(last + Duration::from_secs(3));
        }
        self.due = Some(due);
    }

    fn finish(&mut self, result: Result<Outcome, Failure>, now: Instant) {
        self.due = None;
        match result {
            Ok(Outcome::Verified) => self.last_save = Some(now),
            Err(Failure::WriteUncertain | Failure::Verify) => self.uncertain = true,
            // Only retry before a write, e.g. while the utility owns the
            // interface or the firmware is still saving its slot selection.
            Err(Failure::Changed | Failure::Exchange(io::ErrorKind::WouldBlock
                | io::ErrorKind::TimedOut | io::ErrorKind::PermissionDenied)) if self.retries < 4 => {
                self.due = Some(now + SETTLE * (1 << self.retries));
                self.retries += 1;
            }
            _ => {}
        }
    }

    pub(super) fn service(&mut self, node: &Candidate, id: (u16,u16), revision: u16, cancelled: &impl Fn() -> bool) {
        let Some(due) = self.due else { return };
        if Instant::now() < due || cancelled() { return; }
        let mut stage = "open";
        let mut selector = "unread";
        let result = open(node, id).map_err(|e| Failure::Exchange(e.kind())).and_then(|mut file| {
            let mut committed = false;
            otiim::enable(id, revision, self.observed, |tx| {
                stage = match tx[1] {
                    0xf1 => "selector", 6 => "write", _ if committed => "verify", _ => "profile",
                };
                if !committed && cancelled() { return Err(io::ErrorKind::Interrupted.into()); }
                committed |= tx[1] == 6;
                let packet = transact(&mut file, tx, committed, cancelled)?;
                if tx[1] == 0xf1 {
                    selector = match &packet {
                        [0xaa,0xf1,0,_,8,0,4,0,0..=3,_,_,_,0xa2,0xa2,0xa2,0xa2,..] => "record",
                        [0xaa,0xf1,0,_,8,0,4,0,..] => "unknown_record",
                        _ => "unexpected_reply",
                    };
                }
                Ok(packet)
            }, cancelled)
        });
        #[cfg(feature="desktop")]
        super::diagnostics::otiim_event(id, revision, stage, selector, self.observed.is_some(), &result);
        self.finish(result, Instant::now());
    }
}

fn open(node: &Candidate, id: (u16,u16)) -> io::Result<File> {
    if halljoy_mapping::nuphy::otiim_layout(id.0,id.1).is_none() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let valid = |bytes: &[u8]| reports(bytes).is_some_and(|r| r.dedicated_mhub_pair());
    let file = super::host::configuration(node, id, valid)?;
    lock(&file)?;
    Ok(file)
}

fn transact(file: &mut File, tx: &Packet, committed: bool, cancelled: &impl Fn() -> bool) -> io::Result<Packet> {
    let mut wire = [0;65];
    wire[1..].copy_from_slice(tx);
    if file.write(&wire)? != wire.len() { return Err(io::ErrorKind::WriteZero.into()); }
    let end = Instant::now() + Duration::from_millis(300);
    let mut rx = [0;65];
    loop {
        let n = read_raw(file, &mut rx, end, &|| !committed && cancelled())?
            .ok_or(io::ErrorKind::TimedOut)?;
        let packet: Packet = match &rx[..n] {
            [0, payload @ ..] if payload.len() == 64 => payload.try_into().unwrap(),
            payload if payload.len() == 64 => payload.try_into().unwrap(),
            _ => return Err(io::ErrorKind::InvalidData.into()),
        };
        // Before saving, live travel or competing traffic vetoes the transaction.
        // After saving, the keyboard may already be sending travel events.
        if committed && matches!(packet[0], 0xa0 | 0xa1 | 0xa2) { continue; }
        return Ok(packet);
    }
}


#[test]
fn otiim_automatic_recovery_is_bounded_and_attachment_local() {
    let now = Instant::now();
    let mut r = Recovery::new(now);
    assert_eq!(r.due, Some(now + SETTLE));
    r.travel();
    assert!(r.due.is_none());
    let mut event = [0;64];
    event[0]=0xa1;
    event[2]=2;
    event[10]=2;
    r.observe(&event, now);
    assert_eq!(r.observed, Some(2));
    for _ in 0..4 {
        r.finish(Err(Failure::Exchange(io::ErrorKind::WouldBlock)), now);
        assert!(r.due.is_some());
    }
    r.finish(Err(Failure::Changed), now);
    assert!(r.due.is_none());
    r.observe(&[0xaa,6,0,0,1,135,0,0], now);
    assert!(r.due.is_none());
    r.observe(&[0xaa,6,0,0,32,128,0,0], now);
    assert_eq!(r.due, Some(now + SETTLE));
    r.finish(Ok(Outcome::Verified), now);
    assert!(r.due.is_none());
    r.observe(&event, now);
    assert_eq!(r.due, Some(now + Duration::from_secs(3)));
    r.finish(Err(Failure::WriteUncertain), now);
    r.observe(&event, now);
    assert!(r.due.is_none());
    assert_eq!(Recovery::new(now).observed, None);
}
