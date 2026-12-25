//! Isolated real-window exercise. The UI receives a live profile mixer but
//! no background device workers, global hotkeys, tray or output drivers.
use super::*;
use std::fs;
#[cfg(test)]
#[path = "desktop_measure.rs"]
mod measure;

pub(super) struct Directory {
    pub(super) path: PathBuf,
    base: PathBuf,
}
impl Directory {
    pub(super) fn new() -> io::Result<Self> {
        let base = std::env::temp_dir().canonicalize()?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = base.join(format!("HallJoy-window-{}-{stamp:x}", std::process::id()));
        let dir = fs::DirBuilder::new();
        #[cfg(unix)]
        let dir = {
            let mut dir = dir;
            std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
            dir
        };
        dir.create(&path)?;
        Ok(Self { path, base })
    }
    pub(super) fn window(&self) -> io::Result<App> {
        let store = Store::at(self.path.clone())?;
        workspace(
            store,
            Source::Auto,
            "Default".into(),
            vec!["Default".into()],
            true,
        )
    }
    pub(super) fn cleanup(&self) -> io::Result<()> {
        let dir = self.path.canonicalize()?;
        if dir != self.path
            || dir.parent() != Some(&self.base)
            || !dir
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("HallJoy-window-"))
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        fs::remove_dir_all(dir)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        if self.path.exists() {
            let _ = self.cleanup();
        }
    }
}

/// Keep the old resize command useful on the shared renderer. Exercise
/// reference rounding and the actual application hit regions without HWNDs.
pub(crate) fn verify_resize() -> io::Result<()> {
    use halljoy_mapping::{keyboard_window_layout as window, mouse_preview, ui_scene::Rect as Area};
    let temp = Directory::new()?;
    let mut app = temp.window()?;
    app.mouse.visible = true;
    app.mouse_visibility = mouse_preview::Visibility::new(true);
    let ctx = egui::Context::default();
    configure_context(&ctx);
    let mut frames = 0;
    for dpi in [96u32, 120, 144, 192] {
        let scale = dpi as f32 / 96.;
        for ratio in [0.33f32, 0.75, 1.] {
            let px = |value: i32| {
                let physical = (value.abs() * dpi as i32 + 48) / 96 * value.signum();
                (f64::from(physical) * f64::from(ratio)).round() as i32
            };
            let transform = window::KeyTransform { dpi, scale: ratio, x: 12, y: 8 };
            let mut bounds = Area::default();
            window::halljoy_keyboard_key_rect_v1(&transform, -8, 24, 44, 37, &mut bounds);
            let (x, y) = (12 + px(-8), 8 + px(24));
            if bounds != Area::new(x, y, x + px(44).max(8), y + px(37).max(8)) {
                return Err(io::Error::other("Window DPI rounding differs"));
            }
        }
        // Match egui_winit's native display scale. A zoom change instead
        // rewrites the first frame from the preceding inner size in egui.
        for (width, height) in [(960., 840.), (450., 320.), (360., 240.), (1100., 200.),
                                (1000., 500.), (1200., 900.), (960., 840.)] {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, height))),
                ..Default::default()
            };
            input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(scale);
            let drawn = ctx.run(input, |ctx| app.draw(ctx));
            let (Some((client, actual_dpi, progress)), Some((_, keys))) =
                (app.preview_cache.regions, app.preview_cache.extent)
            else { return Err(io::Error::other("Missing preview metrics")); };
            let surface = window::preview_surface(client, dpi, keys, 1.);
            let n = app.catalog.items[app.layout].keys.len();
            if drawn.shapes.is_empty() || actual_dpi != dpi || f32::from_bits(progress) != 1.
                || drawn.pixels_per_point != scale
                || (ctx.content_rect().width() - width).abs() > 0.1
                || (client.height() - (height * scale).round() as i32).abs() > 1
                || app.key_regions.len() != n + surface.mouse.slots.len()
                || surface.housing.right > surface.mouse.body.left
                || surface.mouse.body.right > client.right
                || app.key_regions[..n].iter().any(|k| k.bounds.intersect(surface.housing) != k.bounds)
                || app.key_regions[n..].iter().zip(surface.mouse.slots).any(|(k, slot)| k.bounds != slot)
            {
                return Err(io::Error::other(format!("Stale preview at {width}x{height}, {dpi} DPI (actual {actual_dpi}, {} keys, {} expected)", app.key_regions.len(), n + surface.mouse.slots.len())));
            }
            frames += 1;
        }
    }
    app.store.flush()?;
    drop(app);
    temp.cleanup()?;
    println!("HALLJOY_RESIZE=PASS dpi=96,120,144,192 frames={frames}");
    Ok(())
}

pub(crate) fn verify_page_cache() -> io::Result<()> {
    viewport::verify_cache()?;
    println!("HALLJOY_PAGE_CACHE=PASS atlas=1 geometry=1 lifetime=1");
    Ok(())
}

#[test]
fn legacy_image_checks_cover_real_desktop_resize_and_snapshots() {
    verify_resize().unwrap();
    verify_page_cache().unwrap();
}

pub(crate) fn verify() -> io::Result<()> {
    let directory = Directory::new()?;
    let mut app = directory.window()?;
    let ctx = egui::Context::default();
    configure_context(&ctx);
    for &(tab, _) in app.order() {
        app.tab = tab;
        let view = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960., 840.))),
            ..Default::default()
        };
        let _ = ctx.run(view.clone(), |ctx| app.draw(ctx));
        let frame = ctx.run(view, |ctx| app.draw(ctx));
        if frame.shapes.is_empty()
            || app.key_regions.is_empty()
            || app.key_regions.len() != app.catalog.items[app.layout].keys.len()
        {
            return Err(io::Error::other("Incomplete desktop frame"));
        }
    }
    verify_transition(&ctx, &mut app, 60, 5.)?;
    verify_transition(&ctx, &mut app, 240, 6.)?;
    app.store.flush()?;
    drop(app);
    directory.cleanup()?;
    println!("HALLJOY_PAGE_TRANSITION=PASS hz=60,240");
    Ok(())
}

#[cfg(test)]
#[test]
fn transition_in_the_desktop_frame() {
    verify().unwrap();
}

#[cfg(test)]
#[test]
fn reverse_across_the_strip_while_resizing() {
    // Click through the normal header, then shorten the viewport in flight.
    // The camera must never reveal blank space before the first or after the
    // last page. A 24-unit gap between two visible pages is intentional.
    use egui::{Event, Id, Modifiers, PointerButton, RawInput, Shape};
    let temp = Directory::new().unwrap();
    let mut app = temp.window().unwrap();
    let ctx = egui::Context::default();
    configure_context(&ctx);
    let frame = |app: &mut App, time: f64, width: f32, event: Option<(Tab, bool)>| {
        let mut input = RawInput {
            time: Some(time),
            predicted_dt: 1. / 144.,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 840.))),
            ..Default::default()
        };
        if let Some((tab, pressed)) = event {
            let at = ctx
                .read_response(Id::new(("halljoy-tab", tab as u8)))
                .unwrap()
                .rect
                .center();
            input.events.push(Event::PointerMoved(at));
            input.events.push(Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        ctx.run(input, |ctx| app.draw(ctx))
    };
    for (time, start, end, reverse) in [
        (1., Tab::Remap, Tab::Profiles, Tab::Overlay),
        (2., Tab::Profiles, Tab::Remap, Tab::Configuration),
    ] {
        app.tab = start;
        let _ = frame(&mut app, time - 0.02, 960., None);
        let _ = frame(&mut app, time - 0.01, 960., Some((end, true)));
        let _ = frame(&mut app, time, 960., Some((end, false)));
        assert!(app.tab == end);
        let _ = frame(&mut app, time + 0.137, 960., Some((reverse, true)));
        let click = time + 0.144;
        let result = frame(&mut app, click, 960., Some((reverse, false)));
        assert!(app.tab == reverse);
        assert!(
            result
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Callback(_)))
        );
        for (i, width) in [920., 800., 550., 423., 603., 867., 960.]
            .into_iter()
            .enumerate()
        {
            let now = click + (i + 1) as f64 * 0.016;
            let _ = frame(&mut app, now, width, None);
            let (body, scale) = app.pages.bounds.unwrap();
            let span = body.width() * scale;
            let gap = 24. * scale;
            let plan = app
                .tab_indicator
                .frame(now, 0.016, span, gap, app.order().len())
                .unwrap();
            let covered: f32 = plan
                .visible_pages()
                .map(|(_, x)| (x + span).min(span) - x.max(0.))
                .sum();
            assert!(
                span - covered <= gap + 0.001,
                "lost {}px of {span}",
                span - covered
            );
        }
        let rest = frame(&mut app, click + 0.201, 960., None);
        assert!(app.tab == reverse && app.pages.bounds.is_none());
        assert!(
            !rest
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Callback(_)))
        );
    }
}

/// Drive the normal tab header and composited page strip. This runs inside
/// the delivered binary without opening a window, drivers or a real profile.
fn verify_transition(ctx: &egui::Context, app: &mut App, hz: u32, start: f64) -> io::Result<()> {
    use egui::{Event, Modifiers, PointerButton, RawInput, Shape};
    let attempt = |app: &mut App, offset: f64, events| {
        let input = RawInput {
            time: Some(start + offset),
            predicted_dt: 1. / hz as f32,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960., 840.))),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| app.draw(ctx))
    };
    let frame = |app: &mut App, n: i32, events| attempt(app, f64::from(n) / f64::from(hz), events);
    app.tab = Tab::Remap;
    let _ = frame(app, -2, vec![]);
    let target = Tab::Configuration;
    let pos = ctx
        .read_response(egui::Id::new(("halljoy-tab", target as u8)))
        .ok_or_else(|| io::Error::other("Missing keyboard tab"))?
        .rect
        .center();
    let button = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let _ = frame(app, -1, vec![Event::PointerMoved(pos), button(true)]);
    let duration = (hz / 5) as i32;
    let mut filtered = 0;
    for n in 0..=duration + 1 {
        // An extra draw at 99 ms misses Present. The retry 1 ms later still
        // needs a full display interval since the last accepted 60 Hz frame.
        app.pages.presentation_seconds = if hz == 60 && n == 6 {
            let _ = attempt(app, 0.099, vec![]);
            1. / 60.
        } else {
            0.
        };
        let out = frame(app, n, if n == 0 { vec![button(false)] } else { vec![] });
        let mut passes = out.shapes.iter().filter_map(|s| match &s.shape {
            Shape::Callback(c) => Some((c, s.clip_rect)),
            _ => None,
        });
        let pass = passes.next();
        if app.tab != target
            || passes.next().is_some()
            || ((n == 0 || n >= duration) && pass.is_some())
            || (n > duration && app.pages.bounds.is_some())
        {
            return Err(io::Error::other(
                "Tab transition did not start or finish cleanly",
            ));
        }
        let Some((callback, clip)) = pass else {
            if n == duration / 2 {
                return Err(io::Error::other("Missing mid-transition page filter"));
            }
            continue;
        };
        filtered += 1;
        if callback.rect != clip || Some(clip) != app.pages.bounds.map(|b| b.0) {
            return Err(io::Error::other("Page filter outside the content viewport"));
        }
        // D3D carries the filter object directly. Check its weights independently
        // of the camera calculation. GL is a closure, tested via EGL readback.
        #[cfg(windows)]
        if n == duration / 2 {
            let filter = callback
                .callback
                .downcast_ref::<super::blur::Blur>()
                .ok_or_else(|| io::Error::other("Wrong page filter callback"))?;
            let stride = (clip.width() + 24.) * ctx.pixels_per_point();
            let expected = (stride * 9.375 * 0.175 / hz as f32).min(48.);
            let actual = filter.measured_sigma();
            if !actual.is_finite() || (actual - expected).abs() > 0.05 * expected {
                return Err(io::Error::other(format!(
                    "Page filter at {hz} Hz: {actual} vs {expected}"
                )));
            }
        }
    }
    if filtered * 10 < duration * 7 {
        return Err(io::Error::other("Page filter missing from moving frames"));
    }
    Ok(())
}

/// Same scene, HTTP parser, origin checks, tokens and shutdown path as the
/// live browser source. Never load a user's profile or attach a device.
#[cfg(windows)]
pub(crate) fn verify_overlay(port: u16) -> io::Result<()> {
    use overlay_transport::{Config, Scene, Server};
    use std::io::Read;
    use windows_sys::Win32::{
        Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType},
        System::Console::{GetStdHandle, STD_INPUT_HANDLE},
    };
    // SAFETY: query only. The inherited control pipe remains owned by stdio.
    if port == 0 || unsafe { GetFileType(GetStdHandle(STD_INPUT_HANDLE)) } != FILE_TYPE_PIPE {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let profile = ProfileDocument::default();
    let layout = Catalog::stock()
        .find(|item| item.name == crate::layouts::DEFAULT)
        .ok_or_else(|| invalid("missing stock overlay layout"))?;
    let scene = Scene::new(Config::from_document(&profile).visual, &layout, &profile)?;
    // Only the isolated verification process has this inherited test pipe.
    // 1 and 0 exercise a Space press and release without touching any device.
    let changes = std::sync::Arc::new(crate::platform::OverlayUpdates::default());
    let mut depths = [0.; halljoy_mapping::KEY_COUNT];
    changes.attach(Some(depths));
    let server = Server::start(port, scene, changes.clone())?;
    let mut command = [0u8];
    let mut pipe = io::stdin().lock();
    let end = loop {
        match pipe.read(&mut command) {
            Ok(1) if matches!(command[0], b'0' | b'1') => {
                depths[44] = if command[0] == b'1' { 1. } else { 0. };
                changes.publish(Some(depths));
            }
            result => break result,
        }
    };
    server.stop()?;
    match end {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(e) => Err(e),
    }
}

/// Exercise the regular startup transaction on a private, pre-created test
/// tree. Never pass these arguments into the interactive engine or migration.
#[cfg(windows)]
pub(crate) fn startup(args: Vec<std::ffi::OsString>) -> io::Result<()> {
    use halljoy_mapping::profile_storage::SaveStep;
    use std::os::windows::fs::MetadataExt;
    let denied = || io::Error::from(io::ErrorKind::PermissionDenied);
    if !matches!(args.len(), 6 | 7)
        || args[0] != "--halljoy-test-data-root"
        || args[2] != "--halljoy-test-legacy-root"
        || args[1] != args[3]
        || args[4] != "--halljoy-test-forbid-backend-init"
        || args[5] != "--halljoy-test-profile-startup-only"
    {
        return Err(denied());
    }
    let fail = match args.get(6).map(|s| s.to_str().unwrap_or_default()) {
        None => None,
        Some("--halljoy-test-persistence-failure-prepare") => Some(SaveStep::Prepare),
        Some("--halljoy-test-persistence-failure-write") => Some(SaveStep::Write),
        Some("--halljoy-test-persistence-failure-flush") => Some(SaveStep::Flush),
        Some("--halljoy-test-persistence-failure-validate") => Some(SaveStep::Validate),
        Some("--halljoy-test-persistence-failure-replace") => Some(SaveStep::Replace),
        _ => return Err(denied()),
    };
    let path = PathBuf::from(&args[1]);
    let root = path.canonicalize()?;
    let suite = root.parent().ok_or_else(denied)?;
    let name = suite
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(denied)?;
    if !path.is_absolute()
        || suite.parent() != Some(std::env::temp_dir().canonicalize()?.as_path())
        || !(name.starts_with("HallJoyRecovery-") || name.starts_with("HJProfileTest-"))
        || root.join(".factory-reset").try_exists()?
    {
        return Err(denied());
    }
    // Never follow a junction, symlink or other reparse point in a fixture.
    let mut pending = vec![root.clone()];
    let mut visited = 0;
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            visited += 1;
            if visited > 1024 || entry.metadata()?.file_attributes() & 0x400 != 0 {
                return Err(denied());
            }
            if entry.file_type()?.is_dir() {
                pending.push(entry.path());
            }
        }
    }
    let store = Store::at(root)?;
    let mut injected = false;
    let active = store.initial_checked(|step| {
        if fail == Some(step) {
            injected = true;
            return Err(io::Error::other("Injected profile save failure"));
        }
        Ok(())
    })?;
    if injected != fail.is_some() || injected && !store.read_only() {
        return Err(io::Error::other(
            "Failure did not reach the recovery transaction",
        ));
    }
    let mut global = store.read("Default")?;
    locale::initial(&mut global, &store)?;
    let document = if active == "Default" {
        global
    } else {
        store.read(&active)?
    };
    compiled(&document)?;
    store.flush()?;
    println!("PROFILE_STARTUP=PASS read_only={}", store.read_only());
    Ok(())
}
