//! Optional single-request Browser Source transport. The initial /state and
//! the legacy /live calls share authentication, cursors and scene payloads.
//! The body is close-delimited. Each packet starts with a little-endian u32
//! body length, then a kind byte and an absolute or negotiated sparse payload.
use super::*;

const RESYNC: u8 = 2;
const PING: u8 = 3;

// Optional kind 4 is [count: u16] [layout index, raw, mapped] * count,
// then the same tap records as kind 1. All fields are little-endian u16.
// Deltas are relative to the preceding state on this connection only.
const DELTA: u8 = 4;
const HEADER: usize = 5;

#[derive(Clone, Copy)]
struct Level {
    sample: u32,
    values: [u16; 2],
}

impl Level {
    fn sample(key: &Key, depths: &Depths) -> u32 {
        depths.get(key.hid as usize).map_or(0, |v| v.to_bits())
    }
    fn new(key: &Key, depths: &Depths) -> Self {
        Self {
            sample: Self::sample(key, depths),
            values: Scene::values(key, Some(depths)),
        }
    }
    fn write(self, packet: &mut Vec<u8>) {
        for v in self.values {
            packet.extend_from_slice(&v.to_le_bytes());
        }
    }
}

struct Changes {
    levels: Vec<Level>,
}

impl Changes {
    fn new(scene: &Scene, previous: Option<&Depths>) -> Self {
        let mut state = Self { levels: Vec::with_capacity(scene.keys.len()) };
        if let Some(depths) = previous {
            state.reset(scene, depths);
        }
        state
    }

    fn reset(&mut self, scene: &Scene, depths: &Depths) {
        self.levels.clear();
        self.levels.extend(scene.keys.iter().map(|key| Level::new(key, depths)));
    }

    fn encode(&mut self, packet: &mut Vec<u8>, scene: &Scene, depths: Option<&Depths>) {
        let Some(now) = depths else {
            // Inactive is always absolute, including on inverted curves.
            self.levels.clear();
            scene.compact(packet, None);
            return;
        };
        let n = scene.keys.len();
        if self.levels.len() == n && n != 0 {
            packet.extend_from_slice(&[0, 0]);
            let mut count = 0u16;
            for (index, (key, old)) in scene.keys.iter().zip(&mut self.levels).enumerate() {
                let sample = Level::sample(key, now);
                if old.sample == sample {
                    continue;
                }
                let before = old.values;
                old.sample = sample;
                old.values = Scene::values(key, Some(now));
                if before != old.values {
                    count += 1;
                    packet.extend_from_slice(&(index as u16).to_le_bytes());
                    old.write(packet);
                }
            }
            // Compare before appending the identical tap trailer. This also
            // keeps the original maximum body length for the browser parser.
            if packet.len() - HEADER < 4 * n {
                packet[4] = DELTA;
                packet[HEADER..HEADER + 2].copy_from_slice(&count.to_le_bytes());
                return;
            }
            packet.truncate(HEADER);
        } else {
            self.reset(scene, now);
        }
        for level in &self.levels {
            level.write(packet);
        }
    }
}

fn control(socket: &mut TcpStream, code: u8) -> io::Result<()> {
    socket.write_all(&[1, 0, 0, 0, code])
}

pub(super) fn run(socket: &mut TcpStream, shared: &Shared, origin: Option<u16>,
    (mut after, scene_id): (u64, u64), delta: bool, packet: &mut Vec<u8>, missed: &mut Vec<Depths>,
) -> io::Result<bool> {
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
    let sparse = delta && u16::try_from(scene.keys.len()).is_ok();
    if sparse {
        packet.extend_from_slice(b"X-HallJoy-Delta: 1\r\n");
    }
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
    let mut changes = sparse.then(|| Changes::new(&scene, shared.updates.baseline(after).as_ref()));
    let mut due = None;
    let mut last_packet = Instant::now();
    missed.clear();
    missed.reserve_exact(OVERLAY_WINDOW);
    while !shared.stop.load(Relaxed) {
        let (revision, depths, sampled) = shared.updates.receive_paced(
            Some(after), &shared.stop, Some(missed), due,
        );
        let build = Instant::now();
        if shared.stop.load(Relaxed) { break; }
        if shared.scene.lock().map_err(|_| io::Error::other("Overlay scene unavailable."))?.0 != scene_id {
            control(socket, RESYNC)?;
            break;
        }
        if revision == after {
            control(socket, PING)?;
            last_packet = build;
            continue;
        }
        due = Some(build + period);
        after = revision;
        packet.clear();
        packet.extend_from_slice(&[0, 0, 0, 0, depths.is_some() as u8]);
        if let Some(changes) = &mut changes {
            changes.encode(packet, &scene, depths.as_ref());
        } else {
            scene.compact(packet, depths.as_ref());
        }
        if let Some(now) = &depths && missed.len() >= 2 { scene.append_taps(packet, now, missed); }
        // A sample may be on a key outside this layout, or quantize to
        // the same pair. A complete inter-frame tap is still delivered.
        if packet[4] == DELTA && packet.len() == HEADER + 2 {
            if last_packet.elapsed() >= Duration::from_secs(1) {
                control(socket, PING)?;
                last_packet = build;
            }
            continue;
        }
        let length = u32::try_from(packet.len() - 4).map_err(|_| io::ErrorKind::InvalidData)?;
        packet[..4].copy_from_slice(&length.to_le_bytes());
        let sent = Instant::now();
        let result = socket.write_all(packet);
        perf::server(sampled, build, sent, result.is_ok(), packet.len());
        result?;
        last_packet = sent;
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use halljoy_mapping::KEY_COUNT;

    fn fixture(inverted: bool) -> Scene {
        let mut profile = ProfileDocument::default();
        profile.set("Input", "OutputCap", 500);
        profile.set("Input", "Invert", u32::from(inverted));
        let config = Config::from_document(&profile);
        Scene {
            settings: config.visual,
            keys: [4, 5, 6, 4, 0, u16::MAX, 7, 8].into_iter().map(|hid| Key {
                label: String::new(),
                hid,
                rect: [0; 4],
                notch: [0; 2],
                curve: PreviewCurve::new(&profile, profile.keyboard_curve(None).unwrap(), hid).unwrap(),
            }).collect(),
            data_page: false,
        }
    }

    fn encode(scene: &Scene, changes: &mut Changes, now: Option<&Depths>) -> Vec<u8> {
        let mut p = vec![0, 0, 0, 0, now.is_some() as u8];
        changes.encode(&mut p, scene, now);
        p
    }

    #[test]
    fn delta_handles_repeated_ids_invisible_noise_and_complete_taps() {
        let scene = fixture(false);
        let mut d = [0.; KEY_COUNT];
        let mut changes = Changes::new(&scene, Some(&d));
        d[4] = 1.;
        let packet = encode(&scene, &mut changes, Some(&d));
        assert_eq!(&packet[4..], &[DELTA, 2, 0, 0, 0, 232, 3, 244, 1, 3, 0, 232, 3, 244, 1]);
        d[4] = 0.99999;
        d[20] = 1.; // outside the layout
        let mut p = encode(&scene, &mut changes, Some(&d));
        assert_eq!(&p[4..], &[DELTA, 0, 0]);
        let mut tap = d;
        tap[5] = 1.;
        scene.append_taps(&mut p, &d, &[d, tap]);
        assert_eq!(&p[4..], &[DELTA, 0, 0, 1, 0, 232, 3, 244, 1]);
        let dense = encode(&scene, &mut changes, Some(&[0.5; KEY_COUNT]));
        assert_eq!(dense[4], 1);
        assert_eq!(dense.len(), HEADER + scene.keys.len() * 4);
    }

    #[test]
    fn delta_roundtrips_match_absolute_at_every_step() {
        for inverted in [false, true] {
            let scene = fixture(inverted);
            let mut changes = Changes::new(&scene, None);
            let mut d = [0.; KEY_COUNT];
            let mut state = vec![];
            let mut counts = [0; 5];
            for i in 0..300 {
                match i % 19 {
                    0 => d.fill(0.),
                    1 => d.fill(1.),
                    _ => d[4 + (i % 5)] = ((i * 263) % 1001) as f32 / 1000.,
                }
                let levels = (i % 17 != 3).then_some(&d);
                let packet = encode(&scene, &mut changes, levels);
                counts[packet[4] as usize] += 1;
                assert!(packet.len() <= HEADER + scene.keys.len() * 4);
                if i == 0 || i % 17 == 4 { assert_eq!(packet[4], 1); }
                if levels.is_none() { assert_eq!(packet[4], 0); }
                if packet[4] == DELTA {
                    let records = &packet[7..];
                    assert_eq!(u16::from_le_bytes([packet[5], packet[6]]) as usize * 6, records.len());
                    for record in records.chunks_exact(6) {
                        let j = u16::from_le_bytes([record[0], record[1]]) as usize * 4;
                        state[j..j+4].copy_from_slice(&record[2..]);
                    }
                } else {
                    state = packet[HEADER..].to_vec();
                }
                let mut expected = vec![];
                scene.compact(&mut expected, levels);
                assert_eq!(state, expected, "iteration {i}, inverted={inverted}");
            }
            assert!(counts[0] > 0 && counts[1] > 0 && counts[4] > 0);
        }
    }
}
