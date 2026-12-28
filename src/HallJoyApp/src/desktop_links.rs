//! Shared actions for the support banner, driver and overlay controls.
use super::egui;
use halljoy_mapping::support_banner_layout::DISCORD_INVITE;

#[cfg(windows)]
pub(super) fn set_owner(ctx: &egui::Context, hwnd: isize) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("shell-owner"), hwnd));
}

pub(super) fn feedback(ctx: &egui::Context, reason: &str) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("shell-feedback"), reason.to_owned()));
    ctx.request_repaint();
}

pub(super) fn take_feedback(ctx: &egui::Context) -> Option<String> {
    ctx.data_mut(|d| d.remove_temp::<String>(egui::Id::new("shell-feedback")))
}

pub(super) fn can_paste() -> bool {
    #[cfg(windows)]
    { crate::os::actions::can_paste() }
    // Clipboard providers on Wayland can only be queried on an explicit
    // paste action. Leave it available until the compositor answers.
    #[cfg(not(windows))]
    { true }
}

pub(super) fn copy(ctx: &egui::Context, text: &str) -> bool {
    let text = &*super::locale::plain(text);
    #[cfg(windows)]
    {
        let owner = ctx.data(|d| d.get_temp::<isize>(egui::Id::new("shell-owner")));
        owner.is_some_and(|hwnd| crate::os::actions::copy(hwnd, text).is_ok())
    }
    #[cfg(not(windows))]
    {
        ctx.copy_text(text.to_owned());
        true
    }
}

pub(super) fn copy_invite(ctx: &egui::Context) {
    if !copy(ctx, DISCORD_INVITE) {
        feedback(ctx, "Could not copy the Discord invite. Please try again.");
    }
}

pub(super) fn invite(ctx: &egui::Context) {
    open(ctx, DISCORD_INVITE, "Could not open the Discord invite. Please copy the link instead.");
}

pub(super) fn open(ctx: &egui::Context, url: &str, reason: &str) {
    #[cfg(windows)]
    {
        let target = url.to_owned();
        let wake = ctx.clone();
        let error = reason.to_owned();
        // Scheme resolution and launching a browser can both be slow.
        let launch = std::thread::Builder::new().name("halljoy-link".into()).spawn(move || {
            if crate::os::actions::open_link(&target).is_err() { feedback(&wake, &error); }
        });
        if launch.is_err() { feedback(ctx, reason); }
    }
    #[cfg(not(windows))]
    {
        let _ = reason;
        ctx.open_url(egui::OpenUrl::new_tab(url));
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn unavailable_clipboard_owner_never_reports_copied() {
        let ctx = egui::Context::default();
        assert!(!copy(&ctx, "http://127.0.0.1:8000/"));
        copy_invite(&ctx);
        assert!(take_feedback(&ctx).unwrap().contains("Discord"));
        assert!(take_feedback(&ctx).is_none());
    }
}
