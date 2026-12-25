//! MIDI check for the executable itself. No OS MIDI endpoint or profile
//! directory is opened. Messages use the byte order accepted by all sinks.
use super::super::ProfileDocument;
use super::{apply_drop, preset};
use halljoy_mapping::{
    KEY_COUNT,
    language::{LANGUAGES, translate},
    midi_desktop::{Delivery, Player, Settings},
    midi_palette::Binding,
};
use std::io;

fn check(ok: bool, what: &str) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other(format!("MIDI {what}")))
    }
}
fn settings(doc: &ProfileDocument) -> io::Result<Settings> {
    Settings::from_profile(doc).ok_or_else(|| io::Error::other("MIDI disabled in test profile"))
}
fn round_trip(doc: &ProfileDocument) -> io::Result<ProfileDocument> {
    let bytes = doc.bundle().map_err(|e| io::Error::other(e.to_string()))?;
    ProfileDocument::profile(&bytes, None).map_err(|e| io::Error::other(e.to_string()))
}

pub(crate) fn verify() -> io::Result<()> {
    attacks()?;
    piano()?;
    for language in 1..LANGUAGES.len() {
        let text = |key| translate(language, key);
        check(
            text("MIDI settings") != "MIDI settings"
                && !text("Chromatic piano").is_empty()
                && !text("Virtual Piano (88 notes)").is_empty()
                && text("{0} (unavailable)").contains("{0}"),
            "translations",
        )?;
    }
    Ok(())
}

fn attacks() -> io::Result<()> {
    let mut doc = ProfileDocument::default();
    doc.set("Midi", "Enabled", 1);
    doc.set("Midi", "K4", 61);
    let mut player = Player::new(settings(&doc)?);
    let mut output = Delivery::default();
    let mut messages = vec![];
    let mut a = [0.; KEY_COUNT];
    for (i, d) in [0., 0.1, 0.2, 0.].into_iter().enumerate() {
        a[4] = d;
        player.frame(Some(&a), 1000 + i as u64 * 5000, |m| {
            messages.push(m);
            output.accepted(m);
        });
    }
    check(
        messages == [0x243c90, 0x193ca0, 0x3c80]
            && player.meter.speed == 20000
            && player.snapshot(&output).output.active == 0,
        "measured velocity, pressure and release",
    )?;

    // Two keyboards share a note. Removing its louder owner must not release
    // the other note or discard its pressure. A one-report attack uses the
    // maximum of the curve and has no invented measured speed.
    let mut b = a;
    messages.clear();
    let mut player = Player::new(settings(&doc)?);
    player.frame_sources(Some(&a), [(1, &a), (2, &b)], None, 0, |m| messages.push(m));
    a[4] = 0.85;
    b[4] = 0.7;
    player.frame_sources(Some(&a), [(1, &a), (2, &b)], Some(1), 1000, |m| {
        messages.push(m)
    });
    player.frame_sources(Some(&a), [(1, &a), (2, &b)], Some(2), 1500, |m| {
        messages.push(m)
    });
    player.frame_sources(Some(&b), [(2, &b)], None, 2000, |m| messages.push(m));
    check(
        player.meter.active == 1 && messages == [0x7f3c90, 0x6c3ca0, 0x593ca0],
        "shared note on disconnect",
    )?;
    player.frame(None, 3000, |m| messages.push(m));
    check(
        messages.len() == 4 && messages.last() == Some(&0x3c80) && player.meter.active == 0,
        "last owner disconnect",
    )
}

fn piano() -> io::Result<()> {
    let mut doc = ProfileDocument::default();
    for (k, v) in [("Enabled", 1), ("Channel", 6), ("DepthPressure", 0)] {
        doc.set("Midi", k, v);
    }
    preset(&mut doc, true);
    let pedal = 2051 + 6;
    let original = settings(&doc)?;
    check(
        original.binding(44) == pedal
            && original.binding(225) == 2049
            && original.binding(224) == 2050,
        "piano controls",
    )?;
    check(
        apply_drop(&mut doc, 44, 58, pedal, false, false),
        "move pedal",
    )?;
    let restored = round_trip(&doc)?;
    let explicit = settings(&restored)?;
    let button = Binding::from_code(explicit.binding(58));
    check(
        settings(&doc)? == explicit
            && explicit.binding(44) == 0
            && explicit.binding(58) == pedal
            && button
                .and_then(|b| Binding::from_action(b.action()))
                .is_some_and(|b| b.code() == pedal),
        "pedal binding export",
    )?;
    let mut legacy = restored;
    legacy.remove("Midi", "ControlBindings");
    legacy.set("Midi", "Channel", 3);
    for hid in [21, 24] {
        legacy.set("Midi", &format!("ShiftK{hid}"), 2049);
    }
    let upgraded = round_trip(&legacy)?;
    let migrated = settings(&upgraded)?;
    check(
        migrated.binding(58) == 0
            && migrated.binding(44) == pedal
            && migrated.binding(225) == 2049
            && migrated.binding(224) == 2050
            && settings(&round_trip(&upgraded)?)? == migrated,
        "legacy piano migration",
    )?;
    legacy.set("Midi", "K44", 61);
    check(
        settings(&round_trip(&legacy)?)?.binding(44) == 61,
        "legacy piano replaced an existing note",
    )?;
    for s in [explicit, migrated] {
        let mut player = Player::new(s);
        let mut keys = [0.; KEY_COUNT];
        let mut events = vec![];
        let mut tick = |now, keys: &_| player.frame(Some(keys), now, |msg| events.push(msg));
        tick(1, &keys);
        keys[225] = 1.;
        tick(1000, &keys);
        for id in [21, 24, 26] {
            keys[id] = 1.;
        }
        tick(2000, &keys);
        keys.fill(0.);
        tick(3000, &keys);
        keys[224] = 1.;
        tick(4000, &keys);
        keys[13] = 1.;
        tick(5000, &keys);
        keys.fill(0.);
        tick(6000, &keys);
        for note in [56u32, 59, 64, 108] {
            check(
                events
                    .iter()
                    .filter(|&&m| m & 0xffff == (note << 8) | 0x96)
                    .count()
                    == 1
                    && events.iter().filter(|&&m| m == (note << 8) | 0x86).count() == 1,
                "QWERTY layered chord",
            )?;
        }
        check(events.len() == 8, "QWERTY spurious messages")?;
    }
    Ok(())
}

#[test]
fn midi_image_contract() {
    verify().unwrap();
}
