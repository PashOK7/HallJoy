//! Otiim automatic travel reporting. No user-supplied slot or raw write API.
//! See docs/current/REDRAGON_OTIIM_K729_2026-12-14.md for flash behavior.
use std::io;

pub type Packet = [u8; 64];
const STREAM: u8 = 8;
const OFFSET: usize = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    AlreadyEnabled,
    Verified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Target,
    Selector,
    Unconfirmed,
    Profile,
    Changed,
    Cancelled,
    Exchange(io::ErrorKind),
    Reply,
    WriteUncertain,
    Verify,
}

// A1 and A2 are asynchronous notifications. The slot is repeated at byte
// ten. AA A1 is a settings response, never a notification or a travel sample.
pub fn notification(p: &[u8]) -> Option<u8> {
    let p = p.strip_prefix(&[0]).unwrap_or(p);
    (p.len() == 64 && matches!(p[0], 0xa1 | 0xa2) && p[2] < 4
        && p[2] == p[10] && p[11..15] == [0; 4]).then(|| p[2])
}

fn checksum(p: &Packet) -> u8 {
    p[4..8 + usize::from(p[4])].iter().fold(0, |sum, n| sum.wrapping_add(*n))
}

fn exchange(
    io: &mut impl FnMut(&Packet) -> io::Result<Packet>,
    cmd: u8, offset: u16, size: u8, byte: u8,
) -> Result<Packet, Failure> {
    let mut tx = [0; 64];
    tx[0] = 0x55;
    tx[1] = cmd;
    tx[4] = size;
    tx[5..7].copy_from_slice(&offset.to_le_bytes());
    tx[8] = byte;
    tx[3] = checksum(&tx);
    let rx = io(&tx).map_err(|e| Failure::Exchange(e.kind()))?;
    if rx[..3] != [0xaa, cmd, 0] || rx[4..8] != tx[4..8] || rx[3] != checksum(&rx) {
        return Err(Failure::Reply);
    }
    Ok(rx)
}

fn selector(io: &mut impl FnMut(&Packet) -> io::Result<Packet>) -> Result<[u8; 4], Failure> {
    // v103 F1 reads 0x208b0 + offset. The slot mirror starts at 0x20cb0.
    // 04 returns USB identity and can itself schedule a flash save.
    let p = exchange(io, 0xf1, 0x0400, 8, 0)?;
    let record = [p[8], p[9], p[10], p[11]];
    if p[12..16] != [0xa2; 4] || !matches!(record, [0,4,0xaa,0xbb] | [0..=3,0,_,0]) {
        return Err(Failure::Selector);
    }
    Ok(record)
}

pub fn enable(
    device: (u16, u16), revision: u16, observed: Option<u8>,
    mut io: impl FnMut(&Packet) -> io::Result<Packet>,
    cancelled: impl Fn() -> bool,
) -> Result<Outcome, Failure> {
    if super::otiim_layout(device.0, device.1).is_none() || !(0x0100..=0x01fe).contains(&revision) {
        return Err(Failure::Target);
    }
    if cancelled() { return Err(Failure::Cancelled); }
    let record = selector(&mut io)?;
    let slot = record[0];
    // After power loss the saved slot may outlive the RAM selection.
    // Slot zero matches the boot path only when the mirror agrees.
    if observed.is_some_and(|v| v != slot) { return Err(Failure::Changed); }
    if slot != 0 && observed.is_none() { return Err(Failure::Unconfirmed); }
    let base = u16::from(slot) * 64;
    let mut inspect = || {
        if cancelled() { return Err(Failure::Cancelled); }
        // Firmware 103 checks the boot flag of slot zero after any change.
        if slot != 0 && exchange(&mut io, 5, 0, 32, 0)?[8] != 0x50 {
            return Err(Failure::Profile);
        }
        let reply = exchange(&mut io, 5, base, 32, 0)?;
        let mut cfg = [0; 32];
        cfg.copy_from_slice(&reply[8..40]);
        if cfg[0] != 0x50 || cfg[2..4] != [0xaa, 0xbb] {
            return Err(Failure::Profile);
        }
        Ok(cfg)
    };
    let mut cfg = inspect()?;
    if cfg[OFFSET] & STREAM != 0 { return Ok(Outcome::AlreadyEnabled); }
    if inspect()? != cfg || selector(&mut io)? != record { return Err(Failure::Changed); }
    if cancelled() { return Err(Failure::Cancelled); }
    cfg[OFFSET] |= STREAM;
    // Once submitted, never retry (including timeouts), and finish verification
    // even if the UI requests shutdown. Verification cannot issue a write.
    let ack = exchange(&mut io, 6, base + OFFSET as u16, 1, cfg[OFFSET])
        .map_err(|_| Failure::WriteUncertain)?;
    if ack[8] != cfg[OFFSET] { return Err(Failure::WriteUncertain); }
    let check = exchange(&mut io, 5, base, 32, 0).map_err(|_| Failure::WriteUncertain)?;
    if check[8..40] != cfg { return Err(Failure::Verify); }
    Ok(Outcome::Verified)
}
