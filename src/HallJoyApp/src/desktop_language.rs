use super::*;
use halljoy_mapping::language::{self, LANGUAGES};
use std::cell::Cell;

thread_local! {
    // Each desktop owns its UI thread. Worker and user-provided strings bypass lookup.
    static CURRENT: Cell<usize> = const { Cell::new(0) };
}

/// Text for the interface. Pass it through `plain` before giving it to the system.
pub(super) fn tr(key: &str) -> &str {
    scripts::text(key).unwrap_or_else(|| language::translate(CURRENT.get(), key))
}

#[path = "desktop_scripts.rs"]
mod scripts;
pub(super) use scripts::{install, plain, unprepared};

const HELP_DELAY: f64 = 1.8;
/// Rows of the language list that are visible at once.
const LANGUAGE_ROWS: f32 = 12.;

#[derive(Clone, Copy)]
struct Hover {
    anchor: Pos2,
    pass: u64,
    since: f64,
    language: usize,
}

impl Hover {
    fn track(old: Option<Self>, pointer: Pos2, pass: u64, now: f64, language: usize) -> Self {
        match old {
            Some(last) if last.pass.saturating_add(1) >= pass && last.language == language
                && last.since <= now && (last.anchor - pointer).abs().max_elem() <= 2. =>
                Self { pass, ..last },
            _ => Self { anchor: pointer, pass, since: now, language },
        }
    }
}

/// Mirrors UiHoverHelp. Help.* identifiers only have localized strings.
/// Keep the English UI free of raw resource keys and leave all hit regions intact.
pub(super) fn help(ui: &egui::Ui, rect: Rect, key: &'static str) {
    let language = CURRENT.get();
    if language == 0 || !ui.is_enabled() || !ui.rect_contains_pointer(rect) { return; }
    let ctx = ui.ctx();
    if egui::Popup::is_any_open(ctx) || ctx.is_using_pointer() { return; }
    let Some((pointer, now)) = ctx.input(|i| {
        if i.focused && !i.pointer.any_down() && i.raw_scroll_delta == Vec2::ZERO {
            i.pointer.hover_pos().map(|pos| (pos, i.time))
        } else { None }
    }) else { return; };
    let id = ui.id().with(("hover-help", key));
    let pass = ctx.cumulative_pass_nr();
    let hover = ctx.data_mut(|d| {
        let v = Hover::track(d.get_temp::<Hover>(id), pointer, pass, now, language);
        d.insert_temp(id, v);
        v
    });
    let wait = HELP_DELAY - (now - hover.since);
    if wait > 0. {
        ctx.request_repaint_after(Duration::from_secs_f64(wait));
        return;
    }
    let text = tr(key);
    if text == key || text.is_empty() { return; }
    egui::Area::new(id.with("panel")).order(egui::Order::Tooltip)
        .interactable(false).fixed_pos(pointer + Vec2::new(12., 22.))
        .constrain(true).show(ctx, |ui| {
            egui::Frame::new().fill(Color32::from_rgb(38,38,40)).inner_margin(6)
                .stroke(Stroke::new(1. / ctx.pixels_per_point(), BORDER)).show(ui, |ui| {
                    ui.set_max_width((ctx.content_rect().width() - 20.).clamp(1., 380.));
                    widgets::ink_label(ui, text, Color32::from_gray(235));
                });
        });
}

#[cfg(any(test, target_os = "linux"))]
fn preferred(read: impl Fn(&str) -> Option<String>) -> String {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(&read)
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    if matches!(locale.as_str(), "C" | "POSIX") {
        return String::new();
    }
    read("LANGUAGE")
        .filter(|s| !s.is_empty())
        .map_or_else(|| locale.clone(), |list| format!("{list}:{locale}"))
}

#[cfg(any(test, target_os = "android"))]
fn android_languages(tags: &str) -> String {
    tags.replace(',', ":")
}

pub(super) fn initial(global: &mut ProfileDocument, store: &Store) -> io::Result<usize> {
    let saved = global.get("Window", "Language");
    #[cfg(target_os = "linux")]
    let system = preferred(|key| std::env::var(key).ok());
    #[cfg(target_os = "macos")]
    let system = {
        let languages = objc2_foundation::NSLocale::preferredLanguages();
        (0..languages.count()).map(|i| languages.objectAtIndex(i).to_string())
            .collect::<Vec<_>>().join(":")
    };
    #[cfg(target_os = "android")]
    let system = if saved.is_none_or(|value| value.trim().is_empty()) {
        android_languages(&crate::host::preferred_languages())
    } else { String::new() };
    #[cfg(windows)]
    let system = crate::os::desktop::preferred_language();
    let index = language::select(saved, &system);
    if saved.is_none_or(|s| s.is_empty()) {
        global.set("Window", "Language", LANGUAGES[index].0);
        // Preserve a healthy legacy INI pair on first open. Its next
        // intentional edit will include this language in the bundle.
        if !store.read_only()
            && (global.get("HallJoyProfile", "BundleVersion").is_some()
                || !store.root.join("settings.ini").try_exists()?)
        {
            store.save("Default", global)?;
        }
    }
    Ok(index)
}

pub(super) fn use_language(index: usize) {
    CURRENT.with(|language| language.set(index));
    scripts::select(index);
}

#[path = "desktop_language_fonts.rs"]
pub(super) mod faces;
#[cfg(test)]
use faces::readable;

impl App {
    pub(super) fn change_language(&mut self, index: usize) -> io::Result<()> {
        let index = halljoy_mapping::settings_pages::halljoy_settings_language_v1(
            self.language as u32, index.try_into().unwrap_or(u32::MAX),
        ) as usize;
        if self.language == index { return Ok(()); }
        self.edit_preferences(|global| global.set("Window", "Language", LANGUAGES[index].0))?;
        self.language = index;
        use_language(index);
        self.pages.clear();
        Ok(())
    }

    pub(super) fn language_control(&mut self, ui: &mut egui::Ui, face: Rect) {
        let caption = face.translate(Vec2::new(0., -25.));
        widgets::caption(ui, caption, tr("Language"));
        help(ui, caption.union(face), "Help.Language");
        let width = face.width();
        let response = combo_face(ui, face, "language", scripts::name(self.language));
        combo_popup(&response, width, |ui, height| {
            egui::ScrollArea::vertical().max_height(height * LANGUAGE_ROWS).show(ui, |ui| for i in 0..LANGUAGES.len() {
                let item = combo_item(ui, height, self.language == i, scripts::name(i));
                // Open the long list at the current language.
                if self.language == i && ui.memory_mut(|m| !std::mem::replace(
                    m.data.get_temp_mut_or_default::<bool>(ui.id().with("shown")), true)) {
                    item.scroll_to_me(Some(egui::Align::Center));
                }
                if item.clicked() {
                    if self.language != i {
                        let result = self.change_language(i).map_err(|error| invalid(format!("{}\n{error}",
                        tr("Could not save the language. Your previous language is still selected."))));
                        self.result(result);
                        ui.memory_mut(|m| if let Some(id) = m.focused() { m.surrender_focus(id); });
                        ui.ctx().request_repaint();
                    }
                    ui.close();
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_waits_for_a_continuous_hover_and_tracks_the_active_language() {
        let p = Pos2::new(35.,12.);
        let first = Hover::track(None,p,10,1.,3);
        let same = Hover::track(Some(first),p + Vec2::new(1.,0.),11,2.,3);
        assert_eq!(same.since, 1.);
        assert!(2. - same.since < HELP_DELAY);
        assert_eq!(Hover::track(Some(same),p,12,3.,3).since, 1.);
        assert_eq!(Hover::track(Some(same),p,13,3.,3).since, 3.);
        assert_eq!(Hover::track(Some(same),p,12,3.,1).since, 3.);
        assert_eq!(Hover::track(Some(same),Pos2::ZERO,12,3.,3).since, 3.);
        for key in ["Help.Curve","Help.Language","Help.Layout","Help.Pause","Help.Logging",
                    "Help.Tray","Help.Reset","Help.Snap","Help.Priority","Help.Block","Help.Invert"] {
            for index in 1..LANGUAGES.len() {
                assert_ne!(language::translate(index, key), key, "{key} language {index}");
            }
        }
    }

    #[test]
    fn portable_controls_and_feedback_follow_the_language_selection() {
        for key in [
            "All",
            "Replace",
            "Choose a different layout name.",
            "Layout changed on disk. Reload it before saving.",
            "Manual layout uses the physical key positions.",
            "Automatic layout follows the keyboard's assignments.",
            "Automatic layout uses the physical key positions.",
            "No matching layout found. Choose a layout manually.",
            "Ctrl / Alt + key, F1–F24 · Esc",
            "Shortcut active only in HallJoy",
            "Select a curve preset first.",
            "HallJoy input or output is unavailable",
            "Block Bound Keys unavailable for a device. Check evdev and uinput access.",
            "Allow HallJoy in System Settings > Privacy & Security > Input Monitoring.",
            "Block Bound Keys unavailable. Check Accessibility and Input Monitoring in System Settings.",
            "macOS could not create the virtual gamepad. Check the app signature and virtual HID entitlement.",
        ] {
            for index in 1..LANGUAGES.len() {
                assert_ne!(language::translate(index, key), key, "{key}: language {index}");
            }
        }
        use_language(3);
        assert_eq!(tr("All"), "Все");
        assert_eq!(tr("Select a curve preset first."), "Сначала выберите пресет кривой.");
        use_language(0);
        assert_eq!(tr("All"), "All");
    }

    #[test]
    fn reject_invalid_faces_before_first_frame() {
        assert!(!readable(b"STARTFONT 2.1", 0));
        let fonts = egui::FontDefinitions::default();
        let fallback = fonts.font_data.get("Ubuntu-Light").unwrap();
        assert!(readable(&fallback.font, 0));
        assert!(!readable(&fallback.font, u32::MAX));
    }

    #[test]
    fn mobile_locale_list_preserves_script_region_and_order() {
        let choice = |tags: &str| language::select(None, &android_languages(tags));
        assert_eq!(choice("zh-Hans-HK,en-US"), 8);
        assert_eq!(choice("eo,zh-CN,ko-KR"), 8);
        let traditional = LANGUAGES.iter().position(|row| row.0 == "zh-TW").unwrap();
        assert_eq!(choice("zh-Hant-CN,ja-JP,en-US"), traditional);
        assert_eq!(choice("zh-TW,fr-FR"), traditional);
        assert_eq!(choice("de-AT,ja-JP"), 7);
        assert_eq!(choice(""), 0);
        assert_eq!(language::select(Some("en"), &android_languages("zh-SG")), 0);
    }

    #[test]
    fn messages_precede_format_locale_and_saved_english_wins() {
        let vars = [("LANG", "es_MX.UTF-8"), ("LC_MESSAGES", "ru_RU.UTF-8")];
        let locale = preferred(|name| vars.iter().find(|p| p.0 == name).map(|p| p.1.to_string()));
        assert_eq!(language::select(None, &locale), 3);
        assert_eq!(language::select(Some("en"), &locale), 0);
        use_language(3);
        assert_eq!(tr("Keyboard"), "Клавиатура");
        use_language(0);
        assert_eq!(tr("Keyboard"), "Keyboard");
    }
}
