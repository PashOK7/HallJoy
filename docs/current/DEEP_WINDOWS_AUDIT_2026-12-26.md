# Rechecking the Windows port against HallJoy 1.7.0

Started 2026-12-26. Local code and automated checks only. The owner judges visual fidelity. No publication, change of version or claim of a hardware test.

## Scope and evidence

The owner reported a missing digital indicator after the [first audit](WINDOWS_AUDIT_2026-12-26.md). The follow-up starts from the original C++ controls, their hit targets, modifier keys, settings and failure paths. A corresponding Rust symbol or translated string alone does not demonstrate working behavior. Use the actual host, shared application and mapping core. Keep later owner decisions. Fix reproducible regressions and report uncertain differences separately.

- Reference is the 20 December pre-unification snapshot, Windows 1.7.0.0, EXE SHA-256 `33d1f176783930e392f238383aab1447733d2e0f707128c552426f29227b8b13`. Consult the archived versions of the project file, overlay server, notice catalog, translations and version header where local C++ files differ.
- Start is the local Windows 1.7.1.0 build, EXE SHA-256 `495c1978875823bd4312e46b494fe39de33c9b80a59e794c960fda33ea66b249`. Its independent green digital marker, blue travel layer and localized invitation to send the support log are already present.
- The pre-edit local rollback archive contains 1,416 entries plus its manifest. The local source index covers 532 C++ headers and sources and 344 Rust files from Windows build dependencies. It identifies 316 old UI catalog entries without an identical literal in the Rust application outside the catalog. These include alternate wording, diagnostics and obsolete paths. They are search candidates only.

## Preview and Remap

- **D01. Lost fast badge move.** `keyboard_page_main.cpp` starts a drag on button down. The Rust key waited for a later drag-start event, which never arrives when motion and release share one frame. Select a badge on its owned primary press. The existing drop planner still receives the release position and its modifiers. The test rereads both endpoints from the isolated profile.
- **D02. First press on ISO Enter.** The key only became interactive after one frame of hover. Register the top and stem as two persistent hit regions, so the adjacent key retains the notch. Check direct presses on both sections and the excluded corner.
- **D03. Override cursor.** Restore the hand within the 11-unit DPI-clamped gear hit box in Configuration. The rest of the key still selects the key and starts its spin.
- All three new `desktop_parity_checks` cases failed on the initial implementation. All passed after the repair, together with the existing disk-backed Remap gesture and prediction tests. Peak commit of the compiler job was 1,378 MiB. The tests drive the real shared application with synthetic egui events.
- Inspected the C++ render order, independent travel and digital sources, Pause pulse, removal of a keyboard, model assignments, overlay card exclusion, pad and MIDI badge hit testing, swap, remove, Ctrl/Shift, direct side/wheel input and capture cancellation. Windows uses a shared Raw Input sink for the green dot. The non-Windows focused fallback cannot express every physical HID usage through egui. Reproducing the feel of the pointer or matching rasterization on a monitor is outside these checks.

## ATK RS8 Air during the audit

The owner separately approved [wired ANSI support](ATK_RS8_AIR_2026-12-26.md).
This includes the exact catalog and live status, plus a diagnostic fix for
contradictory discovery messages. This is separate from the C++ parity count.

## Curve editing and presentation

- **D04–D06. Scroll and capture.** In both editors a wheel pass over a handle
  could silently write a control weight. A stationary press did not count as
  capture. Multiple wheel notches became a single signed step. Motion with
  release in one frame could also be discarded. The first three synthetic
  interactions in \`deep26-curve-before.log\` reproduced the unintended edit,
  the missing 15% adjustment and the lost motion. Capture the owned primary
  press within 10 logical units, account for each held control-point wheel
  delta in order and track motion through release. Use the move cursor for
  both graphs. Preserve the existing single commit on release. Split Windows
  batches for rapid presses in Keyboard and Mouse as well as Remap.
- **D07. Global edit warning.** A selected key with its override off was
  labelled like a per-key edit even though changes went to Global. Restore
  the inherited-key caption from \`BuildInfoText\` on all nine languages.
- **D08. Reported extrema.** The four-value labels displayed endpoint Y
  values. Take the true plotted range from the shared graph planner for
  keyboard and mouse, including live drag previews. Reserve label space
  before the graph to avoid jumps as digits change. The two-value inherited
  caption shows only the output range.
- \`deep26-curve-fix.log\` passed the three interaction reproductions, the
  all-language non-monotone linear and weighted cases and both Windows input
  and persisted profile regressions. Compiler peak 1,432 MiB.

- **D09–D10. Stale edit target.** The C++ host selects overridden keys
  on button down and forgets the prior action on a fresh selection. Leaving
  Keyboard clears the selected HID. Both reproductions failed in Rust.
  Restore the reset on key selection, keyboard background, tab change and
  layout reassignment. Clear threshold drag state along with the key.
- **D11. Motion.** Restore the 250 ms morph on key selection from the
  displayed curve and the separate 220 ms smoothstep binding transition
  described in [the owner decision](GAMEPAD_BINDING_CURVES_2026-11-16.md).
  The retained data includes old geometry, siblings and handles. The
  transition is bounded to eight layers and cancels on geometry/DPI changes,
  edits or profile changes. Rust alpha-blends vector layers, whereas GDI+
  used a captured bitmap. Exact pixel compositing remains for owner review.
- **D12. Marker.** Match `KeySettingsPanel_MarkerSample::Visible`. An idle
  selected key keeps its marker. Global and mouse plots show one only on
  input. Use the same core marker function as the legacy host, taking the
  selected response independently of the visual morph. A transition does
  not modify the mapping engine or wait for a HID frame.
- The two failing pre-fix interaction tests and 11 related checks passed
  (`deep26-curve-scope-fix.log`, peak 1,453 MiB). Coverage includes rapid
  reselection, idle marker, profile writes, hover, scroll, resize and DPI.
  The old shortcut comment for Ctrl+Z/Ctrl+S on curves has no equivalent
  production accelerator in the reference. Keep the actual context-menu
  history and avoid adding new commands during parity work.

## Presets, global controls and reports

- **D13. Preset feedback.** Restore the new-name prompt, selected preset
  errors and recovery feedback when discarding changes. These use the
  existing translations and retain the guarded on-disk write.
- **D14. State captions.** Restore the Windows startup label and distinguish
  Pause, Resume, transitioning and restart-only states in Global settings.
- **D15. Open log.** Check the Windows shell result and use the system
  editor with a quoted path to the fixed log. Bound a pending report request
  and expose errors. The test checks the command and error mapping without
  launching an editor.
- **D16. ViGEm compatibility.** The previous wrapper returned failure
  where the original client permits a legacy readiness response. See the
  [AKKO follow-up](AKKO_5075_V5_HE_2026-11-24.md) for the narrow fallback,
  its negative tests, driver diagnostics and the limits of tester evidence.
- These changes were present in the verified local Windows build with
  SHA-256 `1d736b57acb8d3f3d02b19a779556e10752b3201da633a3e10c9062b129d0bc2`.
  The audit resumed from this image. The rollback snapshot is
  `.local/backups/parity-deep-26/resume-after-87.zip` with 1,428 files,
  relative paths, size and digest manifest, SHA-256
  `2af98171689619636d11a5387643fe7658e4a528d2660ca90d39f16d828b761d`.
  Verify the archive and current file hashes before restoring selected
  originals. Rebuild through the standard entry for any source change.

## Output under delayed device operations

- **D17. Pause.** A supervisor blocked on a device operation delayed release
  of held output even after the UI had requested pause. Invalidate the
  reader epoch and clear the mixer immediately. Keep retirement and the
  final acknowledgement asynchronous. A held Start button used to remain
  at 128 until the supervisor woke.
- **D18. Attachment.** Apply the latest requested profile before exposing
  a newly created virtual pad. Check the slot, pause and shutdown again
  under the same lock. A profile change during open used to let a stale
  Start button reach the new device on its first report.
- Both before cases failed in `deep26-pause-busy-before.log`. Seven
  related cases passed in `deep26-pause-busy-after.log`.
- **D19. Other gamepads.** The Windows IPC child used to process PnP and
  output serially. The held test driver prevented a release on the first
  pad for the entire one-second test deadline while adding the second.
  Retain one child, one ordered update ring and one outstanding control.
  Run control on its own scoped worker, lock targets individually and
  acknowledge a control only after it finishes. Includes detach as well
  as attach. Both ends of the private IPC protocol ship in the same EXE.
- `deep26-pending-before.log` reproduced the stall. Fifteen checks passed
  in `deep26-pending-after.log`. The pause scenario runs in a separate
  process to keep its global flags private. The IPC fixture uses a
  simulated driver. These tests establish ordering, not physical latency.

- **D20. Held binding edits.** With discovery or attachment in progress,
  an edit or profile activation could leave the old mapping on already
  connected Windows pads until the supervisor woke. The Windows path
  now applies the latest profile to the mixer and enqueues reports under
  its existing lock. Native creation, removal, driver calls and waits
  stay outside the UI. On the blocked-supervisor fixture, remapping
  a depressed button used to leave 128 instead of 0 on the old slot.
  The new check also remaps back while held and pauses without new HID
  input. Fourteen tests passed in `deep26-edit-held-after.log` after
  reproducing the fault in `deep26-edit-held-before.log`.

- **D21. Diagnostic retention during long sessions.** In a ten-minute
  5075 V5 TMR tester report all 512 bounded events were repeated wired
  collection counts. Record the sorted, bounded discovery state for
  the three instrumented USB pairs on changes. Retain the distinction
  between a missing and ambiguous collection. An empty inventory rearms
  the same discovery after reconnect. This does not suppress subscription
  errors, change the stream, or change the separate input history.
  The replay repeats 2,500 unchanged scans, changes counts, permutes
  enumeration, removes all devices and reconnects. Three checks passed
  in `deep26-ry-dedup.log`.
- [Akko wired board 3800](AKKO_5075_V5_HE_2026-11-24.md#wired-tmr-confirmed-2026-12-26)
  is an owner-approved support promotion. This changes the review notice
  for the verified board only. No game-specific filtering was added.

## Profile, startup and layout audit

- **D22. Remembered automatic keyboard geometry.** The old shutdown path
  saved the automatic preset in settings.ini even with a named profile.
  The port updated an in-memory document but saved only placement on exit.
  Reproduced a missing name after a clean restart with no gameplay edits
  (`deep26-layout-persist-before.log`). The normal desktop shutdown now
  merges the last recognized catalog name into the same base write, even
  if placement is unchanged. No writes in the frame loop. Manual choice,
  global profile and the distinction between cached and live layouts stay
  intact. Remember a keyboard already seen on the first snapshot and after
  enabling Automatic. Load sparse base settings with only a cache entry.
  The first test expectation assumed a legacy alias would be written
  verbatim. The catalog correctly writes the canonical name. The corrected
  test closes and reopens Default and two named-profile cases, checks the
  absence of stale assignments and verifies manual mode. Four targeted
  tests passed in `deep26-layout-persist-canonical.log`.

- **D23. Shortcut while a game has focus.** The original
  `game_profile_rules.h` holds a manual choice against the invoking
  process and title rule. The Rust desktop treated every choice like a
  click in HallJoy. A title counter update selected the game immediately.
  Store the shortcut's foreground context in memory and compare process,
  path and the current rule. A new game, another matching title rule or
  leaving and coming back still releases the hold. A UI click has no
  external anchor. No title is written to diagnostics or settings.
- **D24. Unreadable foreground process.** An existing PID alone was
  mistaken for an accessible path. Even strict focus following keeps
  the current game when the path query fails. A confirmed game exit
  still clears tracking and falls back when there is no replacement.
- **D25. Editing notification or shortcut settings.** A catalog save
  reset the game tracker, foreground watcher and Auto edit state.
  Leave them alone for metadata-only changes, rearm discovery when
  matching rules change, and retain explicit mode resets.
- `deep26-profile-focus-before.log` reproduced all three discrepancies.
  Eight checks passed in `deep26-profile-focus-ready.log`, including
  catalog reopen, external edit handling and desktop transactions.
  Foreground events here are synthetic.

**D26–D27.** The model list sorted Q12 before Q3 and an older .ini without Brand
lost its known manufacturer's category. Model comparisons now use natural digit
runs without integer conversion. All, Other and Custom remain available, the
All filter survives selection, and the empty chooser and category captions use
the translated catalog. Only exact factory or variant identities inherit a
missing brand. The combined Akko 75% preset keeps its display name on reload.
Both focused regressions failed before the change and passed afterwards
(`.local/deep26-layout-menu-before.log`, `.local/deep26-layout-menu-fix1.log`).

**D28.** Saving a copy from the editor selected it in the main window (a
reproduced change from Generic 100% ANSI to AAA Copy), or replaced an unrelated
overlay choice. The editor now saves independently. Saving the original name also
works for factory presets using a local override, without modifying the compiled
factory definition. Verified serialization, source fingerprint and content,
backup, checked publication and readback protect existing user edits. Explicit
import still activates its new layout. Eight isolated editor tests passed,
including fresh catalog reload of an override and an independent copy. See
deep26-layout-copy-before and deep26-layout-copy-fix1. New file names also use
the existing shared Windows device-name exclusion.

**D29–D30.** Compared KeyboardLayout_CreatePreset, KeyboardLayout_DeletePreset
and the layout editor's model/variant messages to the Rust desktop picker.
Restored the missing inline creation row (editor only), saved-source cloning
in the browsed brand, and deletion of one concrete model or variant. A second
click on the trash location cancels. Removal cannot target a merged alias, a
live automatic match, a different draft or the last item. A confirmed removal
backs up an existing file and restores it on failed preference commit. Factory
entries with no file return on restart. A deleted overlay selection follows
main. The main and overlay panels remain selection-only. The backup on removal
is intentional extra protection compared to the old direct deletion.
Five catalog/transaction checks and five popup checks passed using temporary
profiles and synthetic egui events (deep26-layout-catalog-fix1, deep26-layout-popup-fix1).

## Modal input ownership

**D31.** A synthetic Profiles page with a running-app list reproduced the
owner's report. A wheel step moved the list and displaced the underlying page
32 px by the next frame (deep26-running-list-before). PageScroll read raw
wheel events even after egui had handled the modal's smooth wheel delta.
It now yields wheel, thumb capture and touch panning to covering dialogs and
popups, including opening and closing passes. Only the background motion is
stopped. The running-app chooser participates in the profile dialog lifetime.
First regression run including scrolling to list limits, Escape with wheel
and scrolling after dismissal passed (deep26-running-list-fix1).

The expanded regression deep26-running-list-fix2 also passed. It starts another
wheel animation after dismissal, opens the loading dialog while it is moving,
then switches to an empty list. It covers the background outside that list,
a disabled root, previous-pass modal ownership, Page ticks and existing thumb
capture. Inline rename and the ordinary profile page remain scrollable.

## Delivery while another virtual gamepad fails

**D32.** In D19 normal attach and detach now run on the control worker, but
a failed update still dropped its target on the shared delivery thread.
Target::drop may wait again for neutral and unplug. A subprocess with an
intentionally held simulated destructor reproduced a delayed neutral on a
different slot (deep26-failed-pad-before). Failed targets now leave the
delivery slots immediately and retire via the same ordered control worker,
with capacity for one outstanding request plus one failed target per slot.
A retirement never acknowledges a parent request. A later detach/re-attach
cannot overtake cleanup. The focused run deep26-failed-pad-after passed
22 checks. Its child entry point is used by parent tests. The live bus test
remains excluded. This isolates teardown, not the failed driver call itself.

## Windows build with D01 through D32

The standard serial build with native checks completed on 26 December.
The verified release candidate and the installed local 1.7.1.0 image both
have 19,584,512 bytes and SHA-256 `b55be458e9c4d2e674dace07a45062a64aa7dcdd6df51e6b4bbc318f0c0c5205`.
The publisher restored the running application. No release was uploaded.

- The native suite, source checks and support diagnostics passed. The Rust
  run passed 490 mapping and protocol tests, one integration test and 251
  application tests. Ten entries were excluded from direct execution. Two
  serve as child processes in other tests. The others cover timing, pixel
  or display checks, physical MIDI and a live virtual controller.
- The image passed 57 tester scenarios, the required full catalog, profile
  transactions and 19 recovery scenarios with repeated startup. Its layout
  export contains 291 sources and 250 visible variants. All 116 supported
  entries passed against the post-change sheet snapshot including the
  [wired 5075 V5 TMR](AKKO_5075_V5_HE_2026-11-24.md). The 284 trial entries
  were reviewed separately. Their presence does not imply full coverage.
- The loopback server suite passed for event and stream delivery and slow
  clients. The Node 22 browser script test passed split packets, latest state,
  brief taps and fallback. Windows refused the Node child launch from the
  elevated install path. The default byte-identical verified staging image
  passed two streams and one session renewal across a server restart.
- Local logs are deep26-release1, deep26-overlay-edges1 and
  deep26-overlay-reconnect2. The tests do not measure OBS capture latency,
  the monitor or a physical keyboard.

## Second pass over desktop controls and lifecycle

A local checkpoint before changing the selector and hints contains their
sources and report. Another one precedes the Windows session handler.
Both have manifests under the local parity-deep-26 backup directory. The
first verified executable above is retained there as before-selector-hints.pe.

**D33. Profile selector.** The 1.7.0 icon menu in profiles_page.cpp had an
explicit automatic switch and a separate return action during a manual
hold. A one-profile synthetic window in Auto edit opened only two rows
instead of four (deep26-small-profile-before2). The shared desktop now
uses the placement mode for its full and compact text and the two square
buttons. The icon popup has the active profile, current on/off status,
toggle, conditional return and management commands. Returning ends the
hold without rewriting settings. Explicitly switching off persists even
during a hold. Ordinary dropdowns and Android USB access keep their roles.

**D34. Overlay input feedback.** Port and HEX fields treated a rejected
typed character like an invalid clipboard paste. The reference WM_CHAR
handler and red outline in keyboard_subpages.cpp are distinct. The same
failing run captured the paste warning for manual port input. Preserve
the rejection source through the tooltip lifetime, including committed IME
input. Invalid partial values get the original RGB 222,104,114 outline.
The tests also check valid replacement, selection history and recovery.

**D35. Layout editor help.** Restore the Key properties caption and both
localized footer hints from Layout_UpdateHintText. They follow actual
automatic spacing, including Undo. Use the existing nine-language entries.
The wrapped footer is adaptive. No claim about pixel matching on a monitor.

**D36. Windows logoff.** The reference app.cpp handled the end-session
query and confirmation separately. The Rust event loop saved placement
after ordinary exit only. The main HWND now uses a same-thread registration.
The query flushes pending writes and runs the normal layout writer without
a prompt. Failed writes retain the draft and refuse the query. A placement
error by itself cannot prevent logoff. A confirmed end bypasses Close to
tray. A cancelled end leaves the host alive. The focused tests used an
isolated conflict and retry, and messages addressed to a private message-only
HWND. They never broadcast a message or initiated a user logoff. A forced
termination or power loss still cannot guarantee a successful write.

The Windows API references are [WM_QUERYENDSESSION](https://learn.microsoft.com/en-us/windows/win32/shutdown/wm-queryendsession),
[WM_ENDSESSION](https://learn.microsoft.com/en-us/windows/win32/shutdown/wm-endsession)
and [SetWindowSubclass](https://learn.microsoft.com/en-us/windows/win32/api/commctrl/nf-commctrl-setwindowsubclass).

**D37. Profile import.** The original ImportProfile reported the name, new
assignments and skipped assignments. The Rust importer only reported skips.
Show the resolved unique name and counts after a successful transaction.
Treat a full catalog separately from a conflicting rule or invalid target.
The mixed-rule and invalid-rule tests failed before the change
(deep26-import-before). The combined run deep26-import-after passed 37 tests
including failed saves, importing twice, menu behavior, modal scrolling,
draft validation and logoff. Four display tests were excluded.

## Final Windows result for D01 through D37

The 26 December local Windows x64 build completed with native checks.
The publisher restored the application. The installed 1.7.1.0 file has
19,595,776 bytes and SHA-256 `98dbbbd1c7ce87594ea50af80b146c6baa0633959e6b687329488fcdf13200ef`,
matching the tested candidate. The local build log is `.local/deep26-release2.log`.
No GitHub release was created.

- Rust passed 490 core tests, one integration test and 259 application tests.
  Ten entries remained excluded from direct execution as described above.
  The two D31 regressions passed in this run. The list still moves and the
  page underneath stays at its starting offset, including at the list limits.
- Profile transactions, 57 image scenarios with MIDI enabled, overlay checks,
  19 recovery scenarios and repeated startup passed. The exported catalog
  matched the one verified against the updated sheet byte for byte. It
  contains 291 sources, 250 visible layouts and covers 116 supported entries.
  The 284 experimental entries remain separate.
- A static check of 22 messages used by the revised controls found all 198
  translations across nine locales with matching placeholders.

The 37 items group findings by behavior. They supplement the [original
80-item audit](WINDOWS_AUDIT_2026-12-26.md#disposition-by-original-id).
D01–D15 cover interaction, preview, curves, presets and commands. D16–D21
and D32 cover device operations, report delivery and diagnostic retention.
D22–D31 and D33–D37 cover layouts, profile selection, dialogs, field
validation, imports and session shutdown.

### Remaining differences and verification limits

- The egui and D3D11 renderer, transitions and compact tester diagnostics
  still differ from the C++ control tree, bitmap composition and individual
  backend diagnostic lines. Exact visual equivalence remains for owner review.
- Keep the 61 applicable Windows command handlers and [nine exclusions](WINDOWS_AUDIT_2026-12-26.md#reference-exclusions).
  Leave the retired UAP runtime and the reference build's disabled camera
  latency and self-test controls out of the regular application.
- Simulated delays, isolated session messages and local HTTP traffic do not
  measure an actual game or OBS capture under load. This run did not use a
  physical keyboard, a live controller slot, a DAW, RTSS or an actual Windows
  logoff. It certifies no Linux, macOS or Android package.
