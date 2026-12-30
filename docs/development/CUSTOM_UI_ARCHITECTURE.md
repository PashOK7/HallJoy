# HallJoy Custom UI Architecture

## Compact caption clipping, 2026-12-30

The 16-point Discord title row exposed a clipped lowercase y at 100% DPI.
In [desktop lettering](../../src/HallJoyApp/src/desktop_lettering.rs), the
row still determines width, alignment and line pitch. Extend the local
vertical clip only to the actual galley mesh bounds after device-pixel
rounding. The painter still intersects with its parent clip, so scroll
viewports, tab transitions and reveals retain their boundaries. Fitted
masks, paragraphs, keycaps and the community card geometry are unchanged.
The headless regression covers left and centered captions, Cyrillic and
Latin descenders, horizontal bounds and a clipped parent at five scales.

## Keyboard layout and group indicators, 2026-12-30

The shared settings geometry uses the visible layout heading and measured
status lines. The heading is painted 24 logical points above its reference
rectangle. The following combo captions start 26 points above their faces.
The spacing test covers one, two and four lines at five DPI settings.

[Layout previews](../../src/HallJoyApp/src/desktop_layout_preview.rs) paint
into a pointer-transparent tooltip layer from the existing key rectangles
and ISO notches. Leave space beside or above/below the list. Only show text
that fits. The picker supplies the concrete layout under the pointer.
Brand and model queries stay outside the scrolling rows and use the same
normalization. Overlay custom actions share editor delete confirmation and
the curve preset pencil geometry. Catalog writes happen after popup drawing.
See [layout selection](../current/LAYOUT_BRAND_MODEL.md).

[Remap badges](../../src/HallJoyApp/src/desktop_badges.rs) collect visible
link indicators first, then draw them with one hover identity per gamepad and
action. This keeps the highlight independent of key order and follows moving
badge bounds without changing their hit areas.

## Shared desktop as of 2026-12-20

Windows, Linux and macOS compile the same Rust [entry](../../src/HallJoyApp/src/main.rs)
and [desktop](../../src/HallJoyApp/src/desktop.rs). Android supplies its own
activity and uses the same desktop modules. The OS adapter owns native window
events, input, device access and final presentation. Windows uses a D3D11
swap chain. Linux uses eframe on Wayland or X11. The C++ host, its legacy
comparison flag and the earlier viewport implementations described in the
historical notes below belong to the comparison baseline. See the [verification
log](../current/SHARED_APP_2026-12-20.md) for what was actually tested.

The [page camera](../../src/HallJoyRust/src/tab_transition.rs) moves the visible
pages horizontally for 200 ms. The [viewport](../../src/HallJoyApp/src/desktop_viewport.rs)
composites them before a single [motion blur](../../src/HallJoyApp/src/desktop_blur.rs)
callback. The kernel uses physical pixels, velocity and frame interval. It
runs only during motion inside the page. A failed presentation cannot reset
the host's previous display time. Resize discards cached page geometry. The
keyboard preview, tab header and foreground popups remain sharp.

The transition starts on primary press. While the pointer is held, the
[tab strip](../../src/HallJoyApp/src/desktop.rs) interpolates between the
measured centers of adjacent translated tabs in the current row. The initial
flight follows this changing destination without restarting its clock.
After arrival, the indicator and viewport follow the pointer directly.
The shutter includes the additional page displacement caused by moving
the cursor during a frame. Repeated passes at the same timestamp retain
that displacement. A blurred frame requests a final sharp redraw.
A stationary fractional view retains both clipped pages with a closed
shutter and does not request animation frames. Release settles on the tab
under the pointer. The ends clamp to the outer centers in each row.
A press that began outside the tabs cannot start this gesture.

The indicator and the page plan sample the same trajectory, including a
second press during motion. If the view reverses near an end, only the
duration of the inherited tangent is shortened. Its maximum contribution
is 16/81 of speed times duration. This keeps the camera in the strip
without changing the position or incoming speed. If the new target lies
just ahead, a monotonic time mapping brakes smoothly before the new tab.
Its derivative supplies the actual speed to the shutter. A stationary
click or a completed motion needs no extra work. Changing the number of
tabs resets the camera and cached pages together.

The [font worker](../../src/HallJoyApp/src/desktop_fonts.rs) resolves installed
faces away from the render thread. Compact captions and icon lettering use
Segoe UI Regular and Bold with the expected family, style and numeric weights
400 and 700. A match for the typographic family alone is insufficient. Otherwise
the shared [Selawik](../../src/HallJoyApp/fonts/README.md) pair is ready from
the first frame. The substitute uses the reference line height and baseline.
Labels outside its repertoire retain a system face for the whole string.
Both measurement and mask creation select by the same text. Mouse labels
fit the complete string in quarter-pixel steps. The body lettering grid
and the language-specific fallback list are independent of this decision.

The keyboard batches key labels in an egui atlas. It starts with the same
fallback as the caption and icon caches. The worker may find Segoe UI while
the regional lookup is still active. The renderer switches those caches once
the new atlas contains the primary face, including the deferred pass after
`set_fonts`. A recreated UI context starts with its own initial selection.
For one-line Latin keys,
the [key anchor](../../src/HallJoyApp/src/desktop_fonts.rs) measures the
reference line in physical pixels, snaps its top, then translates by the
difference between the two baselines. This order matters when a key is an odd
number of pixels high at 125% scale. Installed Segoe UI keeps its original
anchor. The Windows test compares the native and bundled anchors at six
scales, both whole- and half-pixel centers and sizes from 6 to 34 pixels.

The tab camera can retain two page snapshots. A text shape keeps glyph
coordinates in the current font atlas. egui reuses the same texture ID
when the atlas is rebuilt, so the viewport also checks a cached empty
layout while the camera is moving. Replacing the fonts or recreating
the atlas discards the old page commands before reuse. An unchanged
layout keeps its snapshots across frames. No marker is queried at rest.
A connected-keyboard fixture switches the atlas during an animation in
Japanese and compares all visible text runs with fresh layout data.

The engine owns HID sessions and output devices. Tabs receive snapshots of
keys and gamepad reports. Saving first validates the shared profile format
and atomically replaces the on-disk file, then queues the profile for the
engine. See the [migration plan](RUST_MIGRATION_PLAN.md#окно-halljoy-в-linux)
for the current desktop scope.

### Gamepad and MIDI tester

[tester_view.rs](../../src/HallJoyRust/src/tester_view.rs) owns the gamepad
grid, axis and trigger fill, button order, note selection and MIDI geometry.
Both hosts measure the MIDI card with the same inner width they use to draw it.
The shared [MIDI output queue](../../src/HallJoyApp/src/platform/midi.rs)
keeps the generated and delivered note data for the player. The tester
shows eight rows and keeps the total count for the footer.

The [Linux MIDI adapter](../../src/HallJoyLinux/src/platform/midi/alsa.rs) owns the
ALSA handle on the output thread. Only successful writes update delivery
counters. The shared output ledger records attacks before submission so a
failed write still triggers cleanup. The producer invalidates old queue entries
by advancing an epoch and waking the worker. The worker also enforces the same
age limit and adjacent pressure merge rules as WinMM. It never holds the
statistics lock during ALSA I/O. MIDI stays opt-in.

### Preview binding lookup

Both hosts use `HallJoyRust/src/remap_index.rs`. Each pad has one 32-bit
action mask per HID, including extended keys. HID zero always has an empty
mask. Build the index from the profile's axes, triggers and button masks.
Keep MIDI and transient drag state outside the index.

Windows increments the binding revision on binding edits, profile application,
reset and pad compaction. Each reader refreshes a pad lazily, recording the
revision seen before copying its configuration so a concurrent change triggers
another refresh on the next lookup. Linux builds the indexes at startup and
refreshes them when applying a changed document. New binding mutation paths
must also refresh the index or invalidate that revision.

Use `halljoy_remap_visible_v1` for the four preview slots. Visit gamepads
in pad order and actions in profile order. Consider the first four actions
of each pad before hiding a held binding. Show the MIDI badge only if a
slot remains. Use the same slot order for drawing and hit testing and pass
MIDI occupancy into drag destination prediction.

### Selecting and removing preview badges

Both hosts use `halljoy_remap_pick_v1` with the four icon rectangles in
physical pixels relative to the key. Left and top edges belong to a slot.
Right and bottom edges do not. Starting a drag requires a visible badge.
Right-clicking a badge removes that action only, including a MIDI control.
Outside the slots, clear this key on the first displayed pad only. A
MIDI-only key loses its MIDI assignment. Never walk hidden pads to clear
unrelated bindings. The same rules apply to mouse buttons and the wheel.

Resolve the pointer against one snapshot before editing the profile.
The deletion animation is visual and has no profile writes. Both hosts
sample the original 140 ms cubic using `halljoy_remap_remove_size_v1`
and stop once the diameter falls below two pixels. Windows keeps its
layered surface across removals at the same DPI and skips repeated sizes.
Linux draws on a temporary layer and clears it on a profile or tab change.

### Comparing the desktop hosts

On 2026-12-12 the owner explicitly allowed visual comparison of the Windows
and Linux windows. Capture equivalent client areas, zoom levels, languages,
device states and profiles when possible. Keep owner screenshots private.
Compare tab and profile positions separately from the height of any device
notice. Record which screens were actually visible. Headless checks of
geometry and hit targets cannot verify font weight or window-manager behavior.

The Linux host validates the face and collection index with the text engine
before installing Fontconfig matches. An unreadable face must fall through to
the next match. Caption masks, gamepad glyphs and idle text fields share Rust
drawing code. Active text entry uses the host for IME and selection.

The MIDI palette uses the shared Remap layout. A drag on the velocity graph
or the dual travel control owns a temporary document until release. Switching
documents invalidates this draft. The velocity and numeric controls enforce
the same ordering and noise bounds as Windows. The desktop player consumes
native depth frames, latches modifiers on attack and merges notes by MIDI
address. The Linux output worker creates a source for ALSA subscribers. The
event definitions follow [ALSA sequencer events](https://raw.githubusercontent.com/alsa-project/alsa-lib/master/include/seq_event.h)
and the port uses the [ALSA sequencer API](https://raw.githubusercontent.com/alsa-project/alsa-lib/master/include/seq.h).

The eframe window still composes several pages in its host. The owner
rejected the visual differences in an interactive QEMU run on 2026-12-06.
Linux desktop parity requires the same Rust page layout, drawing commands,
control states and input behavior as the original HallJoy window. Keep
eframe as a host where it can render those commands and forward platform
input. The owner reviews the visual result against the ordinary Windows window.

Use one Rust implementation across platforms for page composition, text
measurement, widget state, drawing commands, hit testing, drag and drop,
scrolling and animation. Platform adapters handle native window and display
integration, input delivery, clipboard and system dialogs. Keep policy and
behavior in the shared layer, including binding actions and profile selection.

Remap shares the Rust [gamepad icon renderer](../../src/HallJoyRust/src/remap_icons.rs)
for all 25 controls and the power symbol. Windows presents the Rust pixels
through the original icon dispatcher. Linux uses the same pixels on gamepad
cards, bound keycaps and the drag layer. The Windows offscreen check compares
the 25 controls over 1,500 combinations of size, padding, color and pressed
state. Text on icons uses the same Rust glyph outlines. Windows reads the system
Segoe UI Bold file. Linux can use a locally installed Segoe UI Bold and uses
an available fallback when that face is absent.

The shared [drop planner](../../src/HallJoyRust/src/remap_drop.rs) predicts the
destination badge from the active pads in display order, the action, the
operation and remaining axis capacity. A Windows MIDI badge can occupy the
last visible slot. No slot is predicted for a hidden fifth badge. The Windows
host collects the current assignments and maps slot coordinates to the screen.
Both hosts use the same fixed drag surface, glyph insets, snap motion and
time-based hover fade. The non-Rust Windows comparison build retains its
original slot calculation.

On Linux the drag layer follows the visible slot after release. During a swap
it also animates the displaced action back to the source. Each moving icon
reserves its final position so its neighbors stay put. A resize retargets the
motion using the current key paint plan. Changing profiles or tabs clears
outstanding flights. Profile writes happen on release and never on animation
frames. Moving icons use a separate bounded texture cache.

The [Remap layout](../../src/HallJoyRust/src/remap_layout.rs) places the
instruction, add buttons and cards. Linux uses the same two-row arrangement
for each pad and persists pad removal, including binding curve indices,
with one profile update. Removing the last pad disables output and preserves
its assignments. The Linux host still needs MIDI and Block Bound Keys.

Both desktops use the [keyboard preview surface](../../src/HallJoyRust/src/keyboard_window_layout.rs)
and [key paint plan](../../src/HallJoyRust/src/keyboard_paint.rs) for scale,
notched keys, pointer targets, analog fill edges and up to four binding
positions per key. Linux also uses the existing Rust [tab and profile strip
geometry](../../src/HallJoyRust/src/profile_strip.rs) for narrow windows.
Both hosts use the [desktop palette](../../src/HallJoyRust/src/ui_palette.rs).
The Linux preview uses the same left-aligned case and per-key bounds as
Windows. Its case uses the shared Keyboard-tab glow texture and retargetable
fade. The compositor keeps one small texture while it stretches the edge strips
and repositions the corners. The QEMU suite checks texture reuse on resize,
remapping into both gamepads and the first click on an unhovered key after
resize. Both hosts use the same [mouse outline, slot
rectangles](../../src/HallJoyRust/src/mouse_preview.rs) and preview surface to
fit the keyboard case, keys and mouse in a single layout. Case padding and the
gap between the case and mouse scale with the devices. The preview
stays left-aligned while resizing or animating. Once it reaches its maximum
size, extra window width remains to the right of the mouse. A monitor-paced
callback applies this geometry and presents the same frame. The canvas keeps one target size
through the motion and composites the mouse outline, indicators, and labels
in one opacity layer. The tabs, profile selector and support banner move as
a batch. Reserving viewport height preserves the current frame's position. Logical key bounds
are cached with the active layout snapshot. Centered key labels reuse shaped
text at different sizes of keycap, with exact clipping kept for tight bounds.

The main keyboard preview renders two independent signals. Blue fill is analog
travel. A green dot in the lower left of the inner key shows digital actuation.
Use the assigned HID usage (1 through 255), including keys without bindings.
Hide the green dot when the [active keyboard filter](../current/MAIN_WINDOW_KEYBOARD_POLICY.md)
blocks that usage. The blue analog depth stays visible.
Move the anchor inside the lower leg on notched Enter. Draw after the label
and binding badges, before the override gear. Match the original diameter of
7 pixels at 96 DPI, bounded to 5–12 physical pixels, with a 1.2 pixel rim.

On Windows the [per-device digital state](../../src/HallJoyWindows/src/preview.rs)
shares the existing Raw Input keyboard sink. It does not depend on MIDI, the
keyboard filter, or an active analog device. The repaint worker retains the
subscription only for a running engine. Each drain publishes four current
bit masks and coalesces wakes until a visible snapshot. Two keyboards can
hold the same usage independently. Removal clears only that device. Pause
uses a renewable 150 ms pulse. Losing registration clears stale state.
No preview events go into profiles, support logs, mapping or the OBS feed.
Other hosts use focused window key events for the supported key names.
That fallback cannot distinguish all modifier sides or keypad variants and
clears on focus loss. It does not open global input devices.

Mouse to bind uses one Rust Visibility sample for the device geometry and
the opening below the switch. Each frame advances by at most 24 ms so a
late first callback or a long present cannot consume all 210 ms at once.
A reversal starts at the last displayed position. In Windows the main
preview starts synchronously on the click and updates the visible page
on the same frame. The page timer still handles independent stick and
block-shortcut changes. Linux reuses the preview sample when laying out
the Mouse tab. Rust tests simulate stalls, wraparound and reversals. The
Windows Rust UI check covers intermediate header positions, stale frames,
the final cache refresh and the movement of tabs and profile selector.

On Windows, the seven mouse input buttons start hidden at zero size, just
like the keyboard input buttons. A visible placeholder at the page origin
could paint before subclassing and leave a 10 by 10 square after a move
with SWP_NOREDRAW. LayoutMouseButtons now shows each button together with
its first nonempty bounds. A slot rounded to zero has no visible window,
cached canvas label or active hit. Only keyboard keys use the hidden-window
drawing exception during resize. TestPreviewBoundsDuringResize checks
creation, collapsed slots, intermediate frames, full size and teardown in
the Windows executable. The shared Rust geometry and timing are unchanged.

Linux uploads the mouse contour and Mouse-tab halo once and uses the same
210 ms easing as Windows. The layout, input regions and space above the tabs
update on each frame. Linux applies opacity to the mouse drawing primitives.
The [evdev adapter](../../src/HallJoyLinux/src/platform/mouse.rs) supplies mouse
buttons and high-resolution wheel events outside the window. It filters legacy
wheel duplicates within each evdev packet and feeds the same
[Rust accumulator](../../src/HallJoyRust/src/mouse_wheel.rs) used by Windows.
Gamepad bindings determine whether previews and reports use digital pulses,
independent analog values or an opposing pair on one stick axis.

The same Linux mouse worker sends relative movement to the [shared Rust
MouseSpeed implementation](../../src/HallJoyRust/src/mouse_speed.rs). It
publishes the live speed graph and preview separately from gamepad changes,
and uses the shared keyboard/mouse stick merge for gamepad 1. The Linux
Mouse page uses the shared curve sampling, hit testing, handle constraints
and reset easing. It persists edits to the active Windows-compatible profile.
A dragged curve point commits when released. The worker parks when mouse
bindings, Mouse to bind and Mouse to stick are all inactive.

### Keyboard selection and Remap, 2026-12-30

The [Keyboard panel](../../src/HallJoyApp/src/desktop_panels.rs) uses
the 210 ms settings reveal for Override. The row slides and fades as its
height changes. Clearing the selection immediately targets global settings.
The old key label remains visible during collapse with input disabled.
A new selection reverses the transition at its current height. Switching
directly between keys keeps the row open.

The [preview](../../src/HallJoyApp/src/desktop.rs) tracks each selected
override gear by HID. A gear can coast for 320 ms while the next spins up.
After the motion ends the final angle persists without requesting frames.
Reselecting the key resumes rotation from that angle.

[Badge motion](../../src/HallJoyApp/src/desktop_badges.rs) follows the
visible bindings on each key and mouse slot. The identity combines the
pad with the action or MIDI code. Each layout change starts at the last
displayed size and location. The same interpolated rectangles drive drawing
and picking. This includes lifting an icon, changing Ctrl, returning it,
adding with Shift, replacing, swapping and removing. Both ends of a move
use the same timing. The four-slot cap and binding order stay unchanged.

A dragged icon starts at its tile size. The landing layer owns the moving
icon and reserves its destination. Escape, capture loss and same-key drops
can return the icon without writing the profile. A copy whose original is
still visible shrinks away. Displaced badges shrink at their old positions.
A quick second drop can carry earlier landings through an in-place save.
Profile and layout resets discard the transient poses.

The [Remap layout](../../src/HallJoyRust/src/remap_layout.rs) fits the grid
inside the card margins in physical pixels. When 13 columns no longer fit,
the right part of both rows moves below the first seven columns. This keeps
the controls paired in four rows. Only narrower cards shrink the tiles.
Painting, pointer lookup, subsequent cards and scroll extent use that layout.
MIDI notes wrap at the same column count above their own action row.

### Gamepad palette and response grid, 2026-12-30

In Remap only the gamepad palette cells attract their icons toward the
pointer. Offset is 16% of the pointer delta, capped at three UI points.
The displayed side approaches the midpoint between the physical cell
size and the free drag size. The cell hit box stays fixed. Hover reuses
the same cached texture and a fractional destination rectangle.

On cancellation the palette uses the last rendered source cell. If the
cell was empty the dragged icon returns to its current location, including
after a resize. If another copy was visible the dragged icon shrinks at
release and the source finishes growing. Neither path edits the profile.

The [response graph](../../src/HallJoyApp/src/desktop_plot.rs) uses six
pixel-aligned quads for its quarter grid. Each guide is one physical pixel
wide at every scale. The backdrop is shared by the moving and stationary
pages. The threshold and control guides retain their own dash patterns.

### Tab drag and badge motion verification, 2026-12-30

The full Windows build passed native checks, 509 core tests, one integration
test and 309 application tests. Eleven tests were ignored. The gesture tests
cover press timing, a stationary half-page view, wrapped tab rows, return to
the same key, Escape during motion, reordered bindings and a second pickup.
The installed 1.7.2.0 image passed 57 image checks, 59 tester cases and
19 recovery scenarios with repeated startup. SHA-256
`8b2c8f9196063e7b68d5d98b0fcf81b990c138d9427f6456d2f51a368c2e6352`.
The original files and executable are in `.local/backups/20261230-tab-drag-badges/`.
The new module is `desktop_badges.rs`. Visual review remains with the owner.

### Slider handles, 2026-12-30

The [desktop field renderer](../../src/HallJoyApp/src/desktop_fields.rs)
draws every slider handle with a permanent center dot in its action color.
Hover or drag expands the dot and fades in a matching halo over 120 ms.
Each handle has its own animation state. Disabled sliders keep the dot
without a halo. DKS, Last Key Priority, mouse and wheel settings, Input
Overlay, the MIDI filter and the two MIDI travel markers share this renderer.
DKS keeps its red release marker, and MIDI keeps violet for note start.

For single sliders the [paint plan](../../src/HallJoyRust/src/page_controls.rs)
returns the rail and handle coordinates separately, including the original
half-pixel raster offset. The cached rail is independent of hover progress.
The hit areas, value conversion and commit rules are unchanged.

### Curve editor

The shared Keyboard and Mouse tabs use one curve editor view. Both use the
common Rust graph and handle geometry. Keyboard adds live filtered travel,
a [two-handle button range](../current/GAMEPAD_BUTTON_THRESHOLD_2026-11-16.md)
and a right-click history menu. A single key override controls the curve
and range. Without it both editors target global settings. The blue and red
markers use the same easing and duration as the curve when changing keys. Its profile document
reads and writes the same global, per-key and per-action INI fields used by the
mapping runtime. Separate mode uses the shared action selector rules and
gamepad glyphs. Each action curve is keyed by HID, pad and action. The graph
caches the sampled paths of sibling bindings. The digital range appears
when the active target uses buttons or the shared curve. Each editable
target has its own bounded shared Rust history. A draft belongs to its
original target, is discarded on focus or tab loss, and is written once on
release. Undo and redo move the history only after the profile save succeeds.

The Linux preset menu uses the shared curve matching and dirty-state logic.
Its filesystem adapter lists and stores Windows-compatible INI files in
`CurvePresets` under the HallJoy configuration root. Applying or reverting
re-reads the selected file and changes only the active curve. Saving the
preset leaves the current graph target selected, including when two presets
contain identical curves.

The Linux Input Overlay embeds the same HTML and JavaScript as the Windows
host. The Linux transport binds to loopback, uses the shared Rust request
parser, origin and cookie checks, and writes the shared JSON schema. The web
client reads the latest analog snapshot directly from the engine. Encoding
and socket I/O happen outside the mixer lock. Settings and layouts are
published as an immutable scene so the renderer can update while a Browser
Source is connected.

The [tester layout](../../src/HallJoyRust/src/tester_view.rs) places gamepad
cards, labels and report bars. Windows and Linux share the same fill geometry
from the actual stick and trigger values. Linux still uses a simpler
source status summary and currently has no MIDI tester card.
The [tab strip](../../src/HallJoyRust/src/profile_strip.rs) shares physical-pixel
background, borders, underline and label colors. Windows writes the tab chrome
straight into the clipped compositor bitmap for both display and capture. The
Linux window draws the same rectangles using the shared 200 ms retargetable
indicator motion. Both hosts place pointer targets using the rectangles they
paint. Tab captions use the shared single-line renderer in Linux and for
compatible selected Segoe UI fonts in Windows. The Linux viewport moves the page content with the indicator.
It records each visible page once on an inert layer and discards the paint
lists at completion or when bounds, scale, language or active profile change.
Two translucent horizontal samples approximate Windows directional blur.
The same Rust motion, visible-page and scroll calculations drive both hosts.
Each tab retains its own offset. Curve handles consume wheel input first.

The Linux adapter uses shared paint plans for page buttons, check marks and
sliders. Slider pointer positions and typed decimal values use the same Rust
range checks. A slider drag previews its value locally and commits on release.
Host text fields, popup menus, font fallback and sections of the page layout
still need comparison with Windows.

The [support banner](../../src/HallJoyRust/src/support_banner_layout.rs)
shares title, description, button and QR placement. The Windows test compares
the old and Rust geometry across the supported languages, DPI settings, widths
and banner variants. Linux uses the shared layout for input or output errors
and for the disconnected keyboard prompt. Join Discord and Copy link work
through the desktop host. Linux still needs the diagnostic log action, the
firmware-specific notices and the pause overlay.

The Linux QEMU test ran 29 ordinary tests and two isolated checks. It verified
drag and drop for two gamepads, profile persistence, right-click removal and
output through uinput. The existing interactive Linux archive contains
an earlier UI. Physical USB devices and interactive visual comparisons
were outside this software test.

The [shared combo renderer](../../src/HallJoyRust/src/combo_popup.rs) draws
its closed face, border, divider and chevron from the same geometry used for
caption placement and hit testing. It also supplies popup row colors. Windows
presents those pixels through the existing compositor while keeping its
popup/edit window, save and revert actions and selection animations. Linux
uses the same face and row palette for the profile selector, curve mode and
layout chooser. On a narrow window the profile selector uses the original
initial-letter button placement and provides a shortcut to Profiles. The
layout search keeps the popup open while typing. The popup rows use the same
Rust height rule and caption insets. Linux measures rows from the combo face,
uses the one-pixel border and adjacent row hit boxes, and clips long captions
inside each row. The Linux popup host owns placement, scrolling and input
delivery. Profile rename and delete inside the Linux popup remain to be ported.

[Single-line Rust captions](../../src/HallJoyRust/src/ui_text.rs) measure glyph
advances and fit an ellipsis using the same advance data. Both hosts cache
untinted masks, so tab-highlight and control color changes reuse the existing
text geometry. The Linux window uses them for tabs, profile and layout
selectors, popup rows, support banner buttons and the Remap add button. Linux
loads a locally installed face or the existing egui font. Windows uses the
installed Segoe UI face where it is already selected for a tab, combo face or
single-line control. Retained control measurements use the same Rust advances
in that case. The compatible Windows font uses the same caption renderer for
popup items and confirmation buttons. The font lookup is shared across visible
rows during a paint. Windows bitmap fonts, non-Segoe faces, font fallback,
complex shaping, wrapped captions and animated combo text use the host paths.

The December 9 Windows working image passed its exact-image checks and was
installed at `build/bin/Release/x64/HallJoy.exe`. SHA-256
`f19064e2488939820ceb28e672d295bac33fd7cb32664b4364383d0ec5d86094`.
The shared Rust tests passed (195 passed, one ignored). The Linux test suite
passed in Alpine/QEMU, including the new popup interaction test. See the
[Linux build receipt](RUST_MIGRATION_PLAN.md#окно-halljoy-в-linux).

The updated tab-strip Windows image (`18c1994ea442d8b5bc7bf8627e39cb5784d6487b8d39257af0d7664d78a33e9e`)
passed the exact pixel comparison with the previous painter, including wrapped
rows and partial damage. Eight Rust tests passed for strip geometry, animation
and viewport behavior. The [Linux build receipt](RUST_MIGRATION_PLAN.md#окно-halljoy-в-linux)
records the updated package and the QEMU run.

The caption update passed the Windows exact-image UI checks, including clipping
and complex-text fallback on a private desktop. The installed Windows image
has SHA-256 `90ab06e492042b4057e9e0b1816d3398ea5613a9ac7cbd98250eae2dac476c9a`. The
Linux QEMU suite checked that a color transition reuses an existing caption
texture. The [Linux build receipt](RUST_MIGRATION_PLAN.md#окно-halljoy-в-linux)
records the refreshed archive and test log.

The popup update passed seven Rust combo tests and the Windows exact-image UI
checks. The installed Windows EXE has SHA-256
`705942c49bec1821cc123420953f63a72828c180b6da98123a4b5c90694d2a70`. The Linux QEMU suite
checked adjacent rows, the shared row height, search typing and popup dismissal
by both choice and anchor click. The first Windows delivery attempt dropped one
HZ-94 fixture. The same candidate passed all 39 tester checks on the sequential
rerun before replacement.

Work remaining for the original interface on every platform:

1. Connect the Linux system adapter for Block Bound Keys and complete
   device-specific support actions. Remap already links to the setting.
2. Share control and tab text metrics, field editing and profile selector
   presentation. Finish focus, popup input and the transition compositor
   on the shared scene. Motion and scroll state already use shared Rust.
3. Compose Configuration, Gamepad Tester, Global settings, Profiles, Input
   Overlay, Mouse settings, MIDI settings and the layout editor on that scene.
4. Check both hosts with the same profile, locale, viewport size, DPI and
   pointer sequence. Leave windowing and system integration in the adapters.

## Profiles and rule editor, 2026-12-12

Both hosts measure localized labels and pass physical widths and DPI to
[profiles_page.rs](../../src/HallJoyRust/src/profiles_page.rs). The shared
functions plan the header, action groups, game rows and shortcut pairs.
The selector and the return shortcut use the same three decisions for
enabling, disabling and releasing a manual selection. Opening a card only
changes the selection in the browser.

Windows calls the Rust ABI through `halljoy_profiles_page.h`. Its window
controls, messages, file dialogs and live settings application still use
the Windows host. Linux uses native Rust calls, an egui file picker and a
worker for directory and X11 window enumeration. Keep focus acquisition and
shortcut delivery in the platform adapters. The shared tracker decides how
to respond to game focus, manual selection and Alt+Tab.

See [profile persistence](../current/GAME_PROFILES_V2_2026-10-03.md)
for the catalog and portable bundle boundaries.

## Global and Mouse settings, 2026-12-12

[settings_pages.rs](../../src/HallJoyRust/src/settings_pages.rs) takes
physical pixels and measured localized captions. Pass the available width
after margins and the scrollbar. The first call supplies the community
paragraph width. The second includes its wrapped height. Reuse the returned
bounds for drawing and hit testing. The host flags select tray, diagnostics
and reset rows. Linux keeps file import and virtual gamepad controls below
the shared section.

The Mouse page shares slider ranges, target selection geometry, the header
above the response curve, plot coordinates and elapsed-time reveal easing.
The preview follows the active engine sample. A profile change refreshes
the cached stick configuration. Wheel settings and visibility belong to
the window, while stick settings belong to the active profile. Windows
also uses Rust for the layout of the mouse blocking shortcut and exception.

The pause editor distinguishes recording, cancellation, clearing and split
mode. Hosts own key delivery and persistence. Clear becomes Cancel during
capture. Losing focus or hiding the page discards the pending capture.
Language changes invalidate cached content and keep the saved profile intact.
The Win32 host still presents controls and dispatches native commands.
The Linux host still handles egui events and exposes only available system
actions. Final host replacement and system integration have separate milestones.

## Remap and keyboard preview, 2026-12-12

Both hosts use [remap_edit.rs](../../src/HallJoyRust/src/remap_edit.rs)
for gamepad mutations and MIDI endpoint changes. Each drop has one commit.
The editor checks that the original assignment still exists and checks
capacity before moving anything. The Windows adapter publishes changed
axis slots and button mask words. Linux writes the edited profile and
refreshes its action indexes.

[remap_scene.rs](../../src/HallJoyRust/src/remap_scene.rs) supplies the
two piano presets, card changes, hint and palette motion, selection and
impact timing, gear outline, layout selection and packed key decoding.
The hosts supply pointer capture, menus, clocks and rendering commands.
The Linux preview caches hit regions in surface coordinates. Layout edits,
DPI, viewport and mouse reveal invalidate geometry. Input depth and
selection only change paint.

## Windows viewport release rule

All scrollable keyboard pages use one viewport architecture. A page-specific
scroll implementation, a timer-led frame patch, or moving visible child HWNDs
during scroll is not an acceptable release solution.

The scrollable tabs in order are Remap, Keyboard, Mouse, MIDI (when an
enabled MIDI device is present), Gamepad Tester, Global settings, Input
Overlay and Profiles. The tab strip keeps the selected page when MIDI is
inserted or removed. If MIDI is selected when it is removed, Remap opens.

## Shared viewport contract

`HallJoy/custom_page_surface.h` owns the common mechanics:

- `CustomPageSurface` stores content height, viewport offset, retained bitmap,
  cache invalidation and scroll performance counters;
- `CustomPageScrollController` owns wheel remainder, scrollbar thumb capture,
  track paging and cancellation;
- `CustomPageSurface_HandleScrollMessage` is the only active wheel/thumb/track
  state machine for these pages;
- layout and hit-test rectangles are content coordinates;
- `CustomPageSurface_ClientToContent` and
  `CustomPageSurface_ContentToClient` are the coordinate boundary;
- `CustomPageSurface_Present` rebuilds a dirty retained cache when necessary,
  copies the viewport slice and draws the common scrollbar;
- a scroll-only update changes `scrollY`; it does not rebuild unchanged content
  and does not reposition a forest of child windows.

Page renderers use `HallJoy/custom_page_controls.h` for shared dark-theme
primitives. Page-specific code describes items, layout, values and actions; it
must not implement another scrollbar lifecycle.

Rust generates and rasterizes paint commands for rounded panels, buttons,
chips, checkboxes and sliders in
[page_controls.rs](../../src/HallJoyRust/src/page_controls.rs). Windows presents
premultiplied pixels through the existing clip and transform and draws captions
through the locale-aware GDI path. Linux uses the same raster for Remap and
support banner buttons. Slider painting and mouse-to-value conversion share
one track calculation, including for Input Overlay and Mouse to Stick.
The Windows regression test compares 12 scenes across clipping, pixel-center
modes and control widths, with bounded tolerance for scan conversion edges.
It also compares slider input against `--legacy-ui`.

The Rust working build calculates scrollbar geometry and handles wheel
remainders, track clicks, thumb dragging and capture cancellation in
`page_scroll.rs`. The shared Win32 adapter applies the new offset and handles
native capture and invalidation. The retained content stays cached across these
operations. `--legacy-ui` selects the C++ controller. The built-in
`--halljoy-test-rust-ui` check compares both paths on the same wheel, paging,
drag and capture-loss scenarios.

Wheel detents animate the shared viewport over a 120 ms ease-out curve in
Rust. Consecutive detents in the same direction extend the target. Reversals
start from the shown offset. The Rust display pacer synchronizes frames with
the active monitor via DXGI and stops when the target is reached. The animation
uses elapsed time and respects the Windows client-area animation setting.
The frame updates the offset used by drawing and hit testing together. A direct
pointer action stops the motion at the current position. Hiding a page settles
its queued offset. Thumb dragging and track paging apply directly, and the
`--legacy-ui` path uses immediate wheel scrolling.

The same Rust pacer drives the Remap binding hint and dragged icon in the
working build. Each pacer starts a worker on its first animation and reuses it.
The worker waits without polling while idle or while a frame is queued. A new
animation has its own message ticket, so a queued frame from a cancelled
animation cannot advance the new one. The Win32 adapter applies the frame on
the UI thread. A short fallback wait keeps animation moving when DXGI cannot
supply frames.

A display-paced window adapter also drives dropdown motion, curve morphs,
toggle switches, movement and removal of keyboard binding icons, and the pause
pulse. Each owner stops its request before destruction. A new request has its
own ticket. Win32 supplies window placement, capture and presentation; the
frame clock and binding-icon easing are in Rust. Pause rendering reuses the
shared paint buffer.

Normal keyboard, Keychron onboard, pad report and visible Mouse to Stick
publishers coalesce changes through one Rust notification. It wakes a display
frame and the UI reads the latest snapshots for the preview, Configuration,
Gamepad Tester, MIDI, and layout editor. The maintenance tick still supplies
fallback updates. Mouse preview updates repaint only the visualization over the
retained settings surface.

During interactive sizing, Rust coalesces the pending client-size update. The
window adapter reads the latest client rectangle on the next display frame and
flushes it before ending the sizing loop. Programmatic resize keeps its
synchronous path. This bounds duplicate work from bursts of resize messages;
the size handler and presentation costs still determine how many frames reach
the display.

## Rendering ownership

Each scrollable page is one visible HWND and one composited visual result.
Labels, buttons, chips, sliders, closed combo faces, Remap cards and icons are
records rendered into the page surface. This prevents independent native
erase/paint lifecycles from exposing white frames or temporarily disappearing
elements while the viewport moves.

The Rust working build uses reusable Rust-owned 32-bit GDI buffers for
viewport paint. The existing page renderers keep their geometry, theme,
content, and input handling. The compositor clips and copies the invalid
region. The `--legacy-ui` flag selects the previous C++ paint buffer for
comparison. Tab animation snapshots still use the regular `WM_PRINTCLIENT`
path.

The retained page cache also owns a persistent memory DC and bitmap in Rust.
It keeps the allocated capacity separate from the current rendered dimensions.
A change in content width or height redraws the page into the existing bitmap
when it fits. Present copies only the rendered content rectangle, so unused
capacity cannot appear after a resize. Dirty content and language changes still
force a redraw. Scrolling and viewport height alone can reuse a valid page.
The legacy path remains available through `--legacy-ui`.

Input Overlay uses the same cache with retained vertical bands. On a
layout or content change Rust schedules the visible rows with a small
scroll margin. Scrolling inside retained rows copies those pixels.
Crossing a retained edge draws the missing rows and extends the interval.
A jump over a gap starts a new interval. The adapter clips both GDI and
GDI+ drawing to the scheduled rows, then presents only valid pixels.
The same route handles the screen and tab snapshots. The built-in UI
check compares the visible pixels against a full-content repaint.

The Rust window layout computes the banner and tab geometry from the client
size, keyboard bounds and DPI. During resize the Windows adapter sets the
new page bounds on the displayed pages. Hidden pages receive the latest
bounds before they are shown or captured for a tab transition. The
configuration shortcut prepares its page before calculating the scroll
target. The previous eager layout is available with `--legacy-ui`.

The Rust layout computes keyboard rectangles, notched contours and
Direct2D preview bounds. The same geometry drives the preview, exact hit
testing and both existing drag-and-drop snap rules. The optional mouse
panel adds the actual bounds of its native input windows to the hit model.

During Remap drags, the badge uses the projected binding order and the
existing key-icon layout, including the slot an appended binding will
occupy. Rust advances position, size, and glyph padding together on the
existing drag clock. Moving off the target reverses the sizing from the
current frame. The Windows adapter keeps the same backing surface and
reuses glyph pixels when the drawn size and padding stay at the same pixels.
Rust tests cover shared motion progress and detaching. The Windows Remap
check compares the projected rectangles with replacement, append, and
swap badge slots on the same key. All checks passed on the installed build.

Dropping early commits the binding immediately and continues the same motion
with the layered glyph. The committed badge retains its place in the key layout
while its pixels are hidden during the flight. Its screen destination follows
the current layout, and a profile change ends the visual flight. The green
outline has independent per-key opacity, so the former key can fade out while
the next one lights up. Hover state retargets from the current opacity and does
not keep scheduling frames after the final fade. Rust motion tests, the
Windows badge visibility and opacity checks, and 38 delivery cases passed.

On Windows, drops from the palette and between keys update bindings in memory
and release the pointer in the same handler. They queue the existing profile
autosave, which combines a burst of edits into one save after 350 ms and waits
while another captured left-button gesture is active. Profile switching saves
the outgoing profile and normal shutdown saves the active one.
The private-desktop Remap check exercises two consecutive drops and confirms
that both bindings are applied before their save messages are processed.

Windows binding edits, settings, language and pause shortcuts use the same
save worker. The UI captures INI data and the selected profile before queuing.
One worker writes and validates the snapshot, flushes it, and replaces the
destination atomically. While it writes, only the newest pending snapshot
is kept. Named profiles write their own bundle and update the base file's
global fields in one transaction. Explicit profile transactions and normal
shutdown drain older snapshots before writing, so a delayed save cannot
restore the old selection or overwrite newer data. Background failures reach
the existing save-error report on the UI thread.
The installed-image self-test checks snapshot order, preservation of Default
mappings during a named save, and preservation of the file when replacement
is blocked by a read handle.

A swap samples both landing flights on the same display frame. The displaced
badge starts at its original slot's size and takes the new slot's size en
route. Both final badges reserve their own layout positions while moving.
The green outline reaches full opacity in about 38 ms and fades in 160 ms.
The Rust timing and Windows swap-slot checks passed on the installed build.

The Keyboard and Mouse tabs crossfade amber and blue preview outlines on the
existing canvas scheduler. The mouse glow uses the same silhouette as the
gray shell and follows its visibility and reveal animation. Rust generates
premultiplied halo textures with a narrow interior reflection and a wider
outside falloff. The keyboard uses eight patches from one small texture, and
the mouse uses one silhouette texture. Direct2D retains those textures per
render target. Changing the tab only animates opacity, and resizing reuses
the same textures and keeps the hit geometry and tab positions unchanged.
The Rust fade and texture tests and the Windows contour and canvas checks
passed on the installed build.

During Windows' interactive sizing loop the preview and canvas bounds
follow the current model. When the transform first changes, the adapter
hides the native keyboard input windows once. The canvas still draws
their keys using the Rust geometry and the current analog depth. The
adapter applies the final coordinates and restores the input windows
when sizing ends, including a return to the original width. Setup,
layout rebuilds and resizes outside the sizing loop apply the native
geometry immediately. The built-in resize test checks that the canvas
stays above the tab strip while the old native geometry is still parked.

The normal child paint path handles the visible tab and other controls.
The keyboard and transition canvases use a Rust scheduler tied to the
compositor's refresh intervals. The scheduler coalesces requests and
creates a high-resolution waitable timer and a Windows thread-pool wait
on the first paced request. The wait posts a ticket to the UI thread.
Synchronous canvas paint can satisfy an already posted ticket. The
window owner cancels the wait and joins pending callbacks before freeing
the scheduler. Direct2D render calls run on the UI thread.

A queued keyboard resize frame can also satisfy the canvas's native paint
request. Parent background paint does not request another keyboard frame.
Geometry, live input, binding edits, and changes to the theme, language
or mouse panel request the relevant canvas repaint explicitly. The
legacy UI retains its dedicated frame waiters and parent paint behavior.

The mouse binding preview uses a single top-down contour drawn in Rust
with tiny-skia. The outline includes the openings at the front buttons and
the profile of the thumb buttons, with a transparent interior. Its dimensions
and seven clickable areas share one Rust coordinate system. Their paint,
label placement and hit testing use the same seven rectangles. The Win32
canvas reuses the shell bitmap on each Direct2D target and draws individual
button outlines, fitted labels, binding markers and live highlights over it. The outline fits the preview area when the keyboard
scales down. Mouse to bind is a global display preference and its section
contains the wheel's press duration, analog increment and decay settings.
Its sliders and the smoothing and return sliders reuse Input Overlay's row
geometry, drawing and slider hit mapping. A wheel direction assigned to a
stick or trigger shows its analog accumulator in the keyboard preview.
Bindings are edited in Remap and still receive mouse events while the preview
is hidden. Mouse to stick retains its per-profile settings.
The Mouse page reveals each body independently using the display clock,
clips its paint and pointer targets, and updates the scroll extent as it
opens and closes.

Analog depth changes and key animation updates request one shared preview
frame. The canvas reads the latest depth values on that frame. Individual
key windows remain input targets and the owner-draw fallback still
invalidates each dirty key. Configuration's live graph keeps its own
dirty-region update.

Keyboard preview animations use one high-resolution monotonic timestamp
per frame. The impact flash, selection, and gear effects keep their
existing timing and drawing rules. Rust prepares the key face insets, hover
outline bounds, label size, split analog fill and binding icon rectangles.
The icon hit areas use those same placement rules, including the ISO Enter
cutout. Direct2D still draws the result. The isolated Rust UI check drives the
real canvas through changing sizes and test depths, including a complete
press and release. It also compares pixel output and icon rectangles with the
C++ preparation path selected by `--legacy-ui`. Synthetic values stay within
these drawing tests.

The main window applies preview routing, UI timer changes and deferred
profile visuals when its visibility changes. Consecutive resize messages
at the same visibility only update the geometry. Native child invalidation
and each page's paint path handle the resized area. The legacy UI keeps
the previous visibility handling for comparison.

Position-only moves use the system window move loop. HallJoy saves the
position on its existing debounce timer after the loop exits. Normal
shutdown captures the current position. The Rust host subscribes to raw
mouse reports only while Mouse to Stick is enabled and input processing
is active. The digital keyboard subscription stays independent so
Pause and profile changes cannot drop keyboard notifications.

Input Overlay draws its two color pickers with the Rust palette rasterizer.
It computes the fixed hue once per saturation and value bitmap and the hue
strip's color once per row. The Win32 adapter keeps bitmap ownership and
the existing picker geometry and interaction. The built-in Rust UI check
compares pixels with the previous palette across several sizes and hues.

The profile selector at the right of the tab strip uses the Rust layout
calculation in the working build. Inserting or removing the MIDI settings tab
updates the strip, selector and combo face together. The Win32 adapter marks
the header and the previous and current selector bounds for painting. It
discards preserved pixels when moving the selector or resizing its combo.
The selector still uses the original full, compact and icon layouts and
keeps the active profile. The built-in `--halljoy-test-rust-ui` check repeats
native tab insertion and removal and verifies the affected paint regions.

The tab strip measures localized labels with the active font and lays them out
in Rust. It keeps one row when all tabs and the profile selector fit. It uses
two rows when they do not, reserving room for the selector on the right of the
last row. On very narrow windows, labels may be shortened with an ellipsis.
Rows stay in the same order during selection. The Win32 adapter uses the
same rectangles to accept pointer input through `WM_NCHITTEST`, identify the
clicked tab and paint its face. The page and transition start below the last
row's border.

The tab strip's Rust painter draws the original backgrounds, borders, labels
and moving underline. The usual `WM_PAINT` path uses the shared reusable DIB
and presents the dirty region without covering the page interior. The legacy
and `WM_PRINTCLIENT` paths use the C++ painter. Both painters move the
indicator between the rows at the midpoint between adjacent tabs. The
`--halljoy-test-rust-ui` check resolves mouse targets through Win32 on a
private desktop before dispatching clicks. It checks wrapped layout and
profile clearance in each supported interface language, and compares RGB
pixels including the bottom tab edge with the page's clipping applied.

The Rust tab transition plans camera movement, visible page offsets, capture
and prefetch order, and blur for each frame. Retargeting keeps the current
position and velocity subject to the existing forward speed bound. The Win32
adapter controls visibility and snapshot capture, and Direct2D submits the
frame. The `--legacy-ui` switch selects the C++ camera and frame planner.
The working EXE compares both planners across ordinary, reversed and
retargeted transitions at several viewport widths and frame intervals.

Dynamic regions may render live when their values genuinely change every UI
tick. Gamepad Tester bars are the current example. They still use the same
scroll controller, coordinate model and scrollbar; “dynamic” does not permit a
second scrolling architecture.

Configuration keeps the page's static controls in its retained surface.
The graph has its own plot cache, keyed by size, the curve, and sibling
curves. Rust owns the reusable top-down bitmap for the graph and a separate
bitmap for its static grid and background. A changed curve reuses those
static pixels, and a resize reuses the allocation while its capacity fits. Once the page surface is presented, the graph draws the plot, button
threshold, live marker and handles into the invalidated viewport. The curve
summary, weight hint and reset button are composed with it, before the
scrollbar. A mouse move during capture invalidates the visible graph and its
feedback rectangles without dirtying the page cache. Telemetry still
invalidates only the graph. The weight hint and its invalidation share the same
viewport coordinates, including scroll and extra graph height in Separate mode.

Rust samples the curve geometry, output range and morph into fixed-size buffers.
It prepares each curve's Bézier weights or segment lengths once and skips
handle updates when the resulting points are unchanged. The marker uses the
backend value directly and evaluates the curve when it needs to correct rounded
saturation or replace a missing value. With no key selected, the marker uses
the highest raw depth among tracked physical keyboard keys and projects it
through the global curve. It is hidden when that depth returns to zero.
Both native output paths collect the maximum during the existing preview
update. The Configuration tick compares the same marker sample used by
paint and invalidates only the graph rectangle when it changes. GDI+ draws
the resulting path and marker.
`--legacy-ui` selects the C++ sampler for comparison.

The Keyboard and Mouse graphs cache two palettes of the same active curve
over a shared backdrop. Both use the same path, stroke opacity and
top-to-bottom gradient fill. Rust blends the palettes in a circle centered
on the live marker. The opposite color is strongest at the marker and
falls off continuously across the entire radius. A cubic falloff in squared
distance brings the outer pixels gently back to the original curve color.
The blend rises smoothly from zero at 5%
to its full strength at 15% of raw key travel or normalized mouse speed.
Each marker update reuses both cached palettes and composites just the
rectangle enclosing the circle. The Windows offscreen UI check compares
the live stroke and fill to a reference curve drawn entirely in the
opposite palette, checks the horizontal and vertical falloff, and verifies
that the corners and backdrop keep their original colors. The softened falloff
passed the seven curve-graph tests and the Windows offscreen check for both
palettes. The 2026-12-09 working EXE also passed all 39 tester cases (SHA-256
`571baaad90bb54abf064b858922594dc6d50040b604f7e3517dee85b54141f13`).

Configuration uses the approved amber style. The interior handles have a
9.3 px outer diameter with amber rings around dark centers. Each guide uses a
single 1.7 px amber stroke with 6.2 px dashes and rounded caps. The guides are
drawn behind the handles. Weight subtly varies guide opacity. The offscreen
check verifies the rings, dashes and zero-weight contrast on both dark and
amber backgrounds. The working EXE passed all 39 image checks on 2026-12-04
(SHA-256 `03c381b4573c89c32e89c3a6c4172b3ed1f89abb46938a8ac3c1e8affc200237`).

Native controls may remain only as nonvisual compatibility/action controllers
or as transient popup/keyboard owners when replacing them would remove required
semantics. In particular:

- closed Configuration and Global combo faces are rendered in the retained
  page;
- their `PremiumCombo` HWND is shown only to own an explicitly opened popup and
  is closed before viewport movement;
- hidden Remap icon HWNDs preserve existing drag/action metadata, but never
  paint or move as scroll content; the selected controller is positioned once
  when a drag starts.

These compatibility HWNDs are transitional internal objects, not members of
the visual layout. New visible scroll content must not be added as child HWNDs.

MIDI settings use the same split via `CustomPageSurface_Paint`. The retained
content includes the curve, labels and controls. The viewport overlay draws the
last strike and live bound-key depth at the existing UI cadence. Telemetry
invalidates those regions only. Pointer drags preview a local profile draft,
then publish and save one edit on mouse release. Capture loss cancels the draft.

## State and invalidation

The page owns hover, pressed, focus, drag and edit state. A semantic value or
layout change marks the surface dirty. A viewport-only change invalidates the
window without invalidating the retained content cache.

The following operations must mark content dirty:

- settings/profile/layout changes;
- graph morphs and status text changes;
- hotplug-dependent visibility or labels;
- Remap pack/icon/action changes;
- animation state that changes rendered content.

Scrolling, scrollbar hover and thumb capture must not mark stable content dirty.

## Popup and input rules

- Hit testing converts the client point to content coordinates exactly once.
- Scrollbar capture belongs to `CustomPageScrollController` and is cancelled on
  `WM_CAPTURECHANGED` or `WM_CANCELMODE`.
- An open popup is closed before scroll changes its anchor.
- Wheel and thumb paths must remain responsive without `RDW_UPDATENOW`, native
  background erase, or a low-priority `WM_TIMER` scheduler.
- The shared keyboard preview is outside the subpage viewport. Its input dirty
  bits must invalidate it on every active subpage and must never be gated by the
  Remap tab.

## Enforced invariants

`tests/pre_release_ui_static_audit.py` and
`tests/factory_reset_static_audit.py` guard the active architecture:

- all six pages call the shared scroll controller;
- retained pages present through `CustomPageSurface_Present`;
- Configuration's retained callback excludes the graph and its live feedback;
  the graph is composed after retained presentation, before the scrollbar;
- Remap active layout does not call `SetWindowPos` or `DeferWindowPos`;
- Global active layout does not move child HWNDs;
- Configuration active custom layout and Spark rows do not move child HWNDs.

`tools/run_ui_scroll_stress.ps1` launches the production executable, activates
every real page surface, warms retained caches, sends bounded wheel/update
bursts, checks responsiveness and steady-state GDI/USER handle growth, then
requires a graceful zero-exit shutdown. It does not take screenshots and cannot
replace owner visual acceptance.

## Slow preview frames during Windows startup (2026-12-15)

The owner saw the keyboard above a blank white client area until the RTSS
frame limit was lifted. A slow Direct2D present can span the next display
interval. The Rust frame clock then posts another immediate preview request.
Repeated posted messages take priority over ordinary WM_PAINT dispatch, so
other children may never paint while the preview keeps updating.

After placement, App_Run now services pending damage on the visible,
non-minimized root and its children before entering the message loop.
The Rust pacer marks immediate posts in LPARAM. For these posts only,
the canvas checks QS_PAINT and services outstanding damage on the same
window tree before consuming the ticket. This happens outside the clock
lock. A synchronous paint can satisfy the ticket or destroy the canvas,
so recheck the window state and ticket before rendering. Timer posts keep
their existing path. No new FPS cap, forced invalidation, sleeps, input
changes or RTSS profile changes.

A separate private-desktop Win32 queue replay with 24 successive simulated
20 ms presents left a sibling panel invalid through all 24 old dispatches.
Servicing damage cleared the panel before the first simulated present.
The production frame pacer test covers initial child paint, ticket
cancellation, timer delivery and 16 consecutive four-interval frames.
The Rust library suite passed 357 tests with two ignored. The working
Windows image passed the Rust UI checks, 46 delivery cases, embedded
license and overlay checks. Installed SHA-256
`d927e3f329105fdd670a01d199fbb8d083bbd6c93861b1d2239a5a208a5b006c`.

Separate static checks still reference obsolete source anchors
(`DiscoveryThread` in analog_host_generation_static_audit.py and
`KeyboardUI_SaveBindingsAfterUserChange` in pre_release_ui_static_audit.py).
The broad native release check stopped at the former. The working image
was built and verified via tools/build_rust_mapping.ps1.

The replay demonstrates queue starvation, not a trace of RTSS itself.

### Follow-up on lost input with the limiter active

The initial paint fix alone was insufficient. With RTSS set to 30 FPS,
the owner's running window had 106 visible enabled descendants and no
pending update regions. Consecutive synchronous WM_NULL replies were
spaced about 33.3 ms apart. A synchronous probe can be answered while
hardware input and low-priority timers still wait.

A saved per-key override starts a one-shot gear animation on first draw.
Previously only the UI timer cleared its active flag. Under continuous
immediate posts the animation itself could prevent that timer from running.
Gear expiration now uses the same elapsed-time check on both the preview
and timer paths. After each canvas present, the outer Windows message loop
gives hardware input and due timers a bounded turn before resuming the
ordinary queue. This also covers ongoing animation and live analog changes.
Messages still go through the ordinary input policy, translation and dispatch.
There is no nested dispatch in the renderer or additional frame delay.

Private-desktop replay with a real 16 ms Windows timer and simulated slow
presents: zero timer deliveries in 1.6 s before, 22 deliveries through the
end of the one-second transition after. The image tests cover timer progress
with a posted frame pending and gear expiration including a wrapping tick.

The installed replacement passed the Rust UI image checks, 46 delivery
cases, embedded license verification, overlay checks and the main input
policy audit. SHA-256
`73bae7f0a7d1dd808692e546786318faa3c5073ab7b06cff50f2a970b807d6f4`.
The publisher relaunched the working app. RTSS stayed running with the same
global 30 FPS setting. In 90 WM_NULL probes spaced by a requested 5 ms
sleep, median synchronous reply time went from 20.729 ms to 0.100 ms
(0.080 ms on repeat). Both windows were visible and non-minimized.
This measures idle UI thread responsiveness, not click latency. Windows
denied external forced redraw on the elevated window. Verify physical
clicks, tab switching and continuous analog input with the limiter active.

## Release validation

Automated gates:

- static architecture audits;
- full production build and native test suite;
- six-page scroll stress with stable GUI resources;
- production lifecycle qualification with unchanged user state.

Owner visual gates on the exact final executable:

- fast wheel scroll and scrollbar drag in every page;
- no missing elements, white flashes, stale pixels or ghost trails;
- resize while scrolled and tab switch away/back;
- sliders, combo popups, text fields and Remap drag while scrolled;
- keyboard preview and Gamepad Tester releases never stick;
- motion is acceptable on the owner's high-refresh display.

No previous `Verified` label substitutes for this final visual gate.

## Retained control visual identity

A retained page must not approximate an existing custom control with a generic
button or a second renderer. `PremiumCombo::PaintRetainedFace` is the canonical
closed-face renderer for Configuration and Global settings. It uses the same
font, text alignment, arrow separator, border metrics, placeholder rules and
extra save icon as the popup-owning `PremiumCombo` HWND.

Rust calculates the face geometry for both the live control and the retained
page, including caption, arrow, and Save/Revert hit rectangles. The retained
paint reads a stable presentation without modifying the popup controller's
state. Rust also samples the popup slide and opacity, arrow rotation progress,
icon scale and label transition. The Win32 timer applies frames while a
transition is active. Interrupting opening starts the closing transition from
the last applied position and opacity.

The retained face is deliberately stable: opening a popup must not substitute a
different font or add a second focus outline. The controller may be visible only
while its popup is logically open. `PremiumCombo::MsgDropStateChanged` requires
the owning retained page to hide that HWND immediately after close, including
Escape, outside click and selection paths.

Encoding-sensitive glyph strings are forbidden for small UI icons. Remap's
gamepad-disable action reuses the vector power renderer; dirty profile state uses
the existing vector save icon rather than an appended Unicode status marker.

## Retained interaction semantics

Retained rendering does not weaken control behavior. Hit IDs are classified by
bounded domains rather than threshold comparisons. User binding mutations call
`KeyboardUI_SaveBindingsAfterUserChange`, which owns persistence plus the
global-profile dirty notification; direct active-binding saves in Remap paths
are forbidden by the static audit. Rust resolves palette and key drop actions.
The Windows adapter resolves the destination from the mouse-up coordinates using
the same hit geometry as the drag preview. If the profile revision changes, it
cancels the drag. Both sides of a swap are saved before its fly-back animation
starts. The animation suppresses the arriving icon until it reaches the key.

Input Overlay direction, depth source and label font follow the same hybrid
PremiumCombo contract: canonical cached face, content-coordinate hit testing,
and a hidden controller shown only while its popup is open. A choice control
must not emulate a combo by cycling text on button activation.

Because `PremiumCombo_Popup` is top-level, pointer wheel input targets the popup
rather than the hidden/anchored controller. `PopupProc` routes the unchanged
message synchronously to `ComboProc`. Only the controller may mutate
`hotIndex`/`scrollTop`; duplicating list-scroll behavior in the popup is
forbidden.

Wheel routing and option navigation are separate contracts. An open popup calls
`ScrollPopupWheel`, which may mutate only `scrollTop` and only if
`GetMaxScrollTop() > 0`. `curSel` and `hotIndex` are invariant under wheel
input. Fitting lists ignore the wheel; keyboard arrows retain option-navigation
semantics.

The Rust popup module calculates visible rows, action and inline editor
rectangles, wheel movement, keyboard highlight bounds and scrollbar geometry.
Paint, hit testing and the inline editor use the same Rust row plan. The
bottom border is excluded from row hits, including when more items exist below
the viewport. Win32 continues to host the popup and editor, apply capture and
focus, and submit the paint. The C++ comparison path is selected by
`--legacy-ui`.

In Configuration the retained combo face pairs down and up by control ID
before activating a closed face. Rust resolves the gesture. A down on an
open face closes the popup without arming another open. When a captured
native down hides its controller, the page can receive the corresponding
up and must consume it without opening the popup again. Capture loss or
cancellation resets the pending press. This applies to Mode, Preset and both
Spark selectors.

Configuration uses the Rust curve editor for handle positions, pointer hits,
drag bounds and signed wheel movement. The graph overlay and pointer path
project the same four points in content coordinates. Endpoints retain their
priority when handles overlap. Interior spacing adapts to narrow intervals
and the settings commit applies the same bounds.

The Configuration window routes motion and release to the captured graph
before page controls. It tears down the gesture on capture loss, cancellation,
focus loss, or page hide. A changed profile revision or curve identity discards
the remaining gesture. Win32 owns mouse capture, drawing and settings commit.
The Configuration page answers the native cursor request with the four-way
move cursor over the same handle hit area used by button down. It translates
the pointer to content coordinates after scrolling. Graph capture keeps that
cursor until release.

The legacy UI selects the C++ geometry and edit formulas for comparison.

Rust owns the curve edit history for the lifetime of a profile revision.
The global curve, each key override and each pad/action binding have distinct
undo and redo stacks. A captured drag with wheel changes records one step.
Only curve fields enter a snapshot. Reset, mode changes and preset comparison
use the same graph definition across the editor and history.

The graph opens the existing themed Undo/Redo menu with a mouse context click.
The choice is applied only while its profile revision and curve target still
match. The adapter starts the curve animation before committing the history
snapshot and refreshes the selected preset’s dirty state. The main-window
keyboard policy still filters implicit editor shortcuts.

Configuration resolves the active curve action by pad and action ID in Rust
and falls back to the first available assignment when that ID disappears.
Rust decides when the Separate toggle and button threshold appear and supplies
the sidebar geometry for both drawing and hit testing. The stored Separate
setting still reserves space for the sidebar when Override is switched off.
Win32 supplies the binding list, persists curves and starts their transitions.

The digital-button threshold uses Rust for its section geometry, pointer
dispatch and drag completion. The shared slider maps pointer position to
thousandths on the 0.1% to 100% range. The Win32 adapter captures the pointer
before arming a draft, updates only the selected threshold, and stores the
original value and inheritance flag for cancellation. A changed profile
revision discards an outdated draft. The threshold section and chart marker
repaint from viewport rectangles while the page cache stays valid during
dragging.

Rust classifies the curve preset rows, finds the first matching curve when the
editing target changes, and compares edits with the displayed preset to drive
Save and Revert. The catalog retains parsed curves by last-write time and file
size, then drops the cached rows when the combo is rebuilt. Explicit Apply
and Revert still open the displayed file. Save, Rename and Delete resolve
the item to its displayed file path. After a successful create or save, that
preset stays selected even if another preset has identical curve values.
Delete confirmation tracks the file path and keeps the existing Shift action
and timeout. Windows filename handling, the INI format and atomic writes
continue through the shared storage code.

Configuration uses a single Rust layout for the curve header, mode and
preset controls, and the settings below the graph. The Windows adapter
passes the current DPI, dimensions and visibility flags and translates
content coordinates to the scrolled viewport. Rust supplies the hit target
and sensitivity slider mapping for the lower controls. Drawing, hit testing,
popup anchors and scroll extent share the returned rectangles. Native text
measurement, window focus and pointer capture stay in the Windows adapter.
The lower layout finalizes its scroll extent from the last visible row.
Block Bound Keys expands or collapses over 170 ms. The same Rust layout
drives the clip, hit targets and scroll extent as the settings slide into
place. The upper editor stays cached during the reveal.

The Configuration threshold section reserves a shorter band below the slider.
Only the applicable threshold warning or per-key override hint uses that band.
Both the viewport invalidation and the controls below it use the compact bounds.

Remap builds one Rust layout for each retained draw and pointer lookup. It
provides gamepad and MIDI card geometry, icon cells, popup anchors and scroll
extent in content coordinates. The Win32 adapter translates the scroll offset
and maps the returned item to the existing action. Rust locates the icon
directly from its row and column, including the dedicated row for Shift, Ctrl
and sustain. Hidden native controllers still carry the binding metadata and
handle capture. Each gamepad card shares one brush for its tiles.

### Binding icon text at high DPI (2026-12-12)

The shared Rust renderer sizes letters from the painted shape after padding.
ABXY use 0.62 of the circle diameter, LT/RT and LB/RB use 0.50 of the tile
width, and stick labels retain 0.80 of the inner cap. The typeface measures
the full label and scales it down as one unit if the bearings need space.
The icon rectangle already includes display scaling. Applying DPI again or
capping the text in device pixels breaks the proportions. The fallback and
MIDI tiles now also scale with their bounds.

The Windows Rust test compares the white glyph area relative to the icon at
100, 125, 150, 200 and 300 percent using the same Segoe UI Bold font.
The existing automatic renderer comparison covers both states and padding
values. These checks do not replace the owner's visual review.

### Slider rows and desktop editors (2026-12-12)

The Rust module `page_controls::slider_row` takes physical pixels, DPI,
measured caption width and wrapped text height. The Windows adapter calls
`halljoy_slider_row_v1` and Linux calls `SliderRow::layout` directly.
Standard controls, overlay effect switches with strength, and compact mouse
sensitivity share this calculation. The last variant stays within the
520 logical pixel graph. If the track would be shorter than 90 logical
pixels, the label moves above the slider and its value. The host still
measures fonts. Only the Windows build without Rust retains the legacy
row calculation.

Linux uses `desktop_fields.rs` to place controls, cache track textures,
paint value chips and manage numeric drafts. One field owns the focus
throughout an edit. Commit through `parse_slider_number` on Enter or blur.
Discard the draft on Escape, after hiding or disabling a field, or when
the source value changes. Editing uses integer ticks and preserves finer
stored sensitivity until the owner actually changes it. Mouse sensitivity
uses the Windows percentage range. The layout editor distinguishes key
positions from key sizes by axis index, independently of translated labels.

Text fields for profile names, rules, presets, layouts, paths and overlay
colors use the shared Rust round-box rasterizer. Linux still relies on
egui for text input, selection, cursor movement, IME, clipboard and focus.
The two desktop hosts now share the overlay color picker described below.

## Curve toolbar and preset actions (2026-12-12)

Both desktop hosts use the Rust configuration layout for the mode selector,
preset selector and reset button. Measure translated labels and choices in
physical pixels before computing positions. The keyboard row wraps above
the preset when the preferred width exceeds the available space. The mouse
row has only mode and reset. The same miniature graph rasterizer draws both
accents and the pressed, hover and disabled states. Reset changes the inner
points and weights only. The Windows host caches rasterized symbols per thread
and retains the older drawing path for fallback.

The popup row and face reserve independent hit areas for Rust-rendered save,
revert, rename and delete icons. Windows image checks compare untouched areas
exactly and allow antialiasing differences inside the icon bounds. Linux uses
the popup row editor for new names and renames. The delete confirmation
belongs to a preset file and expires after 1600 ms. Linux still uses egui
for popup lifetime, scrolling, focus and editing. The headless pointer test
drives the actual wrapped toolbar and checks persisted preset values.

### Desktop rendering and layout editor, 2026-12-12

The shared Rust overlay editor owns HSV state, color row geometry, pointer
mapping and palette pixels. Windows uses the C ABI in halljoy_overlay_palette.h.
The Linux host caches hue-dependent textures and draws the indicators separately.
The idle editor uses the same caption mask even on hover. Focused text input,
selection, clipboard and IME remain host controls. Layout browsing groups variants
by brand and model without changing the saved layout identifier. Profile card
selection is separate from activating a profile.

On desktop, a profile card uses the first assigned game in rule order.
The 28-point icon sits between the active dot and both text lines. Empty
profiles keep their original text bounds. Cards and rule rows resolve the
same saved path, recent executable or filename. Windows, Linux and macOS
share a bounded background loader across selections. A 140 ms fade replaces
the initial letter when pixels arrive. The letter remains visible when
no icon is available. The icon has no independent input target.

Both desktop hosts use editor_canvas.rs for fitting, zoom about the cursor
and pixel grid generation. Four golden cases cover the previous Windows raster
with fractional and negative origins. The canvas retains a single texture for
the current view on Linux. Moving a key reuses it. Windows keeps its bitmap
cache. The C++ fallback remains available to standalone model checks.
The Linux editor occupies the main client area during editing. It has a
separate draft, camera, guides and history. The same flow serves the profile
and overlay. Linux uses Save As for custom layouts. The inspector, key drawing
and gestures still have host-specific code.

The desktop plot uses the shared curve plan, output range and LiveTint. Linux
draws the line and fill as a mesh and subdivides near the sample. The test
suite exercises pointer paths and multiple window sizes without opening a
desktop. It does not certify screen-level equivalence or font availability.
