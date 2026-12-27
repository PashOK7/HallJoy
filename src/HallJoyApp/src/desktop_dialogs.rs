//! The native host returns only a local path. Profile decoding,
//! game matching and transactions are the same ones used on other systems.
use super::*;
use std::sync::mpsc::{self, TryRecvError};

enum Selection {
    Manual(Pick),
    Game(String),
    Import(String, Vec<u8>),
    Exported,
}

pub(in crate::desktop) struct FileDialog {
    profile: String,
    response: mpsc::Receiver<io::Result<Option<Selection>>>,
}

fn valid_extension(kind: Pick, path: &std::path::Path) -> bool {
    let ext = path.extension().unwrap_or_default();
    match kind {
        Pick::Program => ext.eq_ignore_ascii_case("exe") || host::native_program(path),
        Pick::Export => ext.eq_ignore_ascii_case("hjprofile"),
        Pick::Import => true, // Includes legacy INI and All files.
    }
}

impl App {
    pub(super) fn pick_native(&mut self, ctx: &egui::Context, kind: Pick, profile: &str) {
        if self.file_dialog.is_some() { return; }
        let result = self.open_file_dialog(ctx, kind, profile);
        if let Err(e) = result { self.result(Err(e)); }
    }

    fn open_file_dialog(&mut self, ctx: &egui::Context, kind: Pick, profile: &str) -> io::Result<()> {
        let (sender, response) = mpsc::channel();
        let owner = self.shell.owner;
        let wake = ctx.clone();
        let name = profile.to_owned();
        let data = (kind == Pick::Export).then(|| self.export_data(profile)).transpose()?;
        // Resolve translated labels on the UI thread.
        let text = |key| locale::plain(tr(key)).into_owned();
        let profile_filter = (text("HallJoy profile (*.hjprofile)"), "*.hjprofile");
        let (title, filters) = match kind {
            Pick::Program => (text("Choose the game's executable (not its launcher)"),
                vec![(text("Applications (*.exe)"), "*.exe")]),
            Pick::Import => (text("Import profile"), vec![profile_filter, (text("All files"), "*.*")]),
            Pick::Export => (text("Export profile"), vec![profile_filter]),
        };
        let expected = tr(if kind == Pick::Program { "Applications (*.exe)" }
            else { "HallJoy profile (*.hjprofile)" });
        std::thread::Builder::new().name("halljoy-file-dialog".into()).spawn(move || {
            let filters: Vec<_> = filters.iter().map(|(label, pattern)| (label.as_str(), *pattern)).collect();
            let select = || -> io::Result<Option<Selection>> {
                let suggested = data.as_ref().map(|_| name.as_str());
                let path = match host::choose(owner, &title, &filters, suggested) {
                    Ok(Some(path)) => path,
                    Ok(None) => return Ok(None),
                    Err(e) if e.kind() == io::ErrorKind::Unsupported => return Ok(Some(Selection::Manual(kind))),
                    Err(e) => return Err(e),
                };
                if !valid_extension(kind, &path) {
                    return Err(invalid(expected));
                }
                Ok(Some(match kind {
                    Pick::Program => Selection::Game(path.into_os_string().into_string()
                        .map_err(|_| io::ErrorKind::InvalidData)?),
                    Pick::Import => {
                        let bytes = read_profile(&path, true)?.ok_or(io::ErrorKind::NotFound)?;
                        let leaf = path.file_name().and_then(|n| n.to_str())
                            .ok_or(io::ErrorKind::InvalidData)?;
                        Selection::Import(leaf.into(), bytes)
                    }
                    Pick::Export => {
                        // Only a path returned by the native Save dialog can
                        // authorize replacement. The typed path API is create-only.
                        store::write(&path, data.as_deref().ok_or(io::ErrorKind::InvalidData)?, true)?;
                        Selection::Exported
                    }
                }))
            };
            let _ = sender.send(select());
            wake.request_repaint();
        })?;
        self.file_dialog = Some(FileDialog { profile: profile.to_owned(), response });
        Ok(())
    }

    pub(in crate::desktop) fn poll_file_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &self.file_dialog else { return };
        let outcome = match dialog.response.try_recv() {
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_secs(1));
                return;
            }
            Err(TryRecvError::Disconnected) => Err(io::ErrorKind::BrokenPipe.into()),
            Ok(value) => value,
        };
        let profile = self.file_dialog.take().unwrap().profile;
        let result = match outcome {
            Ok(None) => return,
            Ok(Some(Selection::Manual(kind))) => {
                match kind {
                    Pick::Program => self.browser.browse = true,
                    Pick::Import => self.browser.begin(Edit::Import, &profile),
                    Pick::Export => self.browser.begin(Edit::Export, &profile),
                }
                #[cfg(target_os = "macos")]
                if kind == Pick::Program { self.browser.picker = Some(FilePicker::new(ctx, kind, None)); }
                ctx.request_repaint();
                return;
            }
            Ok(Some(Selection::Game(path))) => {
                self.notice = None;
                self.assign_game(&profile, path, None, "")
            }
            Ok(Some(Selection::Import(name, data))) => {
                self.notice = None;
                self.browser.name.clear();
                self.commit_profile(Edit::Import, "", Some((name, data)))
            }
            Ok(Some(Selection::Exported)) => {
                self.notice = Some((false, tr("Profile exported").into()));
                Ok(())
            }
            Err(error) => Err(error),
        };
        if let Err(error) = result { self.result(Err(error)); }
    }
}

#[cfg(test)]
#[test]
fn game_and_save_recheck_the_selected_extension_after_dialog() {
    for (text, exe, save) in [
        ("Игры/Example.EXE", true, false), ("Game.exe.ini", false, false),
        ("Game.HJPROFILE", false, true), ("Game.exe.lnk", false, false),
        ("Game", false, false),
    ] {
        let path = std::path::Path::new(text);
        assert_eq!(valid_extension(Pick::Program, path), exe);
        assert_eq!(valid_extension(Pick::Export, path), save);
        assert!(valid_extension(Pick::Import, path));
    }
}
