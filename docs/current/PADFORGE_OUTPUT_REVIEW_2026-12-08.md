# PadForge output and mapping review

Reviewed on 2026-12-08. The device findings remain in the
[analog keyboard survey](../research/OPEN_KEYBOARD_PROTOCOLS_2026-12-06.md#padforge-v610-versus-the-halljoy-working-tree-2026-12-08).
They include the stock Keychron path, K6 HE ISO/JIS, the NuPhy travel and
receiver leads, and several distinct reader candidates.

## Windows virtual controller output

[PadForge v6.1.0 pins HIDMaestro v2.4.2](https://github.com/hifihedgehog/PadForge/blob/v6.1.0/PadForge.App/PadForge.App.csproj).
It creates virtual Xbox, PlayStation, Nintendo and custom HID devices.
[HIDMaestro v2.4.2](https://github.com/hifihedgehog/HIDMaestro/releases/tag/v2.4.2)
is a separate MIT-licensed project. Its SDK uses .NET and provides the
virtual device lifecycle and report submission. Its default x64 transport
uses UMDF2 with a locally trusted machine certificate. Some composite
profiles and the ARM64 transport use usbip-win2. Creating devices requires
administrator access. Review the [platform](https://hidmaestro.org/docs/start/platform-support/)
and [driver deployment](https://hidmaestro.org/docs/reference/driver-install-and-signing/)
details before considering a HallJoy installer or a Rust adapter.

HallJoy already has a Rust-owned ViGEm report and transport path, isolated
in its Windows output process, plus Linux uinput. It coalesces identical
XUSB states, publishes neutral on teardown and rejects stale generations.
The default Windows Xbox path has existing output and game compatibility
to preserve. [ViGEmBus is archived](https://github.com/nefarius/ViGEmBus/releases).
HIDMaestro is a candidate Windows backend for Xbox 360 parity testing and
optional DualShock 4, DualSense or separate racing pedal axes. A driver
change alone establishes neither lower latency nor higher input resolution.

A comparison should start with the Xbox 360 wired profile. Feed both
backends identical changes, then use an independent consumer to measure
visibility, press and release latency, missed edges and neutral state.
Record start-to-ready time, idle cost, device identity and slot assignment
across Pause/Resume, profile changes, unplug and sleep. Include legacy
XInput, Steam, a browser tester and a game. Validate on Windows 10 and 11,
measure the added download size and review driver and certificate teardown.
Treat PlayStation and custom HID as separate compatibility cases. The
classic PC XInput slots should not be expanded on the basis of PadForge's
16 mixed-output slots.

## HallJoy feature candidates

| Candidate | HallJoy application |
| --- | --- |
| [Soft and full press](https://padforge.org/docs/features/analog-keyboards/#soft-press-and-full-press) | Add optional lower and upper depth bounds per button binding. Two actions on one key can overlap or occupy disjoint intervals. HallJoy already has per-action curves and a per-key press threshold after the curve. Verify rise, fall, reset and no duplicate macro edge. |
| [Shift layers](https://padforge.org/docs/guides/shift-layers/) | Temporarily overlay a few bindings inside the active game profile while a user-selected modifier is held. A racing profile can switch the stick to camera on demand or use a precision steering curve. Preserve virtual device identity and clear each old action the new layer no longer drives. |
| [Software Rapid Trigger](https://padforge.org/docs/features/analog-keyboards/#rapid-trigger) | Optional depth-delta activation for digital gamepad actions. The data source stays the measured analog travel. Evaluate on new samples and reset the state on Pause, switching and disconnect. |
| [Problem Recorder](https://padforge.org/docs/features/problem-recorder/) and [pipeline timing](https://padforge.org/docs/reference/input-pipeline/) | Extend the existing Gamepad Tester and bounded HallJoy.log. Distinguish received depth, mapped frame, driver acceptance and visibility to an independent OS client. Reuse existing timing and lease telemetry. Preserve key privacy and omit claimed game consumption without evidence. |

The most direct mapping work is per-binding depth intervals and a temporary
layer in the shared Rust engine. The driver comparison is a separate
engineering decision. PadForge's advertised loop rate is not a measurement
of end-to-end HallJoy latency. Borrow the test scenarios for stalling, held
inputs and resets and verify them against HallJoy's current output lifecycle.

## Mouse movement to a gamepad stick

[PadForge v6.1.0 mouse steering](https://padforge.org/docs/features/mouse-steering/)
has three input modes. Mouse Speed maps raw counts per second to stick
deflection, with full deflection at 16,000 counts/s at default sensitivity.
Its [runtime](https://github.com/hifihedgehog/PadForge/blob/v6.1.0/PadForge.Engine/Common/Mapping/SourceKindRuntime.cs)
uses a [25 ms sliding window](https://github.com/hifihedgehog/PadForge/blob/v6.1.0/PadForge.Engine/Common/RelativeVelocityWindow.cs)
and provides separately adjustable smoothing and return to center.
The [tests](https://github.com/hifihedgehog/PadForge/blob/v6.1.0/PadForge.Tests/MouseSteeringTests.cs)
cover sustained speed across engine polling rates and return behavior.
Mouse Position uses the cursor offset from the monitor center or the
point where steering began. Mouse Travel accumulates raw movement and
holds the steering angle by default. It offers optional centering and
an activation input.

HallJoy's [Windows mouse mapping](../../src/HallJoyProject/HallJoy/backend.cpp#L1924)
accumulates raw movement into a virtual offset and reduces that offset at
a rate set by Follow Speed. It applies the aggressiveness curve,
cardinal-direction assist and an output filter with a fixed 5 ms time
constant. The same incoming motion can produce different output depending
on the previous offset. PadForge gives a choice between speed-based
camera control and a held steering angle. Neither the 25 ms observation
window nor the 5 ms filter constant measures end-to-end delay. The
comparison is based on source and documentation, without an in-game A/B.

Owner scope, 2026-12-08. Improve mouse-to-stick for camera control
after the keyboard investigations. Mouse steering for racing is outside
this scope. Preserve existing profile behavior and compare steady motion,
short bursts, direction changes and stopping using identical timestamped
input at multiple device and engine rates before changing defaults.

### HallJoy working build

The Windows Mouse settings page is enabled again. Its motion mode button
switches between Offset (HallJoy) and Mouse speed (PadForge). The choice
is profile-scoped, with offset and the previous tuning values preserved
for profiles without a mode field. Speed mode uses the existing sensitivity
and target stick. The offset-specific controls are shown in offset mode.
Mouse to Stick and Block Mouse Input remain separate controls.

HallJoy implements the documented Mouse Speed behavior independently in
Rust. Relative raw counts contribute to a 25 ms window in proportion to
the part of their sampling interval still in the window. Counts accumulated
during a stall are scaled by elapsed time. With sensitivity at 100%, an
axis reaches full output near 16,000 counts per second. The initial A/B uses
PadForge's default disabled extra smoothing and return filters. The
window itself sets the return tail. HallJoy clears motion on disable,
mode change, profile switch, pause, and engine fault. The model is portable.
Windows supplies raw input and the existing per-stick gamepad output. Linux
does not yet have a mouse capture adapter or a Mouse settings page.

Tests exercise 125 Hz and 1000 Hz mice, engine steps from 0.1 to 16.7 ms,
a first burst, reversal, return to zero, history reset and stalls. These
are deterministic input traces. Camera feel and live latency require a
game A/B with the same mouse, game profile and in-game sensitivity.

The three focused Rust tests and localization inventory passed.
The installed Windows working build passed its Rust UI, linked tester
(38 cases), and overlay checks. SHA-256 `0687f61234ca36666d3b05c1b517757859d00e774458b60bd723911591232f2a`.
The standard publisher restored the previously running window.

### Mouse Speed parity follow-up

Mouse Speed now exposes the two PadForge v6.1.0 timing controls for the
profile. Smoothing follows the unclamped speed with a 0 to 100 ms time
constant and then clamps it to the stick range. Return to center follows
the clamped speed at a 0 to 2000 ms time constant when the magnitude of
that axis decreases. Both default to zero, including older profiles.
HallJoy's existing sensitivity range remains 10 to 800 percent.
The two controls match the reference's always-active Mouse Speed
behavior. Mouse capture, controller merging and output scheduling
continue to use HallJoy's Windows paths.

The reference replay compiled the upstream RelativeVelocityWindow and
Follow code and reconstructed the two-axis always-active Mouse Speed
call from the pinned v6.1.0 source. The same 2501 timestamped ticks were
run in four timing configurations with both axes. Across 10004 ticks
the maximum normalized difference was 0.000000101. The replay covers
short bursts, sensitivity changes, direction changes, idle periods
and stalls. It does not measure Windows input delivery or a game's
camera latency. The read-only settings check found 346 percent
sensitivity and Block Mouse Input off. Saturation is about 4624
counts/s at that setting. An in-game comparison should account for
whether the game accepts native mouse movement alongside stick input.

The four focused Rust tests and localization inventory passed.
The installed Windows working build passed its Rust UI, linked tester
(38 cases), and overlay checks. SHA-256 `54903ecdbad478763b9c30322ba3b03b36acc14acd50b57626d0aabe2f9ed591`.
The standard publisher restored the previously running window.

### Direction during return to center

The initial PadForge parity build eased falling X and Y magnitudes
independently. The circular-motion regression reproduced the reported
direction change, for example when X started falling while Y was still
saturated. HallJoy now eases the overall stick deflection and follows
the current direction whenever motion is present. At zero input, the
last vector contracts toward the center. Saturation scales both axes
together to preserve direction at the stick boundary.

This replaces the per-axis return from the v6.1.0 reference and also
changes the saturated output for unequal X and Y. The rolling velocity,
smoothing and per-profile settings are retained. The earlier reference
replay applies to the earlier per-axis build. The new tests cover
clockwise and counterclockwise circles through changing speeds,
saturation with unequal axes, reversal and neutral return. The circle
test failed on the previous implementation and passes with vector return.

A 1,920-frame replay at 115% sensitivity, 0 ms smoothing and 2,000 ms
return kept the stick angle within 0.000004 degrees of the no-return
output. Windows build checks passed and the working executable was
installed with SHA-256
`9e7bbfd6e98bc48302c028828e1d7134a6a125b41506fe9f31354bf69bc54251`.

### Mouse response curve and Windows input

Windows now uses one mouse-to-stick mode, driven by the Rust mouse-speed
engine. The old offset mode and its controls were removed. The Mouse page
stops reporting ASI bridge status. The existing IPC still publishes mouse
blocking state for external integrations.

The blue curve defaults to a straight line. Its movable start sets a speed
threshold on X and a minimum target deflection on Y. At or below the
threshold the curve reports zero. Raising Y scales the entire vector, so
the compensation follows the movement direction. The speed axis is
relative to the full-output speed at the selected sensitivity. The curve
shapes the rolling measurement before smoothing and vector return. Both
timing controls can therefore settle fully at center even when Y is raised.
Each profile saves the start and the two middle points. Profiles without
middle points retain their previous straight response, threshold and
minimum output. A profile without any curve fields starts at the origin
with a linear response.

Slider and curve edits publish only changed values. A drag repaints its
controls without rebuilding the retained page or restarting the input
engine. Autosave is requested at the end of the gesture, including lost
capture. Windows services the low-level mouse hook on a dedicated Rust
worker. Previously, a synchronous profile save or page repaint on the
window thread could stall the system cursor while that hook waited.
Window raw-input delivery is still separate from the hook. Live cursor
feel needs a manual check.

Eight Rust motion tests, the localization and page-paint audits, and the
Windows linked checks passed. The linked UI check exercises both curve
directions, reset, slider edits without clearing the page cache, named
profile save/load, old profiles with no curve, and hook start/stop.
The working executable was installed and the prior window restored.
SHA-256 `f98c9adc81366f8242d805b2253b87b65089c5f97a610085743b29b6d6b27b27`.

### Shaping the response

The two middle points sit on the curve. Dragging one sets the exact
target stick deflection at its mouse speed. The points stay ordered in
speed and output, so faster movement cannot produce lower target
deflection. A monotone cubic Hermite spline joins the points with shared
slopes and keeps the selected output inside the bounds of each segment.
The upper-right endpoint stays at full output. The start still sets the
input threshold and minimum output. Moving it repositions the interior
points within the remaining range without changing their relative shape.
The dotted line shows the linear response between the same endpoints.

The Rust curve is shared by the mouse engine and the graph plan, including
the plotted position, hit testing and drag constraints. The Windows
page presents the plan using its existing painter. The input loop
recomputes the spline only when a profile or curve point changes. Each
sample scales both axes together. The shape applies before the user-set
smoothing and vector return, which still govern how fast the stick reaches
the target shown by the graph.

Ten Rust mouse tests passed. The linked Windows UI check moved both
middle points, moved the start while preserving their relative positions,
checked the retained page cache, and round-tripped shaped and legacy
profiles. The verified build replaced the installed working EXE.
SHA-256 `b0093c080d60759e5a658df6a921a7b715c3140575c16bdaba74a2fa74a4b558`.

### Shared Keyboard and Mouse editor

The Mouse page uses Keyboard's curve painter and editor operations.
It shares the plot frame, area gradient, endpoint and control-point
styles, hit testing, point movement, weight adjustments, mode choices
and reset icon. The mouse curve is blue with an orange live marker. Its
weight hint appears while a smooth control point is held. Reset animates
the line between the current endpoints and keeps the selected mode on
both pages. The animation uses the display pacer's clock and leaves the
committed settings available immediately. Mouse has no preset selector.

The page starts with the Mouse-to-stick switch and the target stick in
the same row when they fit. Sensitivity and the current speed/threshold
values are directly above the curve. Smooth and Linear are below it,
followed by smoothing, return to center, and the stick preview. Mouse
input blocking was withdrawn. Existing profile flags no longer enable it.

The Rust mouse engine uses the keyboard graph's linear-segment and
rational Bezier evaluation. The live speed readout is the major-axis
value from the existing 25 ms measurement window, displayed as dots/s
in English and localized in the other eight languages. The chart marker
uses the same normalized speed and pre-filter
stick target. The separate stick preview shows filtered output. Graph
backgrounds are retained while the marker moves.

Older mouse profiles stored middle points relative to their start and
full-scale endpoint. They import the same thresholds and point positions
rounded to the storage precision, using Linear. Existing nonlinear
profiles therefore use straight segments between their saved points.
Profiles created with the shared editor persist the endpoints, weights,
absolute control points and mode.

Nine Rust mouse tests passed, including comparison against the shared
keyboard curve in both modes and a live speed/target sample. The linked
Windows UI check passed endpoint and control-point editing, mode switch,
reset, persistence and legacy import with mouse blocking disabled.
The verified working EXE was installed.
SHA-256 `74aed591f71ef13f9affe04cc1cf9276821ca06e607b52efa38658f99c15f0fd`.

The Keyboard and Mouse update passed 171 Rust tests and the Windows UI,
tester delivery and overlay checks. The verified build replaced the
working EXE and restored the running window.
SHA-256 `b87c2bc3532025bee8a2027196fe8484ef7d42df9055a0cf650a16f0518fd9dd`.

### Top-down mouse binding preview

The mouse beside the keyboard is represented by a shaded shell with two
main buttons, a textured wheel and two thumb buttons on the left. The
wheel's three bindable actions have distinct targets. HallJoy draws the
shell from original curves using the approximate 125 by 63.5 mm proportions
of the [Logitech G Pro X family](https://www.logitechg.com/en-ae/discover/learn/pro-x3-vs-pro-x2-superstrike).
[EloShapes](https://www.eloshapes.com/terms-of-service) was identified as the
shape comparison site. The preview ships no site or vendor artwork.

The Rust check covered all seven target centers, their separation and
the shell bounds at three DPI settings and three heights. Windows UI,
tester delivery and overlay checks passed on the installed image.
SHA-256 `0b867e2602d338873ce7e929fb183a4be8a04fb194e91a3943dd1ac5c86bdb4b`.

The follow-up replaces the shaded rendering with a single outer contour traced
from the supplied top-down reference photo. The contour follows the photo's
front shoulders, waist and rounded heel, with tiny edge seams smoothed.
The seven targets still receive input and display binding markers independently
of the outline.

A scanline comparison with the reference had a 0.72 px median edge
difference and a 3.37 px 95th percentile at the source image scale.
The transparency and target tests passed, followed by the Windows UI,
tester delivery and overlay checks on the installed build.
SHA-256 `c996b02e4af2a5206341e083bfc262f410112ceaf1e9fce1b55e9e455a5bbf82`.

The next outline revision follows the background-visible gaps at the nose and
shoulders and traces the two thumb button edges along the left side. The
shape otherwise follows the same top-down reference. Binding overlays use
the existing coordinates. The shoulder openings are slightly emphasized to
remain distinct when rendered with the contour stroke.

The Rust tests confirmed gaps at the nose and shoulders, the recessed edge
between the thumb buttons, and the transparent interior. Windows UI,
tester delivery and overlay checks passed on the installed build.
SHA-256 `c9c83c322688d4401c8291cd424c109aa54735d62d90912049beb2b6731995dc`.

The binding preview now outlines all seven controls. The main buttons sit on
either side of the wheel click. Scroll up, wheel click and scroll down share
one center column. The thumb labels sit along the left edge. Labels fit the
same bounds as the click targets, and binding icons stay inside shorter
buttons when two rows are needed.

The Rust tests passed for button alignment and compact icon placement.
The Windows UI test checked that all seven labels fit across twelve
combinations of width and height. Tester delivery and overlay checks passed
on the installed image. SHA-256 `53b58c5e1854d892fadf2d3625c7f533d470075dba43421d198b429aa4997f27`.

### Independent mouse controls

Mouse to bind is a global preference stored with the window settings.
Existing settings without that preference inherit their previous mouse
preview visibility from Mouse to stick. That revision provided a shortcut
to Remap. Mouse to stick keeps its existing per-profile
settings and reveals its settings and live graph only while enabled.
Both sections expand and collapse over 210 ms and can reverse in flight.
Configured mouse bindings continue to receive button events with Mouse
to stick and the preview disabled.

The Windows UI tests covered collapsed hit targets, independent sections
and a reversal midway through the animation. The mouse input check
confirmed that a bound button still requests digital input with both
switches off. All tester delivery and overlay checks passed on the
installed image. SHA-256 `0801687f8b8451f2a471444f1d1a65248d5d865757b4949956115a1608d7da6c`.

### Keyboard housing and mouse animation

The Windows keyboard preview draws a thin, rounded housing around the key
bounds. The existing top-down mouse sits 12 logical pixels to its right.
Mouse to bind animates both directions over 210 ms: the mouse slides and
fades, the keyboard reserves space progressively, and the binding targets
follow the mouse. The animation can reverse from its current position.

Seven Rust layout tests passed. The Windows preview check matched native
button bounds and hit regions at several animation positions and verified
that hiding the mouse removed its targets. All 38 tester delivery cases
and the overlay checks passed. Installed SHA-256
`974e5ce020f13b807fb17225c50317fd0e796e0d774d73ac566de59547950335`.

### Preview startup and display pacing

The housing uses the existing panel background and a single border.
Startup layout and window visibility explicitly request a preview draw.
The normal first frame and owner-draw fallback both include the case.

The monitor-paced animation callback updates layout and draws directly,
so the keyboard canvas does not wait for a second scheduler. Its window
and the tabs keep a reserved size while animating. During the motion the tab
control, banner and active tab transition follow the Rust preview bottom.
The keyboard uses the live hit model when its native input windows can wait
for the final layout. Mouse input windows keep the displayed binding bounds.
Layout bounds and centered key text are reused across frames.

The Rust tests checked monotonic movement across widths and DPI settings.
The Windows check verified the housing before any toggle, exact mouse hit
bounds, tab movement with the preview, and stable canvas and tab sizes
between intermediate frames. An offscreen pixel comparison verified
centered and clipped key labels against the original text path. The delivery
and overlay checks passed on the installed image. SHA-256
`23527e38c4be9bb773f1be4ce8c29a8a703993afc882dcabf1815201b74055f3`.

### Shared keyboard and mouse scale

The keyboard case, keys, mouse outline and binding areas share one scale.
The mouse slot has no minimum panel height and the preview keys use
rounded edges from the shared scale. The case padding scales with the
keys. The group is anchored at the left edge, with the mouse next to the
keyboard and extra window width on the right.

The profile selector is a sibling of the tab control. The Windows host
moves these windows with the banner in one batch. Reserving viewport
height uses the current tab position, so it avoids an intermediate move to
the shortest preview before the animation frame is applied.

On the initial shared-scale image, eight Rust window geometry and three
mouse preview tests passed. The Windows
check verified that the profile selector tracks the tab position on intermediate
frames and at the final position. Tester delivery and overlay checks passed
on the installed image. SHA-256
`21e7007b5a4ecdaed0c4dc95b123de9fd27452a48245f68497e9a88086fb08e6`.

The left-anchor correction passed nine Rust window layout tests. The
widening test covered both endpoints and intermediate mouse positions.
The installed image passed the Windows UI, tester delivery and overlay
checks. SHA-256
`549939ec11a0f7ebe9ed410f09c5cf509016f5f7944215cdfc5a4829cd742a77`.

### Mouse wheel bindings

Mouse to bind exposes Wheel press duration (1–500 ms, default 42 ms),
Wheel analog step (1–100%, default 25%), and Wheel analog decay
(0–1000 percentage points per second, default 250). The values are
stored globally with the window settings. Assign wheel directions in Remap.

Buttons and D-pad actions use the selected press duration. Stick and trigger
bindings use independent analog accumulators for wheel up and down. Wheel
reports are proportional to their delta, with 120 units per notch and travel
capped at 100%. The analog value decreases at a constant rate from the
moment of the event. A zero decay rate holds the value across input ticks.
Pause, disconnecting the hook, and applying bindings reset wheel state.

The Rust accumulator supplies one coherent input snapshot per mapping tick.
A single wheel direction can drive an analog axis and a timed digital button
at the same time.

Three Rust tests passed for pulse timing, high-resolution deltas,
saturation and decay. The Windows UI suite checked the three controls
and the production report path with wheel input bound to a stick, trigger,
button and D-pad at the same time. Delivery and overlay checks passed.
Installed SHA-256
`7109ac1c5e3357ec3d0fdb3e7f80e456f7e2001ea05989bf9b9eb258792a8483`.

### Mouse slider layout and wheel preview

The five wheel and movement controls reuse the Input Overlay row geometry
for their label, slider and value chip. Each label sits beside the slider
when it fits and wraps above it in narrow layouts.

The preview shows the same wheel accumulator as the gamepad report when a
direction is assigned to an active stick or trigger. The fill rises from
the bottom of the wheel slot with the current value. Digital-only wheel
bindings display their timed pulse.

The keyboard threshold row displays the value and slider. The threshold
override and its selected-key behavior use the existing control.

The Rust threshold tests and Windows UI checks passed. The UI checks cover
the five slider rows, the former threshold reset area, active-pad wheel
routing and empty, partial and full wheel fill. Delivery and overlay checks
passed on the installed image. SHA-256
`7936a1d1f316cbe40da3f15a8e3eeb98236d3ff4dbbc477d0559277913bbabf3`.

### Exact slider input and shared wheel axes

Click a slider's value to type it, using the units shown on that control.
Enter applies it, Escape discards it, and clicking another control applies a
valid value. The Rust validator checks the same bounds and precision as the
slider and accepts a decimal comma or point on fractional controls. Invalid
input leaves the setting unchanged. This covers Mouse, Input Overlay,
Keyboard, and MIDI, including both MIDI note-depth markers.

Wheel directions mapped to opposite sides of one stick axis share a signed
accumulator. Each notch moves it by the configured step, through center if
needed, with decay back toward center. Independent axes and triggers still
use their own directional accumulator. The mouse preview shows the signed
result when an active gamepad has a shared wheel axis.

Verified with 183 Rust unit tests, the Windows mouse and MIDI input checks,
the paired-axis report and preview checks, and 38 delivery cases. SHA-256
`e34c149bfcf72853c24b1a5ca69d2f37a0f4b811c37c126087c5fa003699f40b`.

### Readable Windows body text

Mouse labels, value chips, graph text, and preview use the same body font
as Input Overlay. The former compact font was also replaced in the other
Windows controls that used it. Font, UI, and delivery checks passed on
the installed image, SHA-256 `d8b4fdcd7637c5e9271059a6539c17b7789cfd9360e2f7518a19dda497cffe2e`.

## MIDI endpoint reference

[PadForge's MIDI setup](https://padforge.org/docs/start/installation/#windows-midi-services)
uses Windows MIDI Services for named virtual endpoints on supported Windows 11
builds. Its legacy path sends to a port that already exists, so it does not
solve the Windows 10 virtual port requirement. Keep the compatible WinMM
path and compare a Windows 11 endpoint with FL Studio before selecting it
for [the HallJoy MIDI roadmap](../development/MIDI_ROADMAP.md).

## Bound mouse buttons and stick hold

On Windows, Mouse to bind includes Block Bound Mouse Buttons. It suppresses
the ordinary mouse event for a button or vertical wheel direction bound to
an enabled virtual gamepad. The binding still receives the event. Unassigned
controls, pointer movement, and input in HallJoy retain their normal behavior.
A button's press and release keep the same routing when the setting, profile,
engine pause state or foreground changes mid-click. Injected input passes
through. The retired BlockMouseInput preference stays disabled on import.

The shortcut pane opens and closes with the keyboard block group's 170 ms
easing. Its keyboard chord uses the shared digital/analog shortcut engine and
checks collisions with other commands. The shortcut is global and can toggle
blocking back on while the pane is closed. Blocking itself is saved per profile
and defaults off. Windows Raw Input consumption by individual games requires
an in-game check.

Hold stick position is a separate per-profile option in Mouse to stick. It
keeps the last filtered stick vector between mouse movements. Turning it off
restores the saved Return to center behavior. Engine stop and pause, moving
the mouse output to the other stick, disabling Mouse to stick and applying
a profile reset the held vector. The default continues to center the stick.
The hold behavior is implemented in the shared Rust motion engine.

The Rust suite passed 191 tests, with one real MIDI-port test skipped.
The installed EXE passed mouse press routing, reveal, curve editing,
profile round trip and legacy import, plus all 39 tester receipts.
Windows working EXE SHA-256: f257ec867ba91b890f1e32f758e6fb049d2e384dcae68a7398043c22725ae34e.
The Linux desktop Cargo check passed, with the mouse capture UI delivered on
Windows. The broad static suite stopped on existing AULA HERO84 saved-range
and scale assertions.

## Relative stick position and the left-button exception

Hold stick position now accumulates signed mouse deltas into stick position.
Sensitivity and the existing speed curve scale each displacement. Smoothing
filters the response gain during motion. With zero input, the accumulated
position stays fixed and the ordinary centering path is skipped. Each stick
axis clamps independently at its edge and accepts the first reverse movement.
Changing mode starts with a centered stick. With the default linear curve and
100% sensitivity, approximately 400 mouse counts move from center to an edge.

Keep left mouse button unblocked is displayed with the blocking shortcut.
The global preference defaults on, including when loading a settings file
without the field. The left button still drives its gamepad binding and also
sends the ordinary click. The press routing owns the release even if the
preference changes during the click.

All 12 Rust mouse motion tests passed. The normal EXE passed press ownership
for left click with either setting, the animated section hit tests and all
39 tester receipts. Installed EXE SHA-256 dbef292bdd61429de41d92bc67c49b20dc2190100bb4796d31ac2f525706a670.
