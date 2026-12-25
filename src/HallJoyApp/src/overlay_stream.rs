//! Optional single-request Browser Source transport. The initial /state and
//! the legacy /live calls share authentication, cursors and scene payloads.
//! The body is close-delimited. Each packet starts with a little-endian u32
//! body length, then a state byte and the same compact payload as /live.
use super::*;

const RESYNC: u8 = 2;
const PING: u8 = 3;

fn control(socket: &mut TcpStream, code: u8) -> io::Result<()> {
    socket.write_all(&[1, 0, 0, 0, code])
}

pub(super) fn run(socket: &mut TcpStream, shared: &Shared, origin: Option<u16>,
    (mut after, scene_id): (u64, u64), packet: &mut Vec<u8>, missed: &mut Vec<Depths>) -> io::Result<bool> {
    let (generation, scene) = shared.scene.lock()
        .map_err(|_| io::Error::other("Overlay scene unavailable."))?.clone();
    packet.clear();
    packet.extend_from_slice(concat!(
        "HTTP/1.1 200 OK\r\n",
        "Content-Type: application/octet-stream\r\n",
        "Cache-Control: no-store, no-transform\r\n",
        "X-Content-Type-Options: nosniff\r\n",
        "X-HallJoy-Stream: 1\r\n",
        "Connection: close\r\n",
    ).as_bytes());
    if let Some(port) = origin {
        write!(packet, "Access-Control-Allow-Origin: http://127.0.0.1:{port}\r\nVary: Origin\r\n")?;
    }
    packet.extend_from_slice(b"\r\n");
    // Make buffering or lack of streaming support detectable even at rest.
    packet.extend_from_slice(&[1, 0, 0, 0, PING]);
    socket.write_all(packet)?;
    if generation != scene_id {
        control(socket, RESYNC)?;
        return Ok(false);
    }
    let period = Duration::from_millis(scene.settings.refresh_ms.clamp(1, 250).into());
    missed.clear();
    missed.reserve_exact(OVERLAY_WINDOW);
    while !shared.stop.load(Relaxed) {
        let (revision, depths, sampled) = shared.updates.receive(Some(after), &shared.stop, Some(missed));
        let build = Instant::now();
        if shared.stop.load(Relaxed) { break; }
        if shared.scene.lock().map_err(|_| io::Error::other("Overlay scene unavailable."))?.0 != scene_id {
            control(socket, RESYNC)?;
            break;
        }
        if revision == after {
            control(socket, PING)?;
            continue;
        }
        after = revision;
        packet.clear();
        packet.extend_from_slice(&[0, 0, 0, 0, depths.is_some() as u8]);
        scene.compact(packet, depths.as_ref());
        if let Some(now) = &depths && missed.len() >= 2 { scene.append_taps(packet, now, missed); }
        let length = u32::try_from(packet.len() - 4).map_err(|_| io::ErrorKind::InvalidData)?;
        packet[..4].copy_from_slice(&length.to_le_bytes());
        let sent = Instant::now();
        let result = socket.write_all(packet);
        perf::server(sampled, build, sent, result.is_ok(), packet.len());
        result?;
        // Never delay an initial press behind a browser timer. Pace only an
        // active burst. When late, take the latest sample instead of catching
        // up by replaying the old ones. Larger user intervals are interruptible.
        let left = period.saturating_sub(build.elapsed());
        if left > Duration::from_millis(10) { thread::park_timeout(left); }
        else if !left.is_zero() { thread::sleep(left); }
    }
    Ok(false)
}
