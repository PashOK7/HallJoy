use super::*;
use halljoy_mapping::language::{self, LANGUAGES};
use std::cell::Cell;

thread_local! {
    // Each desktop owns its UI thread. Worker and user-provided strings bypass lookup.
    static CURRENT: Cell<usize> = const { Cell::new(0) };
}

pub(super) fn tr(key: &str) -> &str {
    CURRENT.with(|language| language::translate(language.get(), key))
}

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

pub(super) fn initial(global: &mut ProfileDocument, store: &Store) -> io::Result<usize> {
    let saved = global.get("Window", "Language");
    let index = language::select(saved, &preferred(|key| std::env::var(key).ok()));
    if saved.is_none_or(|s| s.is_empty()) {
        global.set("Window", "Language", LANGUAGES[index].0);
        if !store.read_only() { store.save("Default", global)?; }
    }
    Ok(index)
}

pub(super) fn use_language(index: usize) {
    CURRENT.with(|language| language.set(index));
}

// Match installed CJK fonts once, including the face index of a collection.
// Fontconfig also returns bitmap fonts, nonzero collection indices and named
// instances. Validate with the exact parser used by epaint before set_fonts.
fn readable(bytes: &[u8], index: u32) -> bool {
    ab_glyph::FontRef::try_from_slice_and_index(bytes, index).is_ok()
}
pub(super) fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let primary = caption_bytes().filter(|bytes| readable(bytes, 0));
    if let Some(bytes) = primary {
        let name = "halljoy-desktop".to_owned();
        fonts.font_data.insert(
            name.clone(),
            std::sync::Arc::new(egui::FontData::from_static(bytes)),
        );
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, name);
    }
    let mut files = std::collections::HashSet::new();
    for lang in ["ko", "ja", "zh-cn"] {
        let Ok(found) = std::process::Command::new("fc-match")
            .args([
                "-s",
                "--format=%{file}\t%{index}\t%{lang}\n",
                &format!("sans-serif:lang={lang}"),
            ])
            .output()
        else {
            continue;
        };
        if !found.status.success() {
            continue;
        }
        let Ok(output) = String::from_utf8(found.stdout) else {
            continue;
        };
        for entry in output.lines() {
            let mut fields = entry.split('\t');
            let Some(path) = fields.next() else { continue };
            let Some(index) = fields.next().and_then(|n| n.parse::<u32>().ok()) else {
                continue;
            };
            if !fields
                .next()
                .is_some_and(|tags| tags.split('|').any(|item| item == lang))
            {
                continue;
            }
            // A selected pan-CJK font usually covers the other languages too.
            if files.contains(path) {
                break;
            }
            let Ok(bytes) = std::fs::read(path) else {
                continue;
            };
            if !readable(&bytes, index) {
                continue;
            }
            let mut data = egui::FontData::from_owned(bytes);
            data.index = index;
            let name = format!("halljoy-{lang}");
            fonts
                .font_data
                .insert(name.clone(), std::sync::Arc::new(data));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push(name);
            files.insert(path.to_owned());
            break;
        }
    }
    if primary.is_some() || !files.is_empty() {
        ctx.set_fonts(fonts);
        ctx.request_repaint();
    }
}

impl App {
    pub(super) fn change_language(&mut self, index: usize) -> io::Result<()> {
        let index = halljoy_mapping::settings_pages::halljoy_settings_language_v1(
            self.language as u32, index.try_into().unwrap_or(u32::MAX),
        ) as usize;
        if self.language == index { return Ok(()); }
        let mut global = self.store.read("Default")?;
        global.set("Window", "Language", LANGUAGES[index].0);
        self.store.save("Default", &global)?;
        if self.active == "Default" {
            self.document.set("Window", "Language", LANGUAGES[index].0);
        }
        self.language = index;
        use_language(index);
        self.pages.clear();
        Ok(())
    }

    pub(super) fn language_control(&mut self, ui: &mut egui::Ui, face: Rect) {
        widgets::caption(ui, face.translate(Vec2::new(0., -25.)), tr("Language"));
        let width = face.width();
        let response = combo_face(ui, face, "language", LANGUAGES[self.language].1);
        combo_popup(&response, width, |ui, height| {
            for (i, &(_, name)) in LANGUAGES.iter().enumerate() {
                if combo_item(ui, height, self.language == i, name).clicked() {
                    if self.language != i {
                        let result = self.change_language(i);
                        self.result(result);
                        ui.memory_mut(|m| if let Some(id) = m.focused() { m.surrender_focus(id); });
                        ui.ctx().request_repaint();
                    }
                    ui.close();
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_invalid_faces_before_first_frame() {
        assert!(!readable(b"STARTFONT 2.1", 0));
        let fonts = egui::FontDefinitions::default();
        let fallback = fonts.font_data.get("Ubuntu-Light").unwrap();
        assert!(readable(&fallback.font, 0));
        assert!(!readable(&fallback.font, u32::MAX));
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
