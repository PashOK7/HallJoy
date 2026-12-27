//! Compare complete synthetic frames with the C++ MIDI tester's address
//! ordering, eight-row limit and integer bar formula. No device is opened.
#![cfg(feature = "portable-hid-catalog")]

use halljoy_mapping::{
    KEY_COUNT,
    gamepad_profile::ProfileDocument,
    midi_desktop::{Delivery, Player, Settings},
    tester_view::HeldNote,
};

#[test]
fn monitor_matches_generated_and_delivered_voices_on_every_frame() {
    // Unsorted addresses including both endpoints and equal pitches on different channels.
    let addresses = [2047u16, 0, 257, 129, 1, 1500, 128, 511, 904, 1600, 16, 77];
    let mut profile = ProfileDocument::default();
    profile.set("Midi", "Enabled", 1);
    for (i, address) in addresses.iter().enumerate() {
        profile.set("Midi", &format!("K{}", 4 + i), address + 1);
    }
    let mut player = Player::new(Settings::from_profile(&profile).unwrap());
    let mut delivery = Delivery::default();
    let mut depths = [0.; KEY_COUNT];
    let mut generated = [0u8; 2048];
    let mut sent = [false; 2048];
    let mut pending = Vec::new();
    let mut clock = 0;
    let mut tick = |keys: Option<&[f32; KEY_COUNT]>| {
        // Acknowledge the preceding frame only. The monitor must not mark
        // new attacks as sent or retain a row after the physical release.
        for msg in pending.drain(..) {
            delivery.accepted(msg);
            let index = ((msg & 15) * 128 + (msg >> 8 & 127)) as usize;
            match msg & 0xf0 {
                0x90 => sent[index] = true,
                0x80 => sent[index] = false,
                _ => {}
            }
        }
        clock += 5000;
        player.frame(keys, clock, |msg| {
            let index = ((msg & 15) * 128 + (msg >> 8 & 127)) as usize;
            match msg & 0xf0 {
                0x90 => generated[index] = (msg >> 16) as u8,
                0x80 => generated[index] = 0,
                _ => {}
            }
            pending.push(msg);
        });
        let meter = player.snapshot(&delivery);
        let mut rows = Vec::new();
        for (i, &address) in addresses.iter().enumerate() {
            let depth = keys.map_or(0., |k| k[4 + i]);
            let velocity = generated[address as usize];
            assert_eq!(velocity > 0, depth > 0.);
            if velocity == 0 { continue; }
            let pressure = (f64::from(depth) * 127.).round() as u8;
            let bar = |v| ((u32::from(v) * 255 + 63) / 127) as u8;
            rows.push(HeldNote {
                address, velocity, pressure,
                velocity_fill: bar(velocity), pressure_fill: bar(pressure),
                sent: u8::from(sent[address as usize]),
            });
        }
        rows.sort_by_key(|row| row.address);
        assert_eq!(meter.output.active as usize, sent.iter().filter(|&&s| s).count());
        assert_eq!(meter.active, rows.len());
        assert_eq!(meter.notes.count as usize, rows.len());
        rows.truncate(8);
        assert_eq!(meter.notes.visible(), rows.as_slice(), "clock={clock}");
    };
    tick(Some(&depths));
    for i in 0..addresses.len() {
        depths[4 + i] = 0.5;
        tick(Some(&depths));
    }
    for i in (0..addresses.len()).rev() {
        depths[4 + i] = 1.;
        tick(Some(&depths));
    }
    for i in [1, 4, 10, 11, 6, 3] {
        depths[4 + i] = 0.;
        tick(Some(&depths));
    }
    tick(None);
    tick(None);
}
