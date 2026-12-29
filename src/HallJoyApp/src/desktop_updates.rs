//! Check for a new release on request, and at startup or once a day if enabled.
//!
//! Both automatic checks are off until the user turns them on.
//! The request goes to one fixed HTTPS address through a program of the
//! operating system and sends no information about the computer or keyboard.
//! A second click downloads the release, and a third one replaces the program.
//! Where HallJoy may not replace itself, a button opens the release page.
use super::*;
use halljoy_mapping::{update_check::{self, Outcome, Release, Version}, update_install::{self, Failure, Method, Update}};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}, mpsc::{Receiver, TryRecvError, channel}};
use std::time::Instant;

const SECTION: &str = "Updates";
/// Off unless the user turned it on.
const AT_STARTUP: &str = "CheckAtStartup";
/// Off unless the user turned it on.
const DAILY: &str = "CheckDaily";
/// Unix time of the last request, in seconds.
const LAST_REQUEST: &str = "LastRequest";
/// The daily check looks at the clock this often, because the computer may
/// sleep or its clock may change in between.
const LOOK: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Sends one request and returns the HTTP status and body.
type Network = fn(&str) -> io::Result<(u16, Vec<u8>)>;

fn no_network(_: &str) -> io::Result<(u16, Vec<u8>)> { Err(io::ErrorKind::Unsupported.into()) }

fn unix_time() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Checking(Receiver<Outcome>),
    Done(Outcome),
    Downloading { release: Release, result: Receiver<io::Result<Update>>, cancel: Arc<AtomicBool> },
    Ready { release: Release, update: Update },
    /// Nothing was replaced. The release can be tried again.
    NotInstalled(Release),
}

/// A checked update that waits for the window to close.
static PENDING: Mutex<Option<(Release, Update)>> = Mutex::new(None);

pub(super) struct Updates {
    network: Network,
    at_startup: bool,
    daily: bool,
    last_request: Option<u64>,
    /// The last request of this process.
    requested: Option<Instant>,
    /// When the daily check looks at the clock again.
    look: Option<Instant>,
    /// The automatic check of this launch has not started yet.
    due: bool,
    /// Announce only a new version found by the automatic check.
    automatic: bool,
    state: State,
}

impl Updates {
    pub(super) fn read(global: &ProfileDocument, isolated: bool) -> Self {
        let at_startup = global.get(SECTION, AT_STARTUP) == Some("1");
        Self {
            network: if isolated { no_network } else { host::releases },
            at_startup,
            daily: global.get(SECTION, DAILY) == Some("1"),
            last_request: global.get(SECTION, LAST_REQUEST).and_then(|time| time.parse().ok()),
            requested: None,
            look: None,
            due: at_startup && !isolated,
            automatic: false,
            state: State::Idle,
        }
    }

    fn busy(&self) -> bool { matches!(self.state, State::Checking(_) | State::Downloading { .. }) }

    /// Seconds until the daily check may send a request.
    fn daily_wait(&self, now: u64) -> u64 {
        update_check::daily_wait(now, self.last_request, self.requested.map(|at| at.elapsed().as_secs()))
    }

    fn start(&mut self, ctx: &egui::Context, automatic: bool) {
        let network = self.network;
        self.requested = Some(Instant::now());
        let (send, receive) = channel();
        let wake = ctx.clone();
        let worker = std::thread::Builder::new().name("halljoy-update-check".into()).spawn(move || {
            let name = host::update_method().map_or("", host::update_file);
            let outcome = network(&update_check::request_url()).map_or(Outcome::Failed, |(status, body)| {
                update_check::evaluate(name, env!("HALLJOY_VERSION"), status, &body)
            });
            let _ = send.send(outcome);
            wake.request_repaint();
        });
        self.automatic = automatic;
        self.state = if worker.is_ok() { State::Checking(receive) } else { State::Done(Outcome::Failed) };
    }

    /// Returns a new outcome once.
    fn poll(&mut self) -> Option<Outcome> {
        let State::Checking(receive) = &self.state else { return None };
        let outcome = match receive.try_recv() {
            Ok(outcome) => outcome,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Outcome::Failed,
        };
        self.state = State::Done(outcome.clone());
        Some(outcome)
    }

    fn download(&mut self, ctx: &egui::Context, release: Release, method: Method) {
        let (send, result) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let (job, stop, wake) = (release.clone(), cancel.clone(), ctx.clone());
        let worker = std::thread::Builder::new().name("halljoy-update-download".into()).spawn(move || {
            let _ = send.send(fetch(&job, method, &|| stop.load(Ordering::Acquire)));
            wake.request_repaint();
        });
        self.state = if worker.is_ok() { State::Downloading { release, result, cancel } }
            else { State::NotInstalled(release) };
    }

    fn poll_download(&mut self) {
        let State::Downloading { release, result, .. } = &self.state else { return };
        let release = release.clone();
        self.state = match result.try_recv() {
            Err(TryRecvError::Empty) => return,
            Ok(Ok(update)) => State::Ready { release, update },
            // Stopping the download returns to the offer.
            Ok(Err(error)) if error.kind() == io::ErrorKind::Interrupted => State::Done(Outcome::Available(release)),
            _ => State::NotInstalled(release),
        };
    }
}

/// Download, compare with the published size and SHA-256, and ask for the version.
fn fetch(release: &Release, method: Method, cancelled: &dyn Fn() -> bool) -> io::Result<Update> {
    let program = release.program.as_ref().ok_or(io::ErrorKind::NotFound)?;
    let update = host::prepare_update(method)?;
    let check = || {
        host::download(&program.url, program.size, update.download(), cancelled)?;
        update_install::verify(update.download(), program.size, &program.sha256)?;
        let version = match &update {
            Update::Replace(files) => host::unpack(files, cancelled).and_then(|()| host::reported_version(&files.staged, cancelled))?,
            Update::Package(path) => host::package_version(path, cancelled)?,
        };
        if Version::parse(&version) != Some(release.version) {
            return Err(invalid("The download is a different version"));
        }
        Ok(())
    };
    match check() {
        Ok(()) => Ok(update),
        Err(error) => {
            let _ = std::fs::remove_file(update.download());
            if let Update::Replace(files) = &update { let _ = std::fs::remove_file(&files.staged); }
            Err(error)
        }
    }
}

/// Runs after the window, the engine and the settings are closed.
/// Returns true if HallJoy has been started again.
pub(super) fn install_if_requested() -> io::Result<bool> {
    let Some((release, Update::Replace(files))) = PENDING.lock().unwrap_or_else(|error| error.into_inner()).take()
        else { return Ok(false) };
    let program = release.program.as_ref().ok_or(io::ErrorKind::NotFound)?;
    // The file waited on disk. Compare it once more right before the swap.
    let result = update_install::verify(&files.download, program.size, &program.sha256)
        .and_then(|()| host::unpack(&files, &|| false)).map_err(Failure::Unchanged)
        .and_then(|()| update_install::replace(&files, host::start_updated));
    let Err(failure) = result else {
        host::finish_update(&files);
        return Ok(true);
    };
    let _ = std::fs::remove_file(&files.download);
    host::report_after_close(&explain(&failure));
    // There may be no working program under the usual name.
    if matches!(failure, Failure::NotRestored { .. }) { return Ok(false); }
    host::restart().map(|()| true)
}

fn explain(failure: &Failure) -> String {
    match failure {
        Failure::Unchanged(_) => tr("The update was not installed. HallJoy has not been changed.").to_owned(),
        Failure::Restored(_) => tr("The new version did not start. The previous version has been restored.").to_owned(),
        Failure::NotRestored { previous, .. } => tr(
            "The update failed and the previous version could not be restored. It is saved here:\n{0}")
            .replace("{0}", &previous.display().to_string()),
    }
}

fn available(found: &update_check::Release) -> String {
    tr("Version {0} is available. You have {1}.").replace("{0}", &found.version.to_string())
        .replace("{1}", env!("HALLJOY_VERSION"))
}

impl App {
    /// Save the time before a request, so that a failed one counts as well.
    fn remember_request(&mut self, now: u64) -> io::Result<()> {
        self.updates.last_request = Some(now);
        self.edit_preferences(|global| global.set(SECTION, LAST_REQUEST, now))
    }

    fn check_updates(&mut self, ctx: &egui::Context, automatic: bool) {
        if self.updates.busy() { return; }
        // One request at startup or on a click is fine without a saved time.
        let _ = self.remember_request(unix_time());
        self.updates.start(ctx, automatic);
    }

    /// Send the daily request if a day has passed. Without a saved time every
    /// restart would send one, so a failure to save it skips the request.
    fn poll_daily(&mut self, ctx: &egui::Context) {
        if !self.updates.daily || self.updates.busy() { return; }
        if let Some(rest) = self.updates.look.and_then(|at| at.checked_duration_since(Instant::now())) {
            ctx.request_repaint_after(rest);
            return;
        }
        let now = unix_time();
        // The clock was set back. Count the day from now, not from the future.
        if self.updates.last_request.is_some_and(|last| last > now) { let _ = self.remember_request(now); }
        if self.updates.daily_wait(now) == 0 && self.remember_request(now).is_ok() { self.updates.start(ctx, true); }
        self.updates.look = Some(Instant::now() + LOOK);
        ctx.request_repaint_after(LOOK);
    }

    /// Start a due automatic check and collect a finished one.
    pub(super) fn poll_updates(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.updates.due) { self.check_updates(ctx, true); }
        self.poll_daily(ctx);
        self.updates.poll_download();
        // A failed or uneventful automatic check stays silent.
        if let Some(Outcome::Available(found)) = self.updates.poll()
            && self.updates.automatic && self.notice.is_none()
        {
            self.notice = Some((false, available(&found)));
        }
    }

    pub(super) fn updates_control(&mut self, ui: &mut egui::Ui) {
        let busy = self.updates.busy();
        let offer = match &self.updates.state {
            State::Done(Outcome::Available(release)) | State::NotInstalled(release) => Some(release.clone()),
            _ => None,
        };
        ui.horizontal_wrapped(|ui| {
            let check = ui.add_enabled_ui(!busy, |ui| ui.halljoy_button(tr("Check for updates"))).inner;
            if check.clicked() { self.check_updates(ui.ctx(), false); }
            if let Some(release) = offer {
                let method = release.program.as_ref().and_then(|_| host::update_method()).filter(|_| !self.store.read_only());
                if let Some(method) = method && ui.halljoy_button(tr("Install update")).clicked() {
                    self.updates.download(ui.ctx(), release.clone(), method);
                }
                if ui.halljoy_button(tr("Open download page")).clicked() {
                    links::open(ui.ctx(), &release.page, tr("Could not open the download page."));
                }
            }
            if let State::Downloading { cancel, .. } = &self.updates.state && ui.halljoy_button(tr("Cancel")).clicked() {
                cancel.store(true, Ordering::Release);
            }
            if let State::Ready { release, update: Update::Package(path) } = &self.updates.state
                && ui.halljoy_button(tr("Install update")).clicked()
            {
                let opened = release.program.as_ref().ok_or(io::ErrorKind::NotFound.into())
                    .and_then(|program| update_install::verify(path, program.size, &program.sha256))
                    .and_then(|()| host::open_package(path));
                if opened.is_err() { self.updates.state = State::NotInstalled(release.clone()); }
            }
            if let State::Ready { release, update: update @ Update::Replace(_) } = &self.updates.state
                && ui.halljoy_button(tr("Restart and update")).clicked() && !self.shell.exiting && !self.live.stopping
            {
                *PENDING.lock().unwrap_or_else(|error| error.into_inner()) = Some((release.clone(), update.clone()));
                self.shell.exiting = true;
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
        let failed = Color32::LIGHT_RED;
        let line = match &self.updates.state {
            State::Idle => None,
            State::Checking(_) => Some((tr("Checking for updates…").to_owned(), widgets::MUTED)),
            State::Done(Outcome::Latest) => Some((tr("You have the latest version: {0}.")
                .replace("{0}", env!("HALLJOY_VERSION")), widgets::MUTED)),
            State::Done(Outcome::Available(found)) => {
                let title = if found.title.is_empty() { String::new() } else { format!("\n{}", found.title) };
                Some((format!("{}{title}\n{}", available(found), found.page), ACCENT))
            }
            State::Done(Outcome::NoRelease) => Some((tr("No published releases found.").to_owned(), widgets::MUTED)),
            State::Done(Outcome::Failed) => Some((tr(
                "Could not check for updates. Check the internet connection and try again.").to_owned(), failed)),
            State::Downloading { release, .. } => Some((tr("Downloading version {0}…")
                .replace("{0}", &release.version.to_string()), widgets::MUTED)),
            State::Ready { release, update: Update::Package(_) } => Some((
                tr("Version {0} is downloaded. Open it with Install update, then restart HallJoy.")
                    .replace("{0}", &release.version.to_string()), ACCENT)),
            State::Ready { release, .. } => Some((
                tr("Version {0} is ready. HallJoy will restart. Your settings and profiles stay as they are.")
                    .replace("{0}", &release.version.to_string()), ACCENT)),
            State::NotInstalled(_) => Some((tr("The update was not installed. HallJoy has not been changed.").to_owned(), failed)),
        };
        if let Some((text, color)) = line {
            ui.add_space(4.);
            widgets::ink_label(ui, &text, color);
        }
        ui.add_space(4.);
        let mut enabled = self.updates.at_startup;
        if ui.halljoy_check(&mut enabled, tr("Check for updates at startup")).changed() {
            let result = self.edit_preferences(|global| global.set(SECTION, AT_STARTUP, u8::from(enabled)));
            if result.is_ok() { self.updates.at_startup = enabled; }
            self.result(result);
        }
        let mut daily = self.updates.daily;
        if ui.halljoy_check(&mut daily, tr("Check once a day")).changed() {
            let result = self.edit_preferences(|global| global.set(SECTION, DAILY, u8::from(daily)));
            if result.is_ok() { (self.updates.daily, self.updates.look) = (daily, None); }
            self.result(result);
        }
        ui.add_space(12.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static REQUESTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

    /// Records a request instead of sending it, and fails like a lost network.
    fn record(url: &str) -> io::Result<(u16, Vec<u8>)> {
        REQUESTS.lock().unwrap().push(url.to_owned());
        Err(io::ErrorKind::NotConnected.into())
    }

    /// One launch of HallJoy with the saved settings of `app`.
    fn launch(app: &mut App) {
        app.updates = Updates { network: record, ..Updates::read(&app.document, false) };
    }

    /// Draw some frames and return how many requests they sent.
    fn requests(app: &mut App) -> usize {
        let ctx = egui::Context::default();
        for _ in 0..3 {
            app.poll_updates(&ctx);
            let deadline = Instant::now() + std::time::Duration::from_secs(5);
            while app.updates.busy() && Instant::now() < deadline {
                std::thread::yield_now();
                app.poll_updates(&ctx);
            }
        }
        std::mem::take(&mut *REQUESTS.lock().unwrap()).len()
    }

    #[test]
    fn requests_follow_the_settings() {
        let temp = isolated::Directory::new().unwrap();
        let mut app = temp.window().unwrap();
        let ctx = egui::Context::default();
        // An isolated window never uses the network, not even on a click.
        assert!(!app.updates.due);
        assert_eq!((app.updates.network)("").unwrap_err().kind(), io::ErrorKind::Unsupported);

        // New user: nothing is sent.
        launch(&mut app);
        assert!(!app.updates.at_startup && !app.updates.daily);
        assert_eq!(requests(&mut app), 0);
        assert!(app.document.get(SECTION, LAST_REQUEST).is_none());

        // At startup: one request per launch, and none after its failure.
        app.edit_preferences(|global| global.set(SECTION, AT_STARTUP, 1)).unwrap();
        launch(&mut app);
        assert_eq!(requests(&mut app), 1);
        assert_eq!(requests(&mut app), 0);
        assert!(app.document.get(SECTION, LAST_REQUEST).is_some());

        // Both options off: nothing at all until the button is clicked.
        app.edit_preferences(|global| global.set(SECTION, AT_STARTUP, 0)).unwrap();
        launch(&mut app);
        app.edit_preferences(|global| global.set(SECTION, LAST_REQUEST, 0)).unwrap();
        launch(&mut app);
        assert_eq!(requests(&mut app), 0);
        app.check_updates(&ctx, false);
        assert_eq!(requests(&mut app), 1);

        // Only the daily check: restarts within a day stay silent.
        app.edit_preferences(|global| global.set(SECTION, DAILY, 1)).unwrap();
        for _ in 0..3 {
            launch(&mut app);
            assert_eq!(requests(&mut app), 0);
        }
        let old = unix_time() - update_check::DAY_S;
        app.edit_preferences(|global| global.set(SECTION, LAST_REQUEST, old)).unwrap();
        launch(&mut app);
        assert_eq!(requests(&mut app), 1);
        launch(&mut app);
        assert_eq!(requests(&mut app), 0);

        // A time in the future, after the clock was set back, counts from now.
        app.edit_preferences(|global| global.set(SECTION, LAST_REQUEST, unix_time() + 400 * update_check::DAY_S)).unwrap();
        launch(&mut app);
        assert_eq!(requests(&mut app), 0);
        assert!(app.updates.last_request.unwrap() <= unix_time());
        // Windows cannot delete the folder while the window has files open in it.
        drop(app);
        temp.cleanup().unwrap();
    }

    #[test]
    fn a_saved_choice_is_kept_and_the_defaults_apply_without_one() {
        for (startup, daily, expected) in [(None, None, (false, false)), (Some("1"), Some("1"), (true, true)),
            (Some("x"), Some("x"), (false, false)),
            (Some("0"), Some("0"), (false, false))] {
            let mut doc = ProfileDocument::default();
            if let Some(value) = startup { doc.set(SECTION, AT_STARTUP, value); }
            if let Some(value) = daily { doc.set(SECTION, DAILY, value); }
            let updates = Updates::read(&doc, false);
            assert_eq!((updates.at_startup, updates.daily), expected);
            assert_eq!(updates.due, expected.0);
        }
    }

    #[test]
    fn a_failed_update_never_claims_a_restore_that_did_not_happen() {
        let error = || io::Error::from(io::ErrorKind::PermissionDenied);
        let previous = std::path::PathBuf::from("folder/HallJoy.previous.exe");
        let texts = [Failure::Unchanged(error()), Failure::Restored(error()),
            Failure::NotRestored { previous: previous.clone(), error: error() }].map(|failure| explain(&failure));
        assert!(texts[0].contains("not been changed") && texts[1].contains("has been restored"));
        assert!(texts[2].contains("could not be restored") && texts[2].ends_with(&previous.display().to_string()));
    }

    #[test]
    fn finished_and_lost_checks_are_reported_once() {
        for (sent, expected) in [(Some(Outcome::Latest), Outcome::Latest), (None, Outcome::Failed)] {
            let (send, receive) = channel();
            let mut updates = Updates { state: State::Checking(receive), ..Updates::read(&ProfileDocument::default(), true) };
            assert_eq!(updates.poll(), None);
            if let Some(outcome) = sent { send.send(outcome).unwrap(); }
            drop(send);
            assert_eq!(updates.poll(), Some(expected));
            assert_eq!(updates.poll(), None);
        }
    }
}
