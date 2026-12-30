# Tray window behavior — 2026-09-27

Owner requested independent minimize/close button behavior in Global Settings.
Two checkboxes select hide-to-tray. Both default off, preserving Windows taskbar
minimization and application exit until explicitly enabled. Close-to-tray also
applies to Alt+F4. Settings are application-wide Window preferences, atomically
saved to the base settings.ini; input profile loads do not change them. A failed
save restores the prior setting and reports the failure.

The icon exists while the main window is hidden. Click to restore, or right-click
for Open HallJoy / Exit. A second executable invocation restores the existing
window through a bounded acknowledged message instead of starting another engine.
Maximized state is preserved. No timers or polling are added for tray operation.
The existing hidden-window visibility path suspends preview/UI work; input and
gamepad processing remain active.

Hiding requires successful Shell_NotifyIcon registration. If unavailable, minimize
falls back to the taskbar and close keeps the window accessible with an error.
TaskbarCreated recreates a missing icon after Explorer restart; if that fails,
the application window is restored. Explicit tray Exit, OS session shutdown and
factory-reset restart bypass close-to-tray. Unsaved layout editor handling remains
in place before hiding/exiting.

Build tooling uses a capability window property and registered explicit-exit
message, with WM_CLOSE retained for older builds. This avoids treating an enabled
close-to-tray preference as failed shutdown. Automatic restoration remains enabled.

## Window icons, 2026-12-30

The Windows main window and layout editor now choose separate small and
large frames from the same embedded HallJoy.ico group as the tray. The
previous window path gave both sizes the 256 px PNG. WindowIcons loads
the system caption and taskbar sizes at the window DPI, with scale-down
between available frames and the original PNG as fallback. Each client
retains its own handles and replaces them on a DPI change. The tray
keeps its independent pause badge.

Automated resource checks cover the resulting bitmap dimensions and
partial alpha at 100, 125, 150, 175, 200, 250 and 300 percent. The tray
regression also compares native sizes and tests badge regeneration.

## Validation and delivery

- Production-linked profile tests PASS: preference roundtrip, profile isolation,
  atomic save failure, existing profile/layout tests and 18 startup recovery cases.
- Private-desktop Win32 test PASS: hide/restore, idempotence, maximized restoration,
  second-launch restore handshake and icon cleanup. Shell calls are injected to
  exercise Explorer restart and registration failure without changing the user's
  desktop. This is not a manual/visual Shell UI test.
- All static audits PASS. Ordinary Release build and six executable gates PASS.
- Installed build/bin/Release/x64/HallJoy.exe SHA256
  af3f6e5d62d4d7721879bb85a46848f560226f00ef1703bd647701ee267f2645.
  The build helper restored the previously running app; read-only inspection
  confirmed WasRunning=true and Normal window state.

Evidence: .local/tray-profile-20260927.log, .local/tray-static-20260927.log,
.local/tray-release-20260927.log. Backup: .local/backups/tray-20260927-*.zip.
No GitHub publication or keyboard support changes. Game profiles remain future work.

## Follow-up: tray actions and less explanatory text

Owner requested removal of the tray hint. Removed its text and reserved height.
The tray menu now adds Pause/Resume HallJoy and Start/Stop Input Overlay.
Engine actions use the existing owner transition path, are disabled during
transitions/fault, and recheck state after menu dismissal to avoid reversing a
newer state. Overlay actions use the configured port and existing server lifetime
API, persist autostart intent, and explicitly override command-line startup intent
so Stop is not undone by the watchdog. Failures restore the window and report the
server error. The retained overlay page receives state invalidation so its cached
controls match tray actions on reopening.

Extended private-desktop menu tests check action IDs, labels and enabled/disabled
states. Profile/lifecycle tests and 18 recovery scenarios PASS; engine owner,
overlay shutdown and build lifecycle static audits PASS. Ordinary Release rebuilt
with six gates and automatic app restoration. Evidence:
.local/tray-menu-profile-20260927.log and .local/tray-menu-release-20260927.log.
No publication.

## Pause icon

The confirmed Paused state adds an opaque amber badge with two dark pause bars
to the tray icon and changes the tooltip to HallJoy - Paused. Confirmed Active
restores the original icon. The previous stable indication stays during a pending
transition; clicking Pause does not prematurely claim completion. All pause/resume
entry points use the existing engine-state notification. No polling timer added.
The badge icon is generated once on demand at the system small-icon size, reused
across changes, and released with its owner. Explorer restart uses the current
status. Failed Shell icon modification attempts re-registration, or restores the
window if that also fails.

Private-desktop regression checks distinct pause icon and tooltip, duplicate-state
coalescing, Explorer restart retaining pause, and restoring the original icon on
resume. Evidence: .local/tray-pause-profile-20260927.log and
.local/tray-pause-release-20260927.log. Visual appearance remains owner-evaluated.


## 2026-11-09 — Alt+Tab window availability report

A tester reports that after switching to a game, the HallJoy window could
not be brought back while controller input still worked. The new downloads
checked for this report are copies of the earlier keyboard test logs.
No trace of the affected HallJoy session is available locally.

Focus loss cancels shortcut capture. Hide-to-tray requires an explicit
minimize/close action with the corresponding setting enabled. The normal
second launch sends a bounded request for the running main window to show.
This is a useful comparison with the taskbar and Alt+Tab. Successful
restoration demonstrates that the UI handled that request. Failure alone
can mean an unresponsive UI, a missing window or a failed activation.
Windows "Not responding" provides separate evidence about the message pump.

Triage on the affected build: record version, game and fullscreen mode,
try taskbar or the same EXE while the original process is still running,
and record whether Windows labels HallJoy "Not responding". With Enable
logging selected before reproduction, preserve the ordinary HallJoy.log
from its data folder before restarting. The ordinary log can correlate
engine and support events but does not identify a blocked UI call on its
own. No runtime diagnosis is established by the screenshot.

## Windows sign-in startup — 2026-12-02

Global settings places Start with Windows directly below the minimize-to-tray
option. The checkbox controls the current EXE registration in the current
user's Windows Run key. Registration is opt-in and independent of profiles.
For a sign-in launch HallJoy reads the saved window setting. With
minimize-to-tray enabled it adds the tray icon before showing any window
and preserves the normal or maximized restore state. If tray registration
fails, the main window opens. A delayed sign-in launch quietly exits if
HallJoy is already running. A manually launched copy still restores an
existing window.

Windows limits its Run command line to 260 characters. HallJoy quotes the
current executable path and turns an overlong command or registration failure
into an explicit settings message. If a portable EXE is moved, enable startup
from its new location to update the registration. The installer removes the
entry on uninstall only when it points at that installed executable.

[Windows Run key reference](https://learn.microsoft.com/en-us/windows/win32/setupapi/run-and-runonce-registry-keys).

The linked-image checks, isolated registry and private-desktop tray tests,
native suite and installer removal tests passed. Installed HallJoy 1.6.19.0
SHA-256 dae9f75d4a7af79623eb390ba10f728c50539db636c5a7d7fe41b63f6fa8f3b1.

## Windows notification icon after the Rust port (2026-12-28)

The C++ tray used the class icon loaded from the multi-resolution resource.
Release 1.7.1 (`be8e9a6`) already used CreateIconFromResourceEx on the
256 px desktop PNG at the system small-icon dimensions. This path was also
present on the base of PR #24 and unchanged in its preview. The ICO and PNG
are byte-identical between 1.7.1 and the local working sources. The recent
WM_SETICON change affects the taskbar, which has a separate icon.

A headless reproduction of the old Win32 conversion at 16 px matched 204
of 256 RGB pixels in the owner's report at (12, 9) exactly. Mean absolute
error on black was 1.25 levels per channel. The corresponding ready-made
16 px resource matched four pixels. The original ICO already includes
16, 24, 32, 48, 64, 72, 96, 128 and 256 px frames.

The tray worker now requests group 107 with
[LoadIconWithScaleDown](https://learn.microsoft.com/en-us/windows/win32/api/commctrl/nf-commctrl-loadiconwithscaledown)
at the system small-icon size. LoadImageW is the fallback. Rebuild the
cached pair when the size changes on settings, DPI, display or taskbar
notifications. Recreate the pause badge lazily at the same size, keep the
last valid pair if a resize fails and avoid polling.

Regression test `tray_uses_native_frames_and_rebuilds_the_pause_badge_at_new_dpi`
loads 16, 20, 24, 28, 32, 40, 48 and 16 px in sequence and reads HICON
dimensions and rendered pixels without creating a window. It compares
the standard frames against direct loads from the duplicate resource
group 108 and checks the badge, caching, failed resize and resume.

Windows working image 1.7.1.0 SHA-256 `e5edcfb1243c493699201931fef7aeef22ea2920d292f6da7834e748a49b36dd`.
`tools/build_release.ps1 -RunNativeChecks` passed (503 + 1 + 298 Rust
tests, 11 ignored). All eight non-PNG frames from 16 through 128 px
loaded from the final image match the RGB data in the source ICO at
native size. No interactive Explorer inspection. Restore information in
`.local/backups/tray-icon-20261228/manifest.json`.
