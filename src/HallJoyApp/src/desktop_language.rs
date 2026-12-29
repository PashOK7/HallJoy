use super::*;
use halljoy_mapping::language::{self, LANGUAGES};
use std::cell::Cell;

thread_local! {
    // Each desktop owns its UI thread. Worker and user-provided strings bypass lookup.
    static CURRENT: Cell<usize> = const { Cell::new(0) };
}

/// Text for the interface. Pass it through `plain` before giving it to the system.
pub(super) fn tr(key: &str) -> &str {
    scripts::text(key).unwrap_or_else(|| native(key))
}

/// A single plural suffix is not grammatical in every locale. Use the
/// translated group label with the count where the noun would change form.
pub(super) fn game_count(n: usize) -> String {
    match n {
        0 => tr("No games").to_owned(),
        1 => tr("1 game").to_owned(),
        _ => match LANGUAGES[CURRENT.get()].0 {
            "ru" | "uk" | "pl" | "ar" | "ro" | "ko" => format!("{} ({n})", tr("Games")),
            _ => format!("{n}{}", tr(" games")),
        },
    }
}

/// Keep native dialogs, clipboard data and the system tray in real Unicode.
pub(super) fn native(key: &str) -> &str {
    language::translate(CURRENT.get(), key)
}

#[path = "desktop_scripts.rs"]
mod scripts;
pub(super) use scripts::{install, plain};

const SAFE_NOTICE: &str = "Could not complete the operation. Open the log for details.";

pub(super) fn banner_text(key: &'static str) -> &'static str {
    let index = CURRENT.get();
    let safe = if language::catalog_text(index, key).is_some() { key } else { SAFE_NOTICE };
    scripts::text(safe).or_else(|| language::catalog_text(index, safe)).unwrap_or("HallJoy")
}

impl RuntimeNotice {
    pub(super) fn title(self) -> &'static str {
        use crate::platform::waiting;
        banner_text(match self {
            Self::Hint(waiting::UNSTABLE) => "Keyboard communication is unstable",
            Self::Hint(waiting::GAMEPAD) => "NuPhy: Virtual Gamepad is on",
            Self::Hint(waiting::DRIVER) => return "Razer", // brand name
            Self::Onboard(_) => "K4 HE onboard mode",
            _ => "HallJoy input or output is unavailable",
        })
    }

    pub(super) fn details(self) -> std::borrow::Cow<'static, str> {
        let template = banner_text(self.key());
        let Self::Output { slot, code } = self else { return template.into() };
        let mut detail = match slot {
            Some(slot) => template.replace("{0}", &slot.to_string()),
            None => template.to_owned(),
        };
        if let Some(code) = code {
            detail.push(' ');
            detail.push_str(&banner_text("System error {0}").replace("{0}", &code.to_string()));
        }
        detail.into()
    }
}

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

pub(super) fn initial(global: &mut ProfileDocument, store: &Store) -> io::Result<usize> {
    let saved = global.get("Window", "Language");
    // A saved choice wins even if the desktop locale subsequently changes.
    let system = if saved.is_none_or(|value| value.trim().is_empty()) {
        host::languages()
    } else {
        String::new()
    };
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
    use_language(index);
    Ok(index)
}

pub(super) fn prime(ctx: &egui::Context) {
    faces::prime(ctx, CURRENT.get());
}

pub(super) fn use_language(index: usize) {
    CURRENT.set(index);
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
                        if result.is_ok() {
                            prime(ui.ctx());
                        }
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
    use super::host::{android_languages, preferred};

    #[test]
    fn profile_counts_handle_different_plural_forms() {
        let old = CURRENT.get();
        use_language(0);
        assert_eq!(game_count(2), "2 games");
        use_language(3);
        assert_eq!(game_count(0), "Нет игр");
        assert_eq!(game_count(1), "1 игра");
        for n in [2, 5, 11, 21, 22] {
            assert_eq!(game_count(n), format!("Игры ({n})"));
        }
        use_language(old);
    }

    #[test]
    fn support_messages_require_a_translation_even_on_unknown_worker_errors() {
        use crate::platform::waiting;
        let old = CURRENT.get();
        for index in 0..LANGUAGES.len() {
            use_language(index);
            let translated = |key| language::catalog_text(index, key)
                .unwrap_or_else(|| panic!("missing translation in locale {index} for {key}"));
            for key in [SAFE_NOTICE, "Open log", "Save log as...", "Join Discord", "Copy link",
                "No supported analogue keyboard detected", "Want to help add support for your analogue keyboard?",
                "Keyboard communication is unstable", "HallJoy input or output is unavailable",
                "NuPhy: Virtual Gamepad is on", "K4 HE onboard mode", "System error {0}"] {
                assert_eq!(banner_text(key), translated(key));
            }
            for key in ["K4 HE onboard: loading profile", "K4 HE onboard: active", "K4 HE onboard: reconnecting",
                "K4 HE onboard: controller off", "K4 HE onboard: profile requires one pad and K4 keys, no mouse",
                "K4 onboard mode cannot process mouse input.",
                "HallJoy can read mouse movement. Mouse buttons and scrolling require read access to the mouse device.",
                "HallJoy needs read access to the mouse input device (/dev/input/event*).",
                "Allow HallJoy in System Settings > Privacy & Security > Input Monitoring."] {
                assert_eq!(banner_text(key), translated(key));
                if index != 0 { assert_ne!(banner_text(key), key); }
            }
            for raw in ["K4 native report not confirmed", "K4 profile activation failed (status 8)",
                "device changed", "unauthorized private path /tmp/secret (os error 5)"] {
                assert_eq!(RuntimeNotice::Hint(raw).details(), translated(SAFE_NOTICE));
            }
            for key in [waiting::GAMEPAD, waiting::DRIVER, waiting::UNSTABLE] {
                assert_eq!(RuntimeNotice::Hint(key).details(), translated(key));
                assert_ne!(RuntimeNotice::Hint(key).title(), translated(SAFE_NOTICE));
            }
            let error = RuntimeNotice::Output { slot: Some(3), code: Some(87) };
            assert_eq!(error.details(), format!("{} {}", translated(error.key()).replace("{0}", "3"),
                translated("System error {0}").replace("{0}", "87")));
            assert!(error.details().contains('3') && error.details().contains("87"));
            assert!(!error.details().contains("{0}"));
        }
        use_language(old);
    }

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
