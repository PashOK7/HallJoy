# Windows C++ to Rust audit • 2026-12-26

This is the disposition of the 80 observations in the [original audit](WINDOWS_CPP_RUST_AUDIT_2026-12-25.md). It covers the local Windows x64 application based on 1.7.1.0. No publication or version change. Earlier checkpoints describe the [first fixes](WINDOWS_PARITY_FIXES_2026-12-25.md) and [overlay recovery, picker, tester and MIDI checks](WINDOWS_PARITY_AFTER_1.7.1_2026-12-26.md). The count is an index of findings, not a measure of visual fidelity or hardware reliability.

## New changes

- HJ-38 and HJ-41. The Windows host uses a separate viewport for licenses, with section navigation, read-only text, Ctrl+C, Escape, Close and system close. It routes child input by viewport identity. The Windows layout editor asks before overwriting or losing changes with an owned asynchronous task dialog. Cancel is the default. Unknown responses do not authorize a write. If the OS cannot create the dialog, the original question remains available inline. The same save and reread code handles both routes. The native task dialog uses the Windows theme. This differs from the original custom dialog.
- HJ-42. Preserve factory switch geometry below 18. Ordinary keys retain the original interactive floor. Resizing cannot make an already compact part narrower than its starting dimension. Once enlarged, use Undo to restore an earlier narrow dimension. Loading and saving existing layouts remains compatible down to eight units.
- HJ-45. Keychron FAR and stock travel now expose the decoder's actual saturation value after a complete round, including a negotiated maximum. HJO1 stays on its own 16-bit route. The tester never infers a raw scale from VID/PID alone. A saturation value is neither a step count nor a calibration measurement.
- HJ-55. Restore independent upper and lower threshold grips, the original tie break and a 12-unit point selection radius. Curve hits prefer the nearest visible point, then the current selection on a tie. Percentages use the shared single-click numeric field. The monitor derives sent flags from the same output instance after releasing the mixer. Preserve the existing dash for the unavailable historical loss counter. Current capacity losses have different semantics.
- HJ-58–60. Retain the single-producer order and reserve the selected row until driver acknowledgement. Only return skipped capacity early. An old head no longer causes fresh intermediate motion to disappear. Retain the four-slot separation, zero, sign, direction, button and multi-axis boundaries. The 256-row bound still fails closed if no safe progress is possible. A redraw that cannot get a current snapshot keeps the prior view, including Tester, and requests repaint after 2 ms. The mixer no longer waits for either MIDI output lock when producing the UI snapshot. This does not make all mixer operations lock-free.
- HJ-61. Start measurement at the sensor callback before waiting for the mixer. The Windows pad child aggregates successful changes using the age at enqueue plus the selected row's queue and driver duration. The private ring format has a new version. The browser server measures to completion of a successful socket write. Scene-only refreshes and initial requests have no new acquisition. The 40 ms short-tap expiry still uses publish time. No additional key, binding or device identity is recorded.

## How to interpret latency

Compare `output.vigem sensor_updates`, `max_sensor_to_driver_us`, `late_sensor` and `overlay.server sensor_samples`, `max_sensor_to_send_us`. They share the acquisition boundary. They sample different subsets of events and aggregate independently. Never subtract their maxima to infer relative delay. Browser receive-to-paint and first-change-to-paint counters start in the browser clock. None measures game input consumption, panel scanout, OBS composition or encoding. An OBS source loaded before the earlier page update needs one refresh to pick up the embedded script.

## Disposition by original ID

The last column names a relevant regression test, script or source file. Each is a way to locate the evidence. File references identify reviewed paths and do not imply a live run. The acceptance boundaries after the table apply even when a test passed.

| ID | Current behavior or disposition | Evidence |
| --- | --- | --- |
| HJ-01 | Windows game selection uses an owned, asynchronous system dialog and validates the chosen executable. | `native_filters_keep_unicode_and_only_save_can_replace` |
| HJ-02 | The shell provides drive selection and an address bar. | [dialogs.rs](../../src/HallJoyWindows/src/dialogs.rs) |
| HJ-03 | Navigation, search and folder controls come from the system picker. | [dialogs.rs](../../src/HallJoyWindows/src/dialogs.rs) |
| HJ-04 | System folder rows replace the custom Windows list. | [dialogs.rs](../../src/HallJoyWindows/src/dialogs.rs) |
| HJ-05 | The former hand-built list limit does not apply to the Windows dialog. | [dialogs.rs](../../src/HallJoyWindows/src/dialogs.rs) |
| HJ-06 | Selection and file access errors leave the current binding intact. Windows handles inaccessible folders. | [dialogs.rs](../../src/HallJoyWindows/src/dialogs.rs) |
| HJ-07 | Apply a validated executable immediately. Selection does not launch the game. | [desktop_profiles.rs](../../src/HallJoyApp/src/desktop_profiles.rs) |
| HJ-08 | New game rules use the leaf name. Existing path-specific rules retain their scope on title edits. | [desktop_profiles.rs](../../src/HallJoyApp/src/desktop_profiles.rs) |
| HJ-09 | The shared picker offers running and recent applications. | [desktop_profiles.rs](../../src/HallJoyApp/src/desktop_profiles.rs) |
| HJ-10 | Deduplicate visible window paths, with title ordering. | `application_menu_is_title_sorted_and_deduplicates_visible_paths` |
| HJ-11 | Import accepts All files and uses the bounded profile reader. | `native_filters_keep_unicode_and_only_save_can_replace` |
| HJ-12 | Save suggests the profile name and defaults to .hjprofile. | `native_filters_keep_unicode_and_only_save_can_replace` |
| HJ-13 | System export asks before replacement. The typed path API remains create-only. | [dialogs.rs](../../src/HallJoyWindows/src/dialogs.rs) |
| HJ-14 | Create, duplicate, rename and delete go through the profile transaction path. | `desktop_profile_transactions` |
| HJ-15 | The nonactivating notification follows the foreground monitor, including when minimized. Check its position in a game separately. | [profile_notice.rs](../../src/HallJoyWindows/src/profile_notice.rs) |
| HJ-16 | The Windows event worker watches foreground and title changes. | [focus.rs](../../src/HallJoyWindows/src/focus.rs) |
| HJ-17 | Use cached local application icons with a fallback. | `icon_extraction_skips_remote_files_and_non_executables` |
| HJ-18 | Match non-ASCII names with Unicode case conversion. | [desktop_profiles.rs](../../src/HallJoyApp/src/desktop_profiles.rs) |
| HJ-19 | Body text uses the proportional atlas and Segoe UI when available. | `body_and_editor_use_the_same_font_and_keep_dpi_rounded_widths` |
| HJ-20 | Body and field lettering share faces. Keycaps retain fitted captions. | [desktop_fonts.rs](../../src/HallJoyApp/src/desktop_fonts.rs) |
| HJ-21 | Shared text metrics cover the transition between label and editor. | `body_and_editor_use_the_same_font_and_keep_dpi_rounded_widths` |
| HJ-22 | Bounds, wrapping, ellipses and native DPI changes have numeric coverage. | `scaled_restore_respects_physical_origin_frame_and_monitor_bounds` |
| HJ-23 | Invalidate coverage on focus or geometry changes. Cancel lost capture. Foreground game and popup stacking need a real session. | `a_focus_or_geometry_change_never_waits_for_the_slow_probe` |
| HJ-24 | Reject size or DPI mismatches before drawing and presenting. Retain the last accepted frame on queue pressure. RTSS presentation remains a display check. | `capacity_grows_in_blocks_and_trims_only_when_idle` |
| HJ-25 | Check reversal during resize and measure the transition filter. Screen appearance is owner-reviewed. | `reverse_across_the_strip_while_resizing` |
| HJ-26 | Guard the reset and tray menu keyboard paths. Cancel stale assignment gestures. | [prompts.rs](../../src/HallJoyWindows/src/prompts.rs) |
| HJ-27 | Pause is centered on the keyboard. Tab positions stay fixed. | `pause_is_centered_on_keyboard_and_resume_does_not_move_the_tabs` |
| HJ-28 | The compact housing keeps a Resume target. | `pause_is_centered_on_keyboard_and_resume_does_not_move_the_tabs` |
| HJ-29 | Retire readers before acknowledging pause. Startup and resume are distinct phases. | `release_is_acknowledged_only_after_the_old_reader_stops` |
| HJ-30 | Bounded service retries use monotonic deadlines. Explicit Resume preempts the wait. | `six_retries_use_monotonic_time_then_wait_for_explicit_resume` |
| HJ-31 | Global settings use the current phase and allow explicit recovery. | [desktop_panels.rs](../../src/HallJoyApp/src/desktop_panels.rs) |
| HJ-32 | The tray worker keeps both icons and restores registration after Explorer restarts. | `amber_badge_preserves_uncovered_pixels_at_tray_sizes` |
| HJ-33 | A short analog command wakes even a hidden window. | `short_analog_commands_wake_even_a_hidden_window_and_never_replay_after_edits` |
| HJ-34 | Track successful registrations and prevent a second command from cross-source echoes. | [desktop_shortcuts.rs](../../src/HallJoyApp/src/desktop_shortcuts.rs) |
| HJ-35 | Limit assignment capture to applicable keys. Preserve separate modifier sides. | [desktop_shortcuts.rs](../../src/HallJoyApp/src/desktop_shortcuts.rs) |
| HJ-36 | The installer requires an explicit choice and a validated embedded asset. No live install. | `only_explicit_driver_buttons_may_launch_anything` |
| HJ-37 | A reset has a native confirmation with a safe default. Verify neutralization with isolated data. | [desktop_factory.rs](../../src/HallJoyApp/src/desktop_factory.rs) |
| HJ-38 | Show licenses in a separate Windows viewport. Retain read-only selection, copying and the embedded fallback. | `separate_license_viewport_handles_escape_and_system_close` |
| HJ-39 | Reset search and focus on reopening. Preserve model and variant scope. | `model_search_focus_is_requested_only_when_opened_and_reopening_resets_it` |
| HJ-40 | The editor title follows locale, preset and dirty state. | [desktop_editor.rs](../../src/HallJoyApp/src/desktop_editor.rs) |
| HJ-41 | Windows uses a separate owned task dialog for overwrite or unsaved changes. Cancel is the default. Preserve the first pending intent and fall back inline if unavailable. | `native_prompt_keeps_the_original_intent_on_repeated_close` |
| HJ-42 | Interactive resizing stops at 18 units for ordinary keys. Preserve smaller existing geometry without permitting further shrinkage. | `compact_switch_movement_preserves_factory_width` |
| HJ-43 | Surface link and clipboard errors instead of showing unconditional success. | [desktop_links.rs](../../src/HallJoyApp/src/desktop_links.rs) |
| HJ-44 | Evaluate connection warnings per attachment. Idle, unplug and an unproved reader alone are insufficient. | `short_drops_are_per_attachment_and_removal_cannot_latch_a_banner` |
| HJ-45 | Separate actual mappings from layout counts. Report proven A0 and negotiated Keychron ranges. Unknown encodings remain normalized. | `tester_uses_negotiated_travel_even_for_identical_usb_ids` |
| HJ-46 | Keep press and release positions through redraws. Lost capture cancels remapping. | `rapid_remap_keeps_press_and_release_targets_and_discards_lost_capture` |
| HJ-47 | Process wheel, button, modifier and release events in order. | `release_position_and_first_side_button_follow_event_order` |
| HJ-48 | Keep separate binding curves and the graded response marker. | [desktop.rs](../../src/HallJoyApp/src/desktop.rs) |
| HJ-49 | Refuse conflicting presets and stale replacements. Confirm deletion against the specific file. | `preset_conflicts_readonly_state_and_concurrent_changes_preserve_the_originals` |
| HJ-50 | Require current onboard proof, profile fit, lifecycle and a single eligible port. | `onboard_request_rechecks_proof_and_lifecycle_when_committing` |
| HJ-51 | Mouse binding ownership survives focus changes and holds. The preview uses the same presentation clock. | `held_buttons_keep_their_first_route_until_release` |
| HJ-52 | Keep displacement, return and sensitivity independent of section animation. | [desktop_panels.rs](../../src/HallJoyApp/src/desktop_panels.rs) |
| HJ-53 | Preserve paired down/up ownership across focus and pause. Test aliases and modifier sides. | [mod.rs](../../src/HallJoyApp/src/platform/mod.rs) |
| HJ-54 | The piano map covers all 88 notes on the selected channel. Keep layer and sustain ownership. | `piano_covers_all_notes_and_moves_controls` |
| HJ-55 | Restore upper and lower threshold handles and direct numeric editing. Pick the nearest visible curve point. Verify sparse attacks and the held-note monitor. | `both_travel_handles_are_reachable_at_one_pixel` |
| HJ-56 | Clean up a failed destination before retrying. Do not replay expired attacks. Physical port loss still needs a device. | `missing_port_and_failed_release_cleanup_only_the_old_handle_and_reopen` |
| HJ-57 | Request input worker priority and QoS locally. No process-wide elevation. | `input_priority_is_local_to_worker` |
| HJ-58 | Reclaim skipped rows before a potentially slow send. Keep the selected row until delivery. A full queue of irreducible events still stops safely. | `stalled_queue_returns_capacity_and_retains_every_fresh_sample` |
| HJ-59 | Only stale interior motion is eligible. Keep fresh positions, direction changes, zeroes, taps and slot boundaries. | `delayed_stick_preserves_extrema_releases_and_short_taps` |
| HJ-60 | Skip a busy render snapshot and retry after 2 ms. Defer MIDI output locks until after releasing the mixer. | `redraw_defers_when_a_sensor_owns_the_mixer` |
| HJ-61 | Use one acquisition origin for the successful driver return and server write. These endpoints exclude the game and OBS compositor. | `acquisition_follows_the_published_sample_only` |
| HJ-62 | Test replacement, suspend and identity handling with fixtures. Device-specific sleep and receiver behavior remain physical checks. | `hot_swap_between_scans_only_invalidates_the_replaced_port` |
| HJ-63 | Consume stream updates independently of display callbacks. | [overlay_latency.cjs](../../tools/tests/overlay_latency.cjs) |
| HJ-64 | Publish complete reports using a bounded atomic history. Readers never take the mixer. | `readers_never_mix_different_frames_or_miss_the_final_release` |
| HJ-65 | Submit changed gamepad frames before waking overlay consumers. Unbound depth changes still wake the overlay. | `overlay_wakes_on_unbound_space_and_release_without_a_ui_frame` |
| HJ-66 | Bound client slots and wake tokens. A slow reader cannot stall the publisher. | `publisher_can_wrap_while_every_loopback_receiver_is_suspended` |
| HJ-67 | The canvas redraws affected keys and invalidates caches on scene changes. Run the page tests for draw counts. | [overlay_latency.cjs](../../tools/tests/overlay_latency.cjs) |
| HJ-68 | Recover short excursions within a 64-report window. Reject stale or incomplete history. | `tap_history_survives_a_busy_frame_but_rejects_stale_edges` |
| HJ-69 | Keep source choice and smoothing explicit. Measure earliest and latest pending changes separately. Game versus OBS presentation remains unmeasured. | [overlay_latency.cjs](../../tools/tests/overlay_latency.cjs) |
| HJ-70 | Resynchronize after disconnect, clear stale levels and restore streaming after fallback. | [overlay_reconnect.cjs](../../tools/tests/overlay_reconnect.cjs) |
| HJ-71 | Report bounded anonymous client and server counters. Idle fetch time is separate from draw time. | `log_keeps_browser_and_server_times_separate` |
| HJ-72 | Verify clipboard transfer before reporting URL copy success. | `invalid_clipboard_requests_never_touch_the_system_clipboard` |
| HJ-73 | Restart only after releasing the instance lock. No owner settings were reset. | [main.rs](../../src/HallJoyApp/src/main.rs) |
| HJ-74 | Show early startup failures through the Windows error path. Do not include private input data in crash reports. | [actions.rs](../../src/HallJoyWindows/src/actions.rs) |
| HJ-75 | Recover broken profile bundles without reviving stale bindings. Keep the originals. | `recover_bundle_keeps_originals_and_does_not_revive_stale_bindings` |
| HJ-76 | Report language and startup failures. Verify startup preference writes. | [desktop_panels.rs](../../src/HallJoyApp/src/desktop_panels.rs) |
| HJ-77 | The standard reference used Enable logging. Preserve DiagnosticLogging and the existing label. | [desktop_panels.rs](../../src/HallJoyApp/src/desktop_panels.rs) |
| HJ-78 | The overlay text fields share draft history, clipboard handling and validation. | `overlay_context_menu_uses_existing_field_and_returns_focus_after_selection` |
| HJ-79 | Keep 61 applicable command handlers. The nine excluded reference switches are documented below. | Reference exclusions below |
| HJ-80 | A duplicate program and title rule identifies the owning profile. | [desktop_profiles.rs](../../src/HallJoyApp/src/desktop_profiles.rs) |

## Reference exclusions

HJ-79 retains the 61 applicable Windows handlers identified in the [command inventory](WINDOWS_PARITY_FIXES_2026-12-25.md#exact-image-checks-and-dpi-changes-hj-23-to-hj-25-hj-79). Nine legacy entry points remain deliberately outside the regular Rust image.

- Old UI or rendering paths include `--legacy-ui`, `--halljoy-perf-legacy-canvas-pacer`, `--halljoy-perf-legacy-overlay-palette`, `--halljoy-perf-full-overlay-cache` and `--halljoy-perf-legacy-resize-visibility`.
- Diagnostic-only paths include `--halljoy-test-drunkdeer-log-growth` and `--diagnostic-crash-test`.
- Simulator-only paths include `--halljoy-test-layout-storage` and `--profile-storage-verify`.

No fake successful command handlers were added.

## Acceptance boundaries

- HJ-23–25, 38, 41 and 55. Code and numerical checks cover layout, focus state, closing, selection, resizing and blur. No human comparison of window stacking, RTSS interaction, animation smoothness, DPI, text or colors on a physical display. The Windows host uses egui and D3D11. It does not recreate the old Win32 child control hierarchy.
- HJ-36–37, 50, 53, 56 and 62. The checks use isolated data, simulated failures, test sources and recorded reports. No driver installation, user data reset, real onboard switch, live blocked input during focus changes, DAW test or physical disconnect and wake cycle.
- HJ-57–61 and 63–71. The queue tests reproduce stale and fresh data in one backlog with a delayed consumer. They cannot establish that the user's K4 HE USB experienced this particular condition. The driver and browser counters now cover the respective paths inside HallJoy. No synchronized recording of a physical key, game response and OBS output was taken. Do not equate server latency with capture latency.
- This is a Windows audit. It does not certify new Linux, Android or macOS binaries.

## Reproduction

Run `powershell -NoProfile -ExecutionPolicy Bypass -File tools/build_release.ps1 -RunNativeChecks` from the project root. For additional hidden Windows D3D checks, use the test harness path reported by Cargo for the desktop binary with `python -B tools/build_cpu_budget.py --run <test-exe> --ignored desktop::window::pixels:: --test-threads=1`. The two browser tests use `node tools/tests/overlay_latency.cjs` and `node tools/tests/overlay_reconnect.cjs`. The latter checks the embedded release candidate page.

Local rollback snapshot before the changes in this audit is `.local/backups/pre-audit26.zip`. It includes the earlier working executable and sources. Restore only selected files after checking for intervening edits.

## Follow-up outside the original 80 items

The Windows C++ renderer drew digital actuation over the key contents and
before the override gear. The Rust preview already lacked this dot before
the audit. Restore it independently from analog depth. See the [preview
contract](../development/CUSTOM_UI_ARCHITECTURE.md) and the four
`digital_preview_` regression tests for device ownership, pulse expiry,
focus loss, independent fill and indicator shapes, and DPI scaling.

The first corrected local 1.7.1.0 image was 19,464,192 bytes, SHA-256
`40163143315aabc9e354c3be84021959d7c8947e1e5a346df4e344a1da0f06e0`.
488 core, one integration and 214 desktop tests passed, including the four
new tests. The ordinary native, profile, image and recovery gates passed.
No live physical input or owner visual validation in this check. Rollback
snapshot before the fix is `.local/backups/pre-digital-preview26.zip`.

## Connected keyboard invitation follow-up

The [localized testing invitation](../development/INTERFACE_LANGUAGES.md)
uses a gamepad binding and requests HallJoy.log, perceived latency and
press stability on Discord. The [TAC75 report](AKKO_TAC75_RY_2026-12-26.md)
confirmed live travel without a bound axis. No compatibility status changed.

The local Windows x64 1.7.1.0 image with the invitation and digital dots
is 19,467,776 bytes, SHA-256
495c1978875823bd4312e46b494fe39de33c9b80a59e794c960fda33ea66b249.
All nine titles and final messages were verified in the installed executable.
The intermediate trigger wording is absent. 489 core tests, one integration
test and 214 desktop tests passed. Two core tests and eight desktop tests
were excluded by the default harness. The native language checks covered
843 entries. The profile transaction test, recovery and 57 image cases
passed. No release publication. The local rollback archive before the
invitation is .local/backups/pre-banner26.zip.

## Original audit result

- Verified Windows x64 image at `build/bin/Release/x64/HallJoy.exe`, version 1.7.1.0, 19,428,864 bytes. SHA-256 `e86f21c1404ff295c8d7d44ced049088ee4f0ba8753bd5ec317a62b309abc6b3`.
- Serial Windows build with native checks. 488 core tests, one MIDI monitor integration test and 210 desktop tests passed. Four additional hidden-window tests passed separately, including software and hardware D3D, the editor, device reset and tab pixel differences at 60, 144 and 240 Hz. Six standard exclusions remained outside these direct Rust runs, including two subprocess entry points used by parent tests, optional measurements, real WinMM and a live ViGEm slot.
- The profile transaction test, recovery and release image checks passed. Catalog checks covered 291 sources, 250 visible layouts and 114 supported entries. Experimental layout coverage is separate. The yellow audit reports 149 missing and four partial entries.
- Both browser scripts passed. The reconnection test used one page across two hosts, with two streams and one session renewal. For 24 synthetic edges per route the exact-image stream median was 0.118 ms, maximum 0.397 ms. Long poll median was 0.171 ms, maximum 0.320 ms. The separate concurrent HTTP test with eight slow clients and eight parallel state requests recorded a maximum of 21.5 ms. It is not a measurement of live input or OBS frame latency.
