# Gamepad button ranges

## Shared Rust desktop, 2026-12-30

In Configuration, drag the blue handle to choose where a digital button
starts pressing. Drag the right handle to set the release point. Click
either caption to type an exact percentage. The red fill marks the part
above the release point. A release setting of 100% disables the upper
limit and hides its line on the graph. The default is 10% to 100%.
At 100% the right caption reads “Drag left to set release”. Below 100%
it shows the release percentage. Both captions reserve the larger of
the two layouts so the track stays under the pointer while dragging.

Both thresholds apply to the output of the selected response curve.
For example, with 10% to 70%, the button is down at 10%, up at 70%
and down again on the way back through 60%. It releases below 10%.
Two adjacent ranges can share one boundary. There is no latch or timed
sequence. Multiple keys on the same button still combine with OR.
Stick axes, triggers, mouse buttons and MIDI keep their existing behavior.

- With no selection or with Override off, edits affect the global range.
  The single Override switch now controls both curve and button settings.
  Turning it off retains the local values for the next activation.
- For different actions on the same key, enable separate settings and
  select a button beside the graph. For instance, bind A and B to one
  key, then set A to 10–60% and B to 60–100%. Analog actions hide this
  strip. A saved range follows its pad when another pad is removed.
- During selection changes both handles and the dashed markers use
  the curve's 250 ms easing. A second selection starts at the displayed
  position. The red marker fades at the top. A pointer draft commits
  once on release and is discarded on cancellation or target change.
- The [K4 HE firmware follow-up](K4_UAP_MODE_2026-12-02.md) is deferred.
  A range the onboard format cannot represent stays in software mode.

### Rapid Trigger, 2026-12-30

Enable Rapid Trigger below the same track to use travel distances. The
blue distance starts at the left edge, the red distance at the right.
The captions and exact number fields both use those distances. A blue
handle at 10% and a red handle at 90% give 10% in both directions. The
handles keep their positions and cannot pass each other. Turning the
option off restores the fixed DKS interpretation of the current positions.

Each digital binding tracks its own minimum while released and maximum
while pressed, after the response curve. Moving up by the red distance
releases the button. Moving down by the blue distance from the latest
minimum presses it again. Zero mapped output always releases and resets.
A right endpoint of 100% means zero lift. Repeated equal values hold
the button. The first actual decrease releases it, so a warning about
noise appears below the checkbox. No debounce or time delay is added.
Every alias observes every sample even if another key holds the same
button. Disconnect and pause clear the state. Analog controls, mouse
buttons and MIDI keep their existing behavior.

The graph uses its own sampled state to show the next edge in blue or
red. It can miss a reversal between UI frames. It never writes to the
mapper. The handles continue to show distances. Arrow marks are vector
strokes so they remain visible with the bundled fallback fonts.

The optional RapidTrigger section contains Global, HID or HID_pad_action
flags. A missing global flag is off. Key overrides inherit the global
choice on first enable. Separate actions inherit the key choice unless
specified. Moving a pad moves its per-action flags with its button ranges.
The K4 onboard format cannot encode this state and uses the existing
software-mode fallback.

### Persistence

All endpoints are in thousandths. Input uses ButtonPressThreshold and
ButtonReleaseThreshold. KeyDeadzone uses HID_ButtonThreshold and
HID_ButtonRelease. ButtonUse remains a compatibility field. Existing
threshold-only overrides start with the effective global curve, and
curve-only overrides take the current global range on import. Existing
profiles without an upper bound retain full-travel activation.
ButtonRanges stores HID_pad_action with a comma-separated pair. The
pad index starts at zero. Missing pairs inherit the key range. The mapper
resolves exceptions at load time. Curve presets remain curve-only.

### Rapid Trigger and desktop verification, 2026-12-30

The installed Windows build passed 512 mapping tests, one integration test
and 319 application tests. Two mapping and nine application tests were
ignored. Specific coverage includes zero lift, reversals, aliases, a combined
DKS and RT binding, pad deletion, the moving graph edge, mirrored numeric
input, all 23 languages with embedded fonts, overlay choices, game icons
and window icon sizes. The executable passed 57 image checks, 59 tester
cases, the layout catalog, overlay and 19 recovery cases plus repeat startup.
SHA-256 `7d012cbea55c745b5da7468afa66f5705a876f0443f73c650366040cd8842563`.
The publisher restored the running window. Backups and manifests are under
`.local/backups/20261230-rapid/` and the adjacent per-change directories.

Linux x86-64 and macOS arm64 and x86-64 passed compile checks including
test targets. The macOS test build still warns about unused seed and rearm
methods. No manual visual or hardware checks, new tester packages or public
release.

### Initial DKS verification on Windows, 2026-12-30

The full build passed the native checks, language packs, 506 core tests,
one integration test and 303 desktop tests. Two core and nine desktop tests
were ignored. The first run exposed an ambiguous handle pick after cancelling
a drag at full travel. The regression now covers rapid selection changes
and coincident endpoints at four display scales. The checked candidate
passed 57 image checks, 59 tester cases, the catalog, overlay and 19 profile
recovery scenarios with a repeated startup.

The first replacement stopped on an elevated process identity check.
After verifying the exact executable paths and requesting close, the normal
publisher installed the same checked candidate and restored HallJoy.
Local Windows 1.7.2.0 SHA-256
`3d7f8460db39dea5115a4280becbe1a5c4604c21c956d484b20ff5873b155939`.
Rollback files and manifest are under `.local/backups/20261230-dks-range/`.
No manual visual or physical-device checks, firmware updates, new Linux or
macOS packages, or public release.

### Desktop interaction follow-up, 2026-12-30

The [interface changes](../development/CUSTOM_UI_ARCHITECTURE.md#keyboard-selection-and-remap-2026-12-30)
passed the full native build and language checks, 508 core tests, one
integration test and 306 desktop tests. Two core tests and nine desktop
tests were ignored. Cases include reversing the Override reveal, gear
orientation after stopping, slider highlights, the 100% caption, Shift
append and four-row geometry at six scales. The Windows candidate passed
57 image checks, 59 tester cases, the layout catalog, overlay checks and
19 recovery scenarios with repeated startup.

The publisher restored the running window. The installed 1.7.2.0 image
matches SHA-256 `557097b6577ab2766d43f046dbeae1606451e186502faf6d4db420f1c9aaa94c`.
Backup manifests under `.local/backups/` in chronological order are
`20261230-slider-dots`, `20261230-dks-gear-hint` and `20261230-remap-motion`.
The first includes the prior executable. Visual review remains with the
owner. No physical input checks or new Linux or macOS packages.

The following records describe earlier implementations. The independent
threshold switch and implicit per-key editing described there are retired.

## Original design, 2026-11-16

Owner scope: a Configuration slider controlling digital gamepad buttons AFTER
the curve, globally and per keyboard key. The screenshot's DKS discussion is
background; separate per-binding action stages are not implemented in this step.

## Implementation

- Range0.1..100%, step0.1%, legacy/default10%. At or above the threshold a
  button is down; below it the button is up. Zero cannot create an idle press.
- Settings atomic, per-key seqlock table and cached curve snapshot provide the
  effective threshold to qualified/shadow configured builders. Each bound key
  is evaluated independently; multiple keys OR together. The threshold applies
  to all digital actions on that key on all pads. Axes/SOCD retain their existing
  independent10% predicate; sticks and analog triggers remain continuous.
- Independent per-key override does not copy or freeze the curve. Curve presets,
  clipboard, reset and curve undo preserve the threshold fields. Threshold-only
  key records are enumerated and persisted even with curve override off.
- Shared retained Configuration surface: slider, explicit override, Reset10%,
  percentage and a horizontal graph marker in output/Y coordinates. Existing
  lower controls and content-height calculations move together. No visible HWND
  trackbar, new polling, or implicit keyboard shortcuts. The owner evaluates UI.
- Drag previews output, commits one save, and cancels on capture/focus loss,
  hiding or selection change. Profile replacement cancels without restoring an
  old draft into a new profile. Direct GlobalProfiles_Load advances revision as
  Switch already does. Cancel requests persistence of the restored value.
- INI stores Input/ButtonPressThreshold and HID_ButtonUse/ButtonThreshold in
  thousandths. Missing global value explicitly means10%, including when loading
  a legacy profile after a custom threshold. Invalid tokens reject preparation
  without partial apply. Main-window policy remains mouse-only.

## K4 HE onboard

Physical XInput output is calculated in custom HJO firmware, so a host-only
slider would be false functionality. Shared HJP3 extends HJP2 with114 LE uint16
thresholds at5096..5323 and CRC32 at5324; total5328bytes. Validation completes
before publication. HJP1/HJP2 decode to10%. Host selects HJP3 only when a bound
button key needs a nondefault threshold. Status maximum-size negotiation gates
upload; older firmware explicitly refuses that output with a Configuration
message, telemetry status and bounded log event, without reconnect attempts for
the same incompatible profile. Reset to10% restores the compatible path.
No UAP fallback, digital emulation, typing/calibration/rapid-trigger changes.
New firmware advertises HJP3: use it with HallJoy1.6.17+; old host versions that
strictly accept HJP1/HJP2 maximum sizes will need the host update too.

Firmware build PASS: pinned QMK ee7390c3bbdc1f71a1cc8d54323f3f1d97868593,
ARM GCC13.4.0, keychron/k4_he/ansi:keychron. Local build artifact144716bytes:
`build/firmware/keychron-k4he-ansi-hjp3-20261116/` with manifest and precautions.
SHA256 d865e8f1aa289a21bca3aaeefe1e602ac870180732a9ee513256cef8a2c29943.
Not flashed or physically verified. QMK binary includes16-byte DFU suffix and is
not a prepared full-device image. Future authorized installation must preserve
the exact bootloader and0x08004000..0x08007fff settings sector.

Local reproducible build uses the existing MSYS QMK shim and ucrt64 ARM tools:
`python tools/build_cpu_budget.py --run C:/msys64/usr/bin/bash.exe --noprofile --norc -c 'export PATH="/w/github/HallJoy/HallJoy-main/.local/qmk-shim:/c/msys64/ucrt64/bin:/usr/bin:$PATH"; cd /w/github/HallJoy/HallJoy-main/.local/research/k4-lowlatency && make keychron/k4_he/ansi:keychron -j8 QMK_BIN=qmk SKIP_GIT=yes'`.
SKIP_GIT avoids the dirty-description traversal after the base/submodule pins
were read. It does not change dependency versions. Direct Windows QMK CLI quoting
into MSYS make is not the working route. Receipt: firmware-pinned-build.log below.

## Validation and local evidence

Native checks PASS, including effective threshold inheritance/cache/enumeration,
nonlinear output, equality/below/above, independent bound-key OR, NaN/clamps,
1001 host/firmware parity samples and unchanged axes/triggers. HJP1/2/3 roundtrip,
valid-CRC malformed thresholds, no partial decode, old-firmware pre-upload refusal
and negotiated HJP3 upload/update pass. Production persistence and hidden UI
interaction tests PASS through actual Configuration window messages. Shared
lower-control mouse-up no longer releases a threshold-owned capture before its
commit; hover over other controls cannot consume an active drag. Focus/capture
setup finishes before a draft starts, handling synchronous setup messages.
No visual run, device flash or GitHub publication is authorized/performed here.

Private evidence: `.local/research/button-threshold-20261116/` contains verified
before.zip/before.json, test/build helper backups, firmware overlay backup,
native-checks.log and build receipts. Approved1.6.16 EXE is preserved in before.zip.
The initial button test expected XInput wire bits from a canonical builder; the
test was corrected to ButtonV1 bits. Firmware size output excludes reserved
padding; artifact manifest records the actual complete binary length.

## Compiler slot correction

Concurrent tool launches can belong to incompatible outer Windows jobs. One
fixed inner job name caused AssignProcessToJobObject access denied. Independent
compiler trees now acquire one named compiler-slot mutex, each creating a private
90%/BelowNormal job; descendants inherit its name and reuse that exact job.
Independent trees serialize, compilation within one tree remains parallel, and
failure never starts an uncapped compiler. Publisher/restored HallJoy stay outside.
Initialization/readback remains guarded; live limits are not reset on every join.
Inheritance/arguments/exit-code tests PASS. The independent-tree test also PASS (3tests total,
3.731s; cpu-budget-verified.log). Run it without competing real builds: another
build can legitimately win the slot before its second probe and exceed the
short probe timeout. No repeated native suite was needed for this helper change.

## Delivered local1.6.17.0

Ordinary build and all exact-image gates PASS;13 tester admission cases and
full catalog retained, gamepad-only image, embedded licenses, production profile
transactions/retained Configuration interactions, layout catalog and18 recovery
scenarios. Result: build/bin/Release/x64/HallJoy.exe,11932160bytes, SHA256
e134d36a5383e57d627f42bc343c5588894c44c65c6b73b337cb79c24132e147.
Publisher installed the verified image and restored the previously running app.
Receipt: delivery-build.log in the evidence directory. Production UI/profile
evidence: HJProfileTest-91e91c7252a44c5fb9d2f2969053c630 in Windows TEMP.
The owner still evaluates appearance and actual hardware behavior.

Enabling the independent per-key override starts from the current global button
threshold; disabling it restores global inheritance. This step uses one threshold
for all digital actions on that key, not per-action DKS. New K4 firmware remains
unflashed, paired with this host. No GitHub publication/release package was made.

An earlier candidate's unchanged Viper synthetic admission test returned15/16
positive cases. The same exact candidate passed16/16 on targeted recheck; the
final image passed all13 admission families. Viper source was not modified; the
intermittent fixture failure is recorded, not claimed fixed.

## Plot-coordinate correction (owner screenshot,2026-11-16)

The threshold line used the padded outer graph frame, while the curve/grid/live
marker use GraphInnerFromBounds. This placed the inner bottom/top near4.5%/95.5%
of the outer scale, making low/high thresholds appear outside the plot.
The line now uses the exact same inner rectangle and bottom-minus-output*height
transform as the curve; its horizontal endpoints are also the inner plot edges.
0% is the plot bottom and100% the plot top. No curve, threshold value or output
calculation changed. No new visual test was run; owner evaluates appearance.
Verification and ordinary build PASS. Before.zip/receipts are in
.local/research/button-threshold-plot-fix-20261116/.

The ordinary check entry exposed an independent-tree test context error: the
queue probe was launched underneath the runner already holding the compiler
slot and therefore waited on its own ancestor. Native checks now run that probe
before acquiring their slot; inherited-child/readback tests continue inside the
capped tree. The independent test explicitly skips nested execution because its
outer-context execution already covers it. No CPU-limit bypass or timeout-based
workaround was added. Before-source backup: pipeline-before.zip in this fix's
evidence directory.

Replacement EXE:11932160bytes, SHA256 84b7e5acb254e3c78582f96150d085d9c99fe48532a2748b4426d88d695a3ef3.
Native checks (including outer queue probe and inherited budget tests), all13
exact-image admission families, profile/UI/layout/recovery gates PASS. Standard
publisher installed the verified file and restored the prior HallJoy window.
Receipts: native-verified.log and build.log in this fix's evidence directory.
The output threshold and firmware remain unchanged; only the dashed line's plot
coordinates changed in the application. Appearance remains owner-reviewed.


## Direct selected-key editing2026-11-17

The slider and Reset10% no longer require a prior threshold-override click.
With a key selected, the first edit enables only its independent button threshold;
curve Override stays as it was and global settings do not change. The existing
threshold toggle still restores global inheritance. Until editing, the slider
shows the inherited effective value with the global label. Cancellation restores
both the stored threshold and its previous inheritance flag; profile replacement
continues to reject stale rollback. No wire/runtime/firmware change is required.

Production-window14 threshold checks PASS, including curve Override off, first
edit, Reset, return to inheritance, cancelled draft with a dormant prior value,
curve preset retention, selection change and profile replacement. Full native and
ordinary-build gates PASS. Latest receipt and EXE hash are in
GAMEPAD_BINDING_CURVES_2026-11-16.md (Configuration follow-up2026-11-17).
