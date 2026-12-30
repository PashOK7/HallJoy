# Input Overlay Notes

## Layout selection, 2026-12-30

The [layout selector](../current/LAYOUT_BRAND_MODEL.md) writes the existing
InputOverlay LayoutPresetName. Only a committed change updates a running
scene. The empty value follows the main window including assigned keys.
Each compact choice uses normal editor geometry, profile curves and the
existing stream format. No restart or change to the main keyboard is needed.

| Choice | Keys |
| --- | --- |
| WASD only | W above A, S, D |
| Arrow keys only | Up above Left, Down, Right |
| WASD + Space | Movement and a wide jump key |
| WASD + Shift + Ctrl + Space | Movement, left Shift, left Ctrl and Space |
| QWER + DF | Q, W, E, R above D and F |
| DFJK | Four adjacent rhythm lanes |

A preset removed in the editor is omitted from the selector for that session.
The model browser keeps custom layouts available and omits compact choices.

## Shared low-latency path, 2026-12-27

The current path supersedes the older delivery descriptions below. The same
Rust modules and embedded HTML serve Windows and Linux. Keep the existing
Browser Source URL, size, transparency, effects, depth source, profiles and
refresh setting. After an upgrade, reload the browser tab or refresh the OBS
source cache once to pick up the embedded script. An already loaded older
page can still use the host, but it keeps its original renderer.

### Input and transfer

- The mixer publishes a borrowed depth table to a 64-slot ring. A mask of
  64-word blocks covers the whole table, including extended controls. A
  clear bit means positive zero even on slot reuse. The sequence check and
  atomic payload still protect readers that fall behind. There is no browser
  work or socket wait on the controller path.
- Wait for a change before applying the stream rate limit. At the deadline
  take the newest snapshot. No pacing timer is armed after a lone report.
  Retained history can recover complete taps within 40 ms between neutral
  endpoints. A lost history, scene change or disconnect invalidates that
  history. The current level always wins over a prior excursion.
- Fetch the page to establish a local session and get the scene and revision
  from `/state`. Request `/stream?after=<revision>&scene=<scene>&delta=1`
  only if the host offers `X-HallJoy-Delta: 1`. Its response must confirm the
  extension. The ordinary stream, long-poll `/live` and JSON remain usable.
  Origin, cookie, host and concurrency rules still apply. A failed stream
  restarts from an absolute state and uses bounded retries.
- Each packet is a little-endian u32 body length, then a one-byte kind.
  Kinds 0 and 1 carry the inactive or active absolute table of raw and
  mapped u16 pairs in layout order. Kind 2 requests resynchronization.
  Kind 3 is a heartbeat. Kind 4 contains a u16 count followed by that many
  (layout index, raw, mapped) u16 triples. Its baseline is the requested
  snapshot and then the preceding state on that connection. A missing
  baseline, reactivation or dense change sends the full table. On 103 keys
  a single changed key costs 13 bytes instead of 417, including framing
  and excluding transport headers and taps.
- Active packets can end with extra triples for measured tap peaks. A
  zero-count delta can carry only taps. Layout indices must be in range
  and strictly increasing within each list. Depths are 0 to 1000. The
  client reads batches directly and buffers at most one split packet.
  No stale press is replayed after a lost session. A complete unseen tap
  can appear for one paint if still fresh. It does not delay an already
  visible release or alter the gamepad.

### Browser work

A single pending animation callback covers intervening changes. Smoothing
continues until settled. A final timing sample preserves the frame interval
for the next transition after idle. The stream watchdog, retries and the
five-second metrics report run independently. Idle scenes do not poll the
display clock. The synthetic and legacy polling paths remain separate.

Pack idle faces and labels in a device-pixel atlas, keeping the original
face, reflected light and label order. Only changed bounds and intersecting
contributors need redrawing. Include neighboring rims, the ISO notch,
scaling and both the old and new glow. A saturated glow can be reused at
its original gradient phase. Wide, dense and custom layouts can fall back
to normal drawing. No resolution, strength or depth steps were removed.

Cache limits per page use units of 1,048,576 pixels. The atlas has 8 units,
key sprites have 12 (512 entries), labels 2 (256 entries) and saturated
glows 4 (16 entries). Oversized images still draw. These limits cover
retained bitmap dimensions. Temporary raster surfaces, the main canvas,
browser bookkeeping and graphics driver copies have separate costs.

### Regression and timing checks

- `node tools/tests/overlay_latency.cjs` exercises the embedded script with a
  controlled frame clock and fragmented, batched and malformed packets.
- `python tools/check_overlay_rust.py --exe <binary>` checks the real local
  server, 24 transitions each for long polling, full streaming and delta
  streaming, connection limits, request framing and shutdown.
- `node tools/tests/overlay_reconnect.cjs <binary>` replaces an isolated host
  on the same port and checks release and renewal with the page kept alive.
- Optional `node tools/tests/overlay_render.cjs <binary>` uses Node 22,
  Playwright and a headless Chromium browser. Set `HALLJOY_CHROMIUM` for a
  custom executable. The default Windows target is the Release candidate.
  It checks the embedded script, idle behavior, acceptance of the real
  metrics request, a 64-transition sequence and RGBA equality of partial
  and full repaint on four styles at three scales. Timings include the JS-to-Node test signal and stdin pipe.
  Submission and forced software readback answer different questions.
  Neither measures USB, OBS composition or display scanout.
  Add `--workload` to print five repeatable 1600 × 800 raster timings
  (W, Space, WASD, five widely spaced controls, binary Space) in both
  browser modes. Each case warms the caches for 80 frames, then replays
  the same 80 inputs at scale 1. This isolated measurement uses full tables,
  disables smoothing and forces a one-pixel readback. Compare like browser
  versions and machines. No hardware-dependent time is a pass condition.

Read `overlay.server` for input and socket timing, `overlay.browser` for
first and latest pending updates and draw work, and `overlay.delivery` for
packet kinds, failures, timeouts, longest active frame interval, gaps over
33 ms and largest read batch. All are aggregate counters in the existing
log. A batch or coalesced update alone does not establish a lost input.
Fetch durations include idle time. Browser draw time can exclude GPU work.
For high gaps with a healthy stream on a software-rendered browser, compare
the same input with just Bloom disabled. Keep smoothing and other controls
the same. This is an optional troubleshooting step. Defaults are unchanged.

See the [local qualification record](../current/RUNTIME_WORK_2026-12-26.md#input-overlay-2026-12-27).

## OBS input delivery, 2026-12-21

At 60 fps the old page could spend a whole extra 16.7 ms frame on a key
transition. Its paint callback started a fetch and drew the previous sample.
A 3 ms setting still left the receive tied to the 60 Hz paint clock.

Windows and Linux share the Rust server and the same page. The mixer advances
a revision on depth changes, including unbound keys and releases. Pause,
scene replacement and shutdown also wake waiting clients. Each browser
keeps one receive open independently of canvas painting. A slow client
gets the latest state. An entire tap between two samples can still disappear.

- Bootstrap with the usual session and `/state` JSON. Read
  `X-HallJoy-Revision` and `X-HallJoy-Scene` as decimal strings.
- Send `/live?after=<revision>&scene=<scene>` with the same host, origin
  and session checks. The server waits up to one second if the revision
  matches. The wait holds no mixer or scene lock. Read the revision before
  sampling so concurrent changes can cause a repeat but cannot hide a release.
- For unchanged geometry and settings, read two little-endian u16 depths
  (raw, output) per key in layout order. For a new scene, replace the
  full layout and settings from JSON. A restart renews the session and
  recovers via `/state`. Hosts without revision headers use frame polling.
- Refresh the Browser Source cache once after replacing a pre-update EXE.
  The page already loaded in OBS otherwise continues to run the old code.
  OBS capture, browser compositing, smoothing and keyboard report timing
  can all affect the final recording independently.

Check the actual page script with `node tools/tests/overlay_latency.cjs`.
The optional argument is the old HTML file for a paired comparison.
The release check in `tools/check_overlay_rust.py` drives 24 alternating
Space transitions through the isolated executable's inherited pipe.
It uses no physical input and leaves user profiles and OBS scenes alone.

Local verification on Windows, 2026-12-21 (EXE SHA-256 prefix
`12692333151C5AEE`). The 24 pipe-to-HTTP transitions had a median of
0.137 ms and a maximum of 0.174 ms. The local 100-key scene returned
400 bytes for a live update and about 8.2 KB for JSON. The saved 3 ms
interval, output mode and disabled smoothing were retained.

Headless Chrome ran both pages against the same candidate, with a loopback
proxy, the isolated 103-key scene, a 3 ms interval, output depth, smoothing
off and a 60 Hz frame gate on the browser refresh clock. Across 32
alternating Space transitions per page, the time from initiating the test
signal to drawing Space at or across 50% was about 27 ms median / 36.2 ms
p95 before and 14 ms median / 20.0 ms p95 after. The ungated cold run with
default settings had large timing spikes on both pages (up to 819 ms).
These are measurements of the browser test harness. They exclude physical
USB input and final OBS frame composition. Do not infer a maximum latency
from the warmed run. The deterministic 60 Hz case in the Node test removes
one frame at the chosen event phase (29.17 ms to 12.50 ms).

Local evidence and rollback archive are under
`.local/backups/obs-lag-20261220/` (see `overlay-build1.log`,
`overlay-chrome4.log`, `measure.cjs` and `before.zip`). The build's
candidate checks passed. The unelevated publisher stopped on a running
elevated Rust window with an unrecognized window class. After a verified
close the same checked candidate was installed with the standard publisher,
restarted and checked against the live session on loopback.

## Shared editor and server state, 2026-12-14

The Windows overlay text editor and Linux panel use the Rust module
`overlay_field` for port and color values. A draft can be incomplete.
Starting the server requires a valid port in the range 1–65535. A sign,
a sixth digit, zero or overflow cannot select a different listening port.
An RGB color has six hexadecimal digits with an optional leading #.
The Linux panel keeps an invalid port after focus changes, including the
separate mouse press and release frames of a click on Start. Escape while
editing discards the draft. Copy feedback lasts two seconds on both systems.

A Linux scene replacement is published only on success. If the scene fails,
the server stops and reports the error so clients cannot read key values
against the previous geometry. The user can retry after changing the layout.


HallJoy now has an `Input Overlay` tab next to `Global settings`.

Current state:
- the tab controls a local HTTP server for OBS Browser Source;
- default URL is `http://127.0.0.1:8765/`;
- `/` serves a transparent webpage that renders the active HallJoy keyboard layout;
- `/state` returns JSON with key geometry plus raw/output HE depth in milli-units.
- press depth is rendered as a solid fill, with bottom-to-top or top-to-bottom direction.
- depth display can use either post-curve output (`After curves`) or real raw key depth (`Raw press depth`) for OBS.
- analog glow intensity scales with current press depth.
- key border intensity, inner ring, and outer glow scale with analog depth.
- visual effects can be toggled individually: smoothing, glass keys, rim lighting, bloom, edge sweep, micro-scale, and label contrast.
- each visual effect has its own normalized `0-100%` strength slider in the `Input Overlay` tab.
- the `Input Overlay` tab edits refresh intervals from 1 to 100 ms on both desktops. Loading an existing profile still accepts values through 250 ms.
- The Rust editor positions the server buttons, address, port and mode fields from measured translations. Style and refresh sliders share the physical-pixel layout with the Windows page. Narrow windows put the refresh track below its caption and wrap long labels.
- Both servers reserve up to 16 clients with a five-second idle deadline. On shutdown the Linux listener wakes idle connections before joining workers.
- indicator and label colors are selectable through a compact HSV palette plus editable `#RRGGBB` values. The main square maps saturation horizontally and value vertically, so the left edge gives grayscale, the top-right gives saturated bright color, and the bottom gives black; the slim side strip selects hue.
- color picker rendering keeps separate cached DIB palettes for indicator and label color, so dragging inside the HSV square reuses prebuilt pixels instead of regenerating the gradient on every repaint.
- color picker drags are locked to the control part where the mouse press started: saturation/value square drags cannot accidentally become hue-strip drags, and hue-strip drags cannot jump into the square.
- color picker UI keeps its own hue/saturation/value cursor state, so dragging into black or grayscale does not reset the hue strip or teleport the selector to the generic black corner.
- the overlay defaults to green `#00FF72`, top-to-bottom raw depth, and tuned effect strengths. The default 1 ms minimum limits how quickly the browser can start another receive. An existing saved interval stays in effect.
- the browser measures the selected interval from the start of the last request. An idle receive usually satisfies the interval before input arrives.
- the `Input Overlay` tab uses a custom styled scrollbar when its controls do not fit vertically.
- overlay settings are saved as global app settings: port, fill direction, depth display mode, visual effects, effect strengths, refresh interval, and indicator color.
- if the overlay server was running when HallJoy closed, it starts automatically on the next launch.
- overlay transport uses HTTP keep-alive for live updates. Live request durations include time waiting for the next input.
- OBS-side drawing is paced through `requestAnimationFrame`, so a 1 ms overlay interval no longer forces hundreds of browser repaints per second.
- OBS overlay rendering now uses a single canvas instead of many dynamic DOM nodes, avoiding mass CSS `box-shadow`/layout work when many keys are pressed at the same time.
- the canvas is retained after smoothing converges and is redrawn only for resize, layout/style changes, or a visible key-depth change. An unchanged heartbeat keeps the existing canvas.
- key visuals are sprite-cached by size, color, effect settings, fill direction, and press depth bucket so expensive glow/blur work is reused across frames.
- key label text is cached separately as bitmap sprites, avoiding per-frame text shadow rendering.
- sprite and label caches are bounded at 512 and 256 entries and use constant-time insertion-order LRU eviction, preventing an animated or long-running page from growing them without limit.
- key label sprites now support stream-side style controls: font preset, text size, shadow strength, and independent label color. The font preset list includes neutral UI, condensed, heavy, arcade, rounded, mono, narrow, compact UI, Comic Sans, Japanese Gothic/Mincho, MS Gothic, and fantasy-style options. These values are saved in settings and included in the label sprite cache key.
- cached key sprites include a subtle top sheen highlight for a richer pressed-key look without adding per-frame cost.
- Glass keys are rendered as a full material inside the cached key sprite: dark glass depth, bevel, inner lens reflections, subtle diagonal specular, prism edge separation, and under-glass caustics from the key's own HE fill.
- Adjacent pressed keys add live light only inside a thin bevel/rim mask that matches the key edge thickness; light is computed from key rectangles, so wide keys illuminate the overlapping rim span instead of acting like a point source.
- Rim lighting is normalized so `50%` matches the tuned bevel-lighting look while `100%` remains available for a stronger stream style.
- Bloom, Edge sweep, and Label contrast now have distinct visual responsibilities: Bloom controls the outer aura/fill glow, Edge controls the bright edge line and active border, and Label contrast controls text outline/halo.
- Bloom renders only as a separate lower canvas light layer. The external glow is no longer baked into cached key sprites, which prevents sprite-edge clipping and square halos; it uses circular/elliptical multi-stop fields with zero-alpha edges.
- New default effect set is based on the tuned stream look: all effects are enabled, Smooth response is `39%`, Glass is `50%`, Bloom is `33%`, Edge sweep and Micro-scale are `50%`, Label contrast is `0%`, and Rim lighting is `50%`.
- old overlay strength settings are migrated to the normalized scale through `StrengthScaleVersion=5`; the previous `0%` Glass look now maps to `50%`, true `0%` disables the glass material visually, and the previous `359%` Rim lighting look maps to `50%`.
- smoothing is time-based rather than frame-count-based, so the feel stays consistent if OBS/browser frame pacing changes.
- perf logging is emitted as `[overlay.perf]` about every 5 seconds while the overlay is being polled; Release builds also write it to `overlay_perf.log` next to `HallJoy.exe`. It includes server request/build/send timing plus browser-reported fetch/render/layout timing.
- `tools/run_input_pipeline_profile.ps1` profiles the production Irok-to-browser chain in idle, real-page and animated-stress phases. It measures the full HallJoy and browser process trees separately, attributes persistent worker and residual short-lived CPU, verifies physical Spark transaction timing, hashes evidence, preserves user state and rejects surviving processes.
- the overlay page has a synthetic render-probe mode for local testing without OBS or physical key presses: `/?synthetic=1&active=32&hz=2.2`. It fetches the real layout/settings once, then emulates HE key depth in the browser so `tools/overlay_synthetic_probe.ps1` can stress the canvas/effects path automatically.
- `HallJoyTests` also contains a native Blend2D overlay render benchmark. It does not open Edge or OBS; it renders a 1280x720/84-key stress frame into a native bitmap so renderer experiments can be measured without browser background noise.
- SparkLink analog polling is paced row-by-row instead of bursting all matrix-row route requests back-to-back, reducing pressure on the keyboard firmware while preserving live HE depth for the overlay.
- Configuration has a temporary `Log Missed HID Presses` diagnostic toggle for SparkLink: when enabled, HallJoy logs `[backend.spark.missed_hid]` if analog depth crosses 50% but no matching physical HID key-down arrives within the diagnostic window.
- SparkLink/Sayo overlapped HID I/O reuses a per-thread event instead of creating and closing a kernel event for every 1 ms read/write transaction.
- SparkLink normal HID transactions now reuse per-thread packet buffers instead of allocating vectors for every 64/65-byte read/write.
- The `Input Overlay` settings tab is moving to a custom single-HWND renderer. The page uses the shared `CustomPageSurface` retained-scroll module: content is cached as one offscreen bitmap and scrolling copies the visible slice, which removes child-control scroll artifacts. During manual scroll tests HallJoy logs `[ui.overlay.scroll]` with paint count, approximate paint FPS, paint cost, and cache rebuild cost in Debug builds so perceived smoothness can be compared with measured repaint timing.

Next implementation steps:
- add visual style controls for stream layouts.
