# HallJoy Custom UI Architecture

## Release rule

All scrollable keyboard pages use one viewport architecture. A page-specific
scroll implementation, a timer-led frame patch, or moving visible child HWNDs
during scroll is not an acceptable release solution.

The reference is no longer a single page. The contract is shared by:

- Remap;
- Configuration;
- Gamepad Tester;
- Global settings;
- Input Overlay;
- Mouse settings;
- MIDI settings, visible only for an enabled MIDI device.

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

Rust generates paint commands for shared rounded panels, buttons, chips,
checkboxes and sliders. The Win32 adapter submits those commands to the page's
existing GDI+ context and draws captions through the existing locale-aware
GDI path. The current clip, transform, antialiasing and font selection apply
also to the Rust commands. Slider painting and mouse-to-value conversion use
one track calculation, including for Input Overlay and Mouse to Stick.
The Rust UI test compares the plan's rendered pixels and slider input against
the C++ path selected by `--legacy-ui`.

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

Configuration's live graph follows the same rule with an explicit two-phase
composition. `KeySettingsPanel_DrawGraphRetainedContent` renders only the
cacheable plot and curve into the page surface. After
`CustomPageSurface_Present`, `KeySettingsPanel_DrawGraphViewportOverlay`
renders the current analog marker and then the editable handles in viewport
coordinates. Rust samples the curve geometry, output range and morph in a
fixed-size buffer. The sampler prepares each curve's Bézier weights or segment
lengths once. The marker uses the backend value directly and evaluates the curve
when it needs to correct rounded saturation or replace a missing value.
GDI+ draws the resulting path and marker. The existing controls own handle
edits and profile writes. `--legacy-ui` selects the C++ sampler for comparison.
A telemetry tick invalidates only the graph rectangle and keeps the retained
page cache valid.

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
- Configuration's retained callback cannot call the complete graph renderer;
  the live graph overlay must be composed after retained presentation;
- Remap active layout does not call `SetWindowPos` or `DeferWindowPos`;
- Global active layout does not move child HWNDs;
- Configuration active custom layout and Spark rows do not move child HWNDs.

`tools/run_ui_scroll_stress.ps1` launches the production executable, activates
every real page surface, warms retained caches, sends bounded wheel/update
bursts, checks responsiveness and steady-state GDI/USER handle growth, then
requires a graceful zero-exit shutdown. It does not take screenshots and cannot
replace owner visual acceptance.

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
are forbidden by the static audit.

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
