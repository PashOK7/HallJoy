//! The native host returns only a local path. Profile decoding,
//! game matching and transactions are the same ones used on other systems.
use super::*;
use std::sync::mpsc::{self, TryRecvError};

enum Selection {
    Manual(Pick),
    Game(String),
    Import(String, Vec<u8>),
    Exported,
    ManualLog(Vec<u8>),
    LogSaved,
}

pub(in crate::desktop) struct FileDialog {
    profile: String,
    response: mpsc::Receiver<io::Result<Option<Selection>>>,
}

impl FileDialog {
    fn start(
        ctx: &egui::Context, profile: String,
        select: impl FnOnce() -> io::Result<Option<Selection>> + Send + 'static,
    ) -> io::Result<Self> {
        let (sender, response) = mpsc::channel();
        let wake = ctx.clone();
        std::thread::Builder::new().name("halljoy-file-dialog".into()).spawn(move || {
            let _ = sender.send(select());
            wake.request_repaint();
        })?;
        Ok(Self { profile, response })
    }
}

fn write_log(mut path: PathBuf, data: &[u8], confirmed: bool) -> io::Result<()> {
    // A native overwrite prompt only covers the exact filename it returned.
    // Appending a missing extension or typing a path never permits replacement.
    let append = path.extension().is_none();
    if append { path.set_extension("log"); }
    if !path.is_absolute() || !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("log")) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    store::write(&path, data, confirmed && !append)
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
        let owner = self.shell.owner;
        let name = profile.to_owned();
        let data = (kind == Pick::Export).then(|| self.export_data(profile)).transpose()?;
        // Resolve translated labels on the UI thread.
        let profile_filter = (locale::native("HallJoy profile (*.hjprofile)"), "*.hjprofile");
        let (title, filters) = match kind {
            Pick::Program => (locale::native("Choose the game's executable (not its launcher)"),
                vec![(locale::native("Applications (*.exe)"), "*.exe")]),
            Pick::Import => (locale::native("Import profile"), vec![profile_filter, (locale::native("All files"), "*.*")]),
            Pick::Export => (locale::native("Export profile"), vec![profile_filter]),
        };
        let dialog = FileDialog::start(ctx, profile.to_owned(), move || {
            let suggested = data.as_ref().map(|_| (name.as_str(), "hjprofile"));
            let path = match host::choose(owner, title, &filters, suggested) {
                Ok(Some(path)) => path,
                Ok(None) => return Ok(None),
                Err(e) if e.kind() == io::ErrorKind::Unsupported => return Ok(Some(Selection::Manual(kind))),
                Err(e) => return Err(e),
            };
            if !valid_extension(kind, &path) {
                return Err(invalid(filters[0].0));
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
        })?;
        self.file_dialog = Some(dialog);
        Ok(())
    }

    pub(in crate::desktop) fn save_log_as(&mut self, ctx: &egui::Context, bytes: Vec<u8>) {
        if self.file_dialog.is_some() || self.manual_log.is_some() {
            return self.result(Err(io::ErrorKind::WouldBlock.into()));
        }
        let owner = self.shell.owner;
        let title = locale::native("Save log as...");
        let filter = (locale::native("Log files (*.log)"), "*.log");
        self.start_log_save(ctx, move || {
            match host::choose(owner, title, &[filter], Some(("HallJoy", "log"))) {
                Ok(Some(path)) => {
                    write_log(path, &bytes, true)?;
                    Ok(Some(Selection::LogSaved))
                }
                Ok(None) => Ok(None),
                Err(e) if e.kind() == io::ErrorKind::Unsupported => Ok(Some(Selection::ManualLog(bytes))),
                Err(e) => Err(e),
            }
        });
    }

    fn start_log_save(&mut self, ctx: &egui::Context,
        save: impl FnOnce() -> io::Result<Option<Selection>> + Send + 'static)
    {
        match FileDialog::start(ctx, String::new(), save) {
            Ok(dialog) => self.file_dialog = Some(dialog),
            Err(error) => self.result(Err(error)),
        }
    }

    pub(in crate::desktop) fn manual_log_dialog(&mut self, ctx: &egui::Context) {
        let Some((path, _)) = &mut self.manual_log else { return };
        let mut save = false;
        let response = egui::Modal::new(egui::Id::new("log-save-path")).show(ctx, |ui| {
            widgets::label(ui, tr("Save log as..."));
            let edit = ui.add(egui::TextEdit::singleline(path)
                .desired_width((ctx.content_rect().width() - 48.).clamp(100., 480.)));
            self.typing.push(edit.id);
            ui.horizontal_wrapped(|ui| {
                save = ui.halljoy_button(tr("Save")).clicked();
                if ui.halljoy_button(tr("Cancel")).clicked() { ui.close(); }
            });
        });
        if response.should_close() {
            self.manual_log = None;
        } else if save && let Some((path, bytes)) = self.manual_log.take() {
            self.start_log_save(ctx, move || {
                write_log(PathBuf::from(path), &bytes, false)?;
                Ok(Some(Selection::LogSaved))
            });
        }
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
            Ok(Some(Selection::ManualLog(bytes))) => {
                let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
                let path = home.map(PathBuf::from).unwrap_or_default().join("HallJoy.log");
                self.manual_log = Some((path.to_string_lossy().into_owned(), bytes));
                Ok(())
            }
            Ok(Some(Selection::LogSaved)) => {
                self.notice = Some((false, tr("Log saved").into()));
                Ok(())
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

#[test]
fn log_export_preserves_profiles_and_only_replaces_confirmed_log_targets() {
    let dir = std::env::temp_dir().join(format!("halljoy-save-log-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let name = dir.join("Клавиатура 1");
    let file = name.with_extension("log");
    assert!(write_log(dir.join("settings.ini"), b"report", true).is_err());
    assert!(write_log(PathBuf::from("relative.log"), b"report", true).is_err());
    write_log(name.clone(), b"first", false).unwrap();
    assert!(write_log(name, b"other", true).is_err());
    assert!(write_log(file.clone(), b"other", false).is_err());
    assert_eq!(std::fs::read(&file).unwrap(), b"first");
    write_log(file.clone(), b"fresh", true).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"fresh");
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
