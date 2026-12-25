//! Tests of the shipping window's profile path. No hardware workers, live
//! profile directory, GUI backend, shell hooks or elevated operations.
use super::*;
use halljoy_mapping::{
    configuration_bindings::Action, gamepad_profile::CurveTarget, profile_files,
    profile_storage::SaveStep,
};
use std::fs;

fn check(ok: bool, message: &'static str) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other(message))
    }
}

fn publication(directory: &isolated::Directory) -> io::Result<()> {
    let path = directory.path.join("publication.ini");
    let original = ProfileDocument::default().bundle().map_err(invalid)?;
    let mut revision = ProfileDocument::default();
    revision.set("Input", "BlockBoundKeys", 1);
    let next = revision.bundle().map_err(invalid)?;
    profile_files::publish(&path, &original, false)?;
    for target in [
        SaveStep::Prepare,
        SaveStep::Write,
        SaveStep::Flush,
        SaveStep::Validate,
        SaveStep::Replace,
    ] {
        let mut reached = false;
        let result = profile_files::publish_checked(&path, &next, true, |step| {
            if step == target {
                reached = true;
                return Err(io::Error::other("injected pre-commit failure"));
            }
            Ok(())
        });
        check(
            reached
                && result.is_err()
                && fs::read(&path)? == original
                && fs::read_dir(&directory.path)?.count() == 1,
            "Uncommitted profile leaked",
        )?;
    }
    profile_files::publish(&path, &next, true)?;
    check(
        fs::read(&path)? == next
            && profile_files::publish(&path, &original, false).is_err()
            && fs::read(&path)? == next,
        "Profile publication or create collision",
    )?;
    println!("PROFILE_ATOMIC=PASS failure_stages=5");
    Ok(())
}

pub(crate) fn verify() -> io::Result<()> {
    let directory = isolated::Directory::new()?;
    publication(&directory)?;
    let mut app = directory.window()?;
    let store_path = directory.path.join("settings.ini");
    let mut original = app.document.clone();
    original.set("Window", "Language", "en");
    original.set("Window", "TestPreference", 404);
    original.set("Main", "VirtualGamepadsEnabled", 1);
    original.set("Midi", "Enabled", 0);
    original.set("Midi", "K4", 61);
    let actions = [Action { pad: 0, action: 8 }, Action { pad: 0, action: 9 }];
    for a in actions {
        original
            .drop_binding(0, a.action as usize, 0, 4, false, true)
            .map_err(invalid)?;
    }
    original.set_keyboard_override(4, true).map_err(invalid)?;
    original
        .set_separate_binding_curves(4, true, &actions)
        .map_err(invalid)?;
    let target = CurveTarget::Binding(4, actions[1]);
    let mut curve = original.curve_for(target).map_err(invalid)?;
    curve.invert = 1;
    original.set_curve_for(target, curve);
    app.save(original)?;
    let doc = app.store.read("Default")?;
    check(
        doc.separate_binding_curves(4)
            && doc.curve_for(target).map_err(invalid)?.invert == 1
            && doc
                .curve_for(CurveTarget::Binding(4, actions[0]))
                .map_err(invalid)?
                .invert
                == 0
            && [8, 9]
                .iter()
                .all(|i| ProfileDocument::actions(&app.configs[0], 4).any(|a| a == *i))
            && app.midi.is_none()
            && doc.get("Midi", "K4") == Some("61"),
        "Binding curves or dormant MIDI changed",
    )?;
    println!("PROFILE_BINDING_CURVES=PASS");
    let mut named = doc.clone();
    named.set("Main", "VirtualGamepadsEnabled", 0);
    named.set("Midi", "Enabled", 1);
    named.set("Window", "TestPreference", 405);
    let name = app.store.create("MIDI 🎵", &named)?;
    let path = directory
        .path
        .join(profile_files::PROFILES_DIR)
        .join(format!("{name}.settings.ini"));
    let saved = fs::read(&path)?;
    check(
        app.store.create("midi 🎵", &doc).is_err()
            && fs::read(&path)? == saved
            && app.store.create("../escape", &doc).is_err(),
        "Profile name handling",
    )?;
    let initial = fs::read(&store_path)?;
    let mut bad = named.clone();
    bad.set("Midi", "VelocityX3", 0);
    bad.set("Midi", "TouchVersion", 2);
    check(
        app.store.save(&name, &bad).is_err() && fs::read(&path)? == saved,
        "Corrupt profile overwrite",
    )?;
    // Simulate external corruption while the default is active.
    profile_files::publish(&path, &bad.serialize(), true)?;
    check(
        app.activate(name.clone()).is_err()
            && app.active == "Default"
            && app.midi.is_none()
            && fs::read(&store_path)? == initial,
        "Invalid profile switched the current document",
    )?;
    profile_files::publish(&path, &saved, true)?;
    app.names = app.store.names()?;
    app.activate(name.clone())?;
    check(
        app.active == name
            && app.midi.as_ref().is_some_and(|s| s.binding(4) == 61)
            && pad_count(&app.document) == 0
            && compiled(&app.document)?.pad_count() == 0
            && app.order().iter().any(|&(tab, _)| tab == Tab::Midi),
        "MIDI-only profile could not activate",
    )?;
    let alias = "GravaStar Mercury V75 Pro ANSI";
    let index = app
        .catalog
        .index(alias)
        .ok_or_else(|| invalid("Missing profile test layout"))?;
    let layout = app.catalog.items[index].name.clone();
    app.layout_choice(&layout)?;
    app.store.flush()?;
    check(
        fs::read(&path)? == saved
            && app.store.read("Default")?.get("Window", "TestPreference") == Some("404"),
        "Machine preference leaked into named profile",
    )?;
    app.tab = Tab::Midi;
    app.activate("Default".into())?;
    check(
        app.midi.is_none()
            && app.tab != Tab::Midi
            && pad_count(&app.document) == 1
            && compiled(&app.document)?.pad_count() == 1
            && app.catalog.items[app.layout].name == layout
            && app.document.curve_for(target).map_err(invalid)?.invert == 1
            && app.document.get("Window", "TestPreference") == Some("404"),
        "Profile restoration failed",
    )?;
    check(
        app.store.delete("Default").is_err(),
        "Active default deletion",
    )?;
    app.store.flush()?;
    drop(app);
    let store = Store::at(directory.path.clone())?;
    check(
        store.initial()? == "Default"
            && store.read(&name)?.get("Midi", "Enabled") == Some("1")
            && store.read("Default")?.get("KeyboardLayout", "PresetName") == Some(layout.as_str()),
        "Profile or layout lost on restart",
    )?;
    drop(store);
    directory.cleanup()?;
    println!("PROFILE_SWITCH=PASS rollback=1 layout=1 midi_only=1");
    Ok(())
}

#[test]
fn desktop_profile_transactions() {
    verify().unwrap();
}
