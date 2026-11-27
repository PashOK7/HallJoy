# Per-binding gamepad curves —2026-11-16

Owner requests an independent-curve toggle for a selected key with curve Override
and multiple gamepad actions. In separate mode a vertical selector beside the
curve uses the existing Remap action glyphs. Curves must drive actual output and
survive profile transactions/presets, not be a visual-only editor.

Current follow-up: owner accepted the editor, requested Separate immediately
under Override and explicitly authorized flashing. Header reordered; ordinary
EXE bbf5b9dc passes all gates. HJP4 installed, full readback and100 saved-key
calibrations match. See the installation receipt below; physical per-action
analog/latency evaluation remains with the owner.

Design: stable (HID,pad,BindAction) identity; independent key curve stays intact.
First activation seeds missing action curves from that key's curve. Disabled
mode/removed assignments keep stored curves; reordering cannot assign one action's
curve to another. Software supports all actual assignments, with ordinary page
scrolling for more than four. Global inheritance disables separate processing.
Button thresholds still compare AFTER each action's curve; axes/triggers remain
continuous. Main-window keyboard policy remains mouse-only.

Sparse immutable curve snapshots are prepared on UI/profile commit; realtime
readers cache the snapshot by the existing curve generation. Provider reads remain
once per key, while qualified/shadow filtering is scoped to each actual action.
Persistence rejects malformed action identities/values atomically; missing fields
mean legacy shared curves. Curve presets, clipboard, reset and history edit only
the selected action. Use existing retained surface, icons and shared page scroll.

K4 physical onboard output also needs profile/firmware support. The initial
implementation did not authorize a flash; the later explicit owner request and
installation are recorded below. No calibration change, digital analog emulation
or UAP fallback is part of this feature.
Review concrete RAM/profile capacity before selecting the firmware representation;
capacity/version refusal must be explicit, never silent partial application.

Initial implementation checkpoint: host/editor and automated checks complete;
K4 firmware built, not yet installed or hardware-qualified at that checkpoint. Before source/tests/firmware/EXE: verified
before.zip/before.json in .local/research/binding-curves-20261116/. Compiler trees
used the90%/BelowNormal budget. That checkpoint involved no visual run, device
flash or GitHub publication; the subsequent authorized flash is documented below.

## Implemented model and editor

Sparse immutable records use HID/pad/BindAction, retained across disabled modes
and removed assignments. Legacy load clears this data. Prepared application keeps
its source snapshot reusable and holds retired data with the caller. Pad removal
prepares compaction outside the lease, then publishes curve identities and binding
compaction under one profile commit. Last-pad disable preserves assignments.

The toggle is immediately below Override, before Invert and the graph. Its
header height shifts all following controls once; there is no leftover section
below the graph. The selector reuses Remap glyphs, pad accent styles and P1..P4
labels. It lists all actual gamepad actions, excluding MIDI; more than four grows
the graph/ordinary page content, without a second scrollbar. Shared-key curve,
selected-action curve, global inheritance and disabled retained data remain distinct.
Axis/trigger selection hides the digital-button threshold marker/control. Button
selection applies the key's threshold after that action's curve.

Curve mode, inversion, presets, clipboard, reset and Undo/Redo target the selected
action. Histories are isolated by action and reset on profile revision. A captured
curve gesture records key/action/profile identity, so it cannot edit a replacement
profile. Real page-message tests cover selection, sibling/pad isolation, preset
roundtrip, Undo/Redo, fifth-action layout, mode inheritance and profile change.

The configured builder accepts optional prefiltered action rows. The realtime
owner reuses sparse-write rows without frame allocation/clearing. Mouse pseudo
keys keep their existing binary path. An action cache resolves definitions and
retains qualified/shadow output by curve generation, stable identity and raw pair;
512cache slots are eviction-only, not a configuration limit. Both routes use one
definition. Rational-weight export is shared with the established curve exporter.

## K4 HJP4 representation and review

HJP4 is8400bytes: HJP3 payload through5323, then3072extension bytes and CRC32 at
8396. Extension: LE uint16 dictionary count, LE uint16 assignment count, exact
42-byte curve records, then sorted(slot:uint8,BindAction:uint8,index:uint8).
Identical curves are deduplicated. No float quantization or settings/calibration
writes. Unchanged action curves use the shared key curve and need no record.
The software editor has no corresponding memory cap; firmware export explicitly
refuses a profile exceeding this byte budget, preserving the editable profile.
Telemetry/log/editor explain capacity/version failures; no silent partial upload.

The dictionary byte budget was chosen after inspecting the pinned64KiB-RAM ELF,
not from the UI's four-action example. HJP4 build leaves3924bytes of heap with
the existing1KiB IRQ and8KiB process stacks reserved, confirmed in the final
progress-enabled ELF (.heap at0x2000F0AC, size0xF54). Host/firmware tests cover exact
float dedup, over900same-curve assignments and atomic capacity rejection.

Status request byte8=4 negotiates HJP4 maximum size; older current HJP3 hosts
receive their known HJP3 maximum. Old firmware is detected before upload. Profiles
with no distinct active action curves continue to use HJP1/2/3 as appropriate.
Accepted staged-profile commands renew only the ARMED preparation lease with the
current token; active heartbeat sequence and crash/silence expiry are unchanged.
This permits long progressing uploads without an arbitrary larger total timeout.
Fake-channel coverage includes a progressing upload longer than the5s arm lease.

Firmware calculation uses one fresh sensor sample per bound key; the shared C11
mapper filters each actual action from that sample. No digital release/typing
state participates. Existing suppression, rapid trigger, calibration, scanner,
USB descriptors and pause/stop ownership are kept. At the initial checkpoint,
installation and hardware/latency validation were unperformed. The installation
and neutral protocol checks below do not claim physical per-action latency. Use the existing backup,
settings-preservation and readback workflow for any later authorized flash.

Prior threshold/plot decisions: [button threshold](GAMEPAD_BUTTON_THRESHOLD_2026-11-16.md).
## Final validation and artifacts

- Native backend suite: PASS, including final cache/snapshot/progress changes.
  Binding curves:1001 full host/firmware action-frame comparisons and8080
  smooth/invert/weight samples; stable identity, inherited/shared fallback,
  cache collisions, repeatable prepared apply, pad compaction, legacy decoding,
  malformed CRC-valid input, dedup/capacity rejection and token/silence expiry.
- Production Configuration hidden-window messages:21 checks PASS. Action
  selection, independent axis/button/pad editing, preset file roundtrip,
  Undo/Redo, binding reorder, fifth action/page growth, override and separate
  mode off/on, profile replacement during a captured drag, state restoration.
- Production profile transactions: binding_curves_bundle_identity_legacy_atomic
  PASS; two pads survive save/load, malformed action25 rejects atomically and
  legacy load clears action curves. Threshold controls and plot regression PASS.
- Final ordinary build: all13 tester-delivery families/full catalog, gamepad-only
  image, embedded licenses, production UI/profile suite,94Supported layouts and
  startup recovery18scenarios plus repeated launch PASS. Publisher restored the
  prior window. One incremental rebuild followed the final INI-save snapshot
  lifetime fix; unchanged tests used the standard cache. No additional visual run.
- QMK target build PASS on pinned base ee7390c3bbdc1f71a1cc8d54323f3f1d97868593,
  ARM GCC13.4.0. Final ELF text112256/data2964, heap3924bytes after reserved stacks.

Initial1.6.18.0 build: build/bin/Release/x64/HallJoy.exe,12018176bytes,
SHA256 d2087dadbb0c2292ed1f2292a590e465694e3fd3e7df650e5d1c834c64cbd6c3.

K4 ANSI HJP4: build/firmware/keychron-k4he-ansi-hjp4-20261116/
keychron_k4_he_ansi_halljoy_hjp4.bin,147524bytes,
SHA256 d125801ce95117961c51dfdfd0d50b589b870a82c9e9bafe1af1fd8400d804a9.
Manifest records source hashes and memory. This binary includes a16-byte DFU
suffix; it is NOT a prepared full-device flash image. It was unflashed at that
build checkpoint; the separately prepared full image was installed below.
The exact-device bootloader/settings sector0x08004000..0x08007FFF must be
preserved in any later authorized full-image preparation/readback workflow.
K4 physical per-action output requires HJP4 firmware. Other software-gamepad
backends use the new curves directly; no digital emulation or hardware claim.

Local receipts: .local/research/binding-curves-20261116/{native.log,
firmware-final.log,build-final.log,result.json}. UI, profile and recovery test receipts are kept locally.
No keyboard support-status change in this task.


## Owner follow-up: header relocation and HJP4 installation

Owner confirmed the editor works and requested Separate directly under Override,
then explicitly requested a keyboard flash. Backup before UI/source changes:
.local/research/binding-curves-header-flash-20261116/{before.zip,before.json}.

Header row is now at logical y40. Existing HeaderOffset accounts for its28px
(or56px with a firmware notice); invert/info/graph/presets/hint/button threshold
and lower page controls share that offset, without adding the old lower section.
Preset-driven Override activation refreshes layout/content height. No curve or
input semantics changed. Code review corrected an erroneous test assumption:
with Override off, a graph gesture edits the global curve; it does not enable the
key override. The unnecessary capture workaround and its invalid test were
removed. Existing curve capture/profile replacement behavior stays unchanged.

Final build PASS: production hidden-window22 checks, including explicit
Override -> Separate -> Invert geometry; profile/UI/threshold suite,13 exact-image
delivery families/full catalog,94Supported layouts and startup recovery PASS.
Native suite PASS; unchanged portable checks were not repeated after the UI-only
correction. No manual visual run. Header/flash checkpoint EXE1.6.18.0 is12017152bytes,
SHA256 fce2ded636bc0e50af2751906be0d3a10fce06ce29a6ce54d54f42a799062179.
UI and profile test receipts are kept locally.

Flash receipt (same local follow-up directory):
- HallJoy closed normally; its elevated process required ordinary elevated
  taskkill after the first close request. No forced termination or extra output.
- Saved calibration read via read-only A9/42 for100 physical keys before DFU.
  HJO serial equals the legacy MCU-derived serial plus its documented HJO1 suffix.
- DFU entered by guarded A9/79; confirmed the sole historical ROM DFU identity.
  Two independent256KiB reads matched. Pre-flash SHA256:
  d3eaf6d40f8c85c23f14b127824539012fb96bb28937af48ecb71e29d4fcf0e9.
  It matches the preserved r9stray image outside the internal settings sector.
- HJP4 build SHA d125801c... was rechecked against its manifest/source hashes.
  Removed16-byte DFU suffix; raw application147508bytes. Overlaid on the fresh
  backup, restoring0x4000..0x7FFF verbatim and preserving bytes beyond the payload.
  Full image262144bytes SHA256:
  84fe00e95ca83d380ab156cfa983355ee5bab0ea9bd32dbb911b1653e15692d9.
- Download used serial-selected Internal Flash alt0. Full readback matches before
  boot. No option bytes, OTP, unprotect, mass erase or external EEPROM write.
  Clarification: .vectors at0x08000000 belongs to this linked QMK application
  and is updated with the new ELF; STM32's ROM DFU bootloader is not in that
  region and is untouched. SP0x20000400/reset0x0800811D validated.
- Boot via16-byte upload/:leave, with no second download. HJO1 phase0/native0,
  new-host capability8400, legacy status5328. All100 saved zero/full calibration
  pairs and physical device identity match the pre-flash reads.
- Actual8400-byte HJP4 neutral session:2 distinct unbound curve records,
  accepted CRC/commit/start, zero XInput report, heartbeats and watchdog removal
  PASS. This validates hardware profile/lease handling; no bound analog movement
  was generated and physical two-action response/latency is not claimed.
- New verified HallJoy reopened elevated. Metadata-only enumeration confirms one
  custom HJO1 interface and one native controller, revision1213. No concurrent
  raw HID command was sent into the running application session.

Readback/settings/calibration/neutral-cycle details and hashes are retained in
.local/research/binding-curves-header-flash-20261116/. Private device flash images
remain local and are not a distributable firmware asset. Original build manifest
is an immutable unflashed build checkpoint; this is the later installation record.
No GitHub publication or keyboard support-status change.


## Configuration follow-up2026-11-17: deselection and direct threshold editing

Owner requests clearing the selected key by clicking blank keyboard-preview
space, and changing its button threshold without enabling curve Override.

The preview canvas returns HTTRANSPARENT, but ChildWindowFromPointEx still sees
its HWND. The main page now recognises blank canvas space and uses the existing
SetSelectedHid(0) path, updating both Configuration and the renderer. It respects
visible key bounds/ISO notches and mouse keys, leaves foreground controls alone,
and retains the Configuration-tab and remap-drag guards. Owner-draw fallback
keeps its previous background-click behavior. No polling or new window added.

The threshold slider and Reset10% are always editable. Editing a selected key
sets only useUniqueButtonThreshold and its value; curve Override and the global
threshold stay unchanged. The threshold's existing toggle returns to global
inheritance. A cancelled drag restores the previous stored value AND inheritance
flag, preserving other curve fields. Profile revision still prevents rolling old
drafts into a replacement profile. Global editing remains global.

Validation: native suite PASS; ordinary build/full catalog/all13 exact-image
families, embedded resources, production UI/profile suite,94Supported layouts
and18startup recovery scenarios plus repeated launch PASS. Production messages
verify8 preview cases (blank, key selection/body, ISO notch, foreground control,
other tab, drag guard, fallback) and14 threshold checks including direct edit,
Reset with curve Override off, cancellation/inheritance, curve-preset retention,
selection change and profile replacement. Existing22 binding-curve UI checks PASS.
No visual run, firmware change or GitHub publication. Installed HJP4 is unchanged.

EXE1.6.18.0: 12017664bytes, SHA256 bbf5b9dc4f3131aad0ecd44ed909485ccb65290a5572cd37868cd350c986a699.
Normal path: build/bin/Release/x64/HallJoy.exe. Publisher restored the prior window.
Source/EXE backup and final receipt: .local/research/config-deselect-threshold-20261116/.
UI and profile test receipts are kept locally.


2026-11-17: restored the lost September curve preset creation repair and its
UI/direct regression tests. Ordinary builds independently require creation
receipts, not only SavePreset roundtrip PASS. See
[creation regression](CURVE_PRESET_CREATION_2026-09-29.md).

## Background action curves — 2026-11-17

With Override and Separate enabled, the graph shows all currently bound gamepad
curves on the same plot. The selected action retains its normal orange line/fill;
other actions use full pale amber gradient-filled graphs with thinner, fainter
outlines behind it. Only the active curve adds editable handles, deadzone shading,
the live marker and the button threshold. Identical background graphs are drawn
once to avoid opacity accumulating. The owner rejected the initial outline-only
appearance; the filled revision below supersedes that styling.

Backgrounds are resolved by stable pad/action identity, include assignments on
other pads and new assignments inheriting the key curve, and exclude removed
assignments. Shared/global mode has no background action curves. Rendering uses
the same path builder and plot coordinates for smooth/weighted and linear curves.
The retained graph cache compares the full background list as well as the active
curve; sibling changes cannot leave a stale graph. Live telemetry composition
continues to draw only the active overlay, without sibling collection or sampling.
No input, profile, persistence or firmware semantics change.

The existing production Configuration test now checks four/five-action background
membership, shared inheritance, and background disappearance with Override off.
An offscreen production-renderer comparison edits only a sibling, verifies the
cached bitmap changes with the active curve unchanged, then verifies exact image
restoration after restoring the sibling. This is automated rendering evidence,
not a manual visual run.

Validation: cached native suite PASS; ordinary release wrapper PASS, including
all 14 exact-image tester families, embedded resources, profile/layout checks and
18 startup-recovery scenarios plus repeated startup. All 27 production binding
curve UI checks passed, including sibling-only image change and exact restoration.
UI evidence: HJProfileTest-363a134e72c144ff80ad3b9d67edc270 under Windows Temp.
EXE 1.6.19.0: build/bin/Release/x64/HallJoy.exe, 12,067,328 bytes, SHA256
1bd984e5404cdadcbdb657492b4254686b54ab13f32f297e4eb82b0985154461.
The publisher restored the previously running HallJoy. Compiler trees used the
shared 90%/BelowNormal budget. No firmware flash, support-status edit, manual
visual run or GitHub publication.
Backup and local evidence: .local/research/binding-curves-background-20261117/.


## Filled background styling — 2026-11-17

Owner clarified that each background must be a full graph with a much fainter
fill and a thin faint outline, beneath the bright translucent selected graph.
Both layers now share the same closed-area/vertical-gradient painter and plot
geometry. Background fill uses alpha 48..6, contour alpha 75/1.35px; the selected
layer keeps its existing alpha 200..25 fill and alpha 200/3px contour. Backgrounds
remain behind the selected translucent fill and its editable/live overlays.
No extra gray zones, handles, polling or timers were added. Existing coincident
curve deduplication, background cache invalidation and mode inheritance remain.
Validation: cached native suite and standard ordinary build PASS. All 14
exact-image tester families, 27 binding-curve UI checks (including background
bitmap cache restoration), profile/layout tests and startup recovery PASS.
EXE 1.6.19.0: build/bin/Release/x64/HallJoy.exe, 12,068,352 bytes, SHA256
051247f815a5ce5e1103203d0c186b5400ffe310cac6c42bfbddf1fa0e16cfdd.
UI evidence: HJProfileTest-34c2a4476504491bbb93138f074262ba under Windows Temp.
The installed EXE was updated and the previous HallJoy window restored. No manual
visual run, firmware flash, support-status change or publication.
Local rollback/evidence: .local/research/binding-curves-filled-background-20261117/.

## Smooth action selection — 2026-11-17

Selecting another action now crossfades the complete retained plot over 220ms with
smoothstep easing. The chosen graph gains the foreground style as the previous
one fades into the background; individual shapes do not morph between bindings.
Rapid reselection captures the current composite as the next starting image,
not the previous endpoint. Same-action clicks do not restart the transition.
Old editable handles fade out in place and selected handles fade in, still above
the uncached live marker. Hit testing and actual output use the newly selected
action immediately; no sensor/output state is delayed or stored in a bitmap.

The existing 15ms graph animation timer drives the bounded transition and stops
when neither selection fade nor shape morph remains. Cached target curves are
reused; blending adds no background provider work. Key/profile/mode changes,
curve editing, resize and shutdown cancel/release obsolete transition state.
A local capture surface owns its DC independently of cancellation, including
completion during rapid-reselection capture.

The isolated production UI test uses a synthetic monotonic animation clock:
exact first frame, changed midpoint, interruption continuity, same-action no-op,
exact completion/timer stop, profile cancellation and resize cancellation.
No elapsed sleeps or manual visual run are required.

Validation: cached native suite PASS, including the updated portable profile
policy. Ordinary build PASS: all 14 exact-image tester families, embedded resources,
28 binding-curve UI cases, 12 deterministic crossfade/handle cases, production
profile-selector/service tests, layouts and 18 startup-recovery cases plus repeat.
The first and interrupted frames compare byte-for-byte, including fading handles;
completion equals the exact target image. No sleeps or manual visual run.
EXE 1.6.19.0: build/bin/Release/x64/HallJoy.exe, 12,072,960 bytes, SHA256
4a231344e8a3259d5a55818c982914a564a8cf71c31247ae479403f17d75379b.
UI evidence: HJProfileTest-885f055770914bdc8cd283fa1bad0d80 under Windows Temp.
The previous HallJoy window was restored. Shared 90%/BelowNormal compiler budget
was enforced. No firmware change, support-status edit or GitHub publication.
Local rollback/evidence: .local/research/curve-selection-profile-auto-20261117/.
