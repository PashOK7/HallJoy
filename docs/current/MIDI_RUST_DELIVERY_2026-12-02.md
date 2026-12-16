# MIDI core in the Rust working build

The working EXE is built by [build_rust_mapping.ps1](../../tools/build_rust_mapping.ps1)
at build/bin/RustMapping/Release/x64/HallJoy.exe. That entry point compiles the MIDI
feature in. Start with **Remap > Add MIDI Device**, bind a note and use the **MIDI
Tester** to see computed and submitted values. Choose an existing Windows MIDI
output in the MIDI device controls. Leaving the output unselected enables monitor
mode. New profiles still start with one gamepad and MIDI disabled. Ordinary
release packaging follows the separate release policy in the [MIDI roadmap](../development/MIDI_ROADMAP.md).

## Send MIDI to FL Studio on Windows 10

1. Install a virtual MIDI cable if one is not already present. With
   [loopMIDI](https://www.tobias-erichsen.de/software/loopmidi.html), create a
   port named `HallJoy MIDI` and leave loopMIDI running. With
   [SBVMIDI](https://springbeats.com/sbvmidi/), use one of its existing ports.
2. In HallJoy, open **Remap > Add MIDI Device**, bind a note or apply
   **Piano preset...**, and choose the cable in **Output**. Press
   **Refresh ports** if you created the port after opening HallJoy.
3. In FL Studio, open **Options > MIDI settings**, select that same cable
   under **Input**, and click **Enable**. Select an instrument and play
   a bound key. The MIDI activity indicator confirms that FL Studio
   receives the messages.

HallJoy remembers the selected output by name. Its connected status means
the output opened successfully. FL Studio's activity confirms delivery to
the DAW. See the [FL Studio MIDI settings manual](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/envsettings_midi.htm).

## Block bound MIDI keys

Use **Block Bound Keys** in **MIDI settings** to suppress the normal Windows
keystroke for a MIDI-bound key while the selected MIDI output is connected.
The MIDI checkbox is independent of the gamepad checkbox and is saved with
the profile. Existing profiles start with MIDI blocking off.

Enabling the checkbox reveals **Keep Alt and Tab unblocked** and **Toggle
shortcut**. They are separate application preferences for MIDI. The shared
shortcut engine accepts digital and analog keys and prevents assigning the
same shortcut to another command. The subcontrols collapse when blocking is off.

The **Block Bound Keys** link in **Remap** uses the normal animated tab
transition to **Configuration**. It scrolls to the gamepad checkbox and
highlights it before the destination is captured. HallJoy uses the
same keyboard hook for both features, with separate Alt and Tab allowances.
Its own window and Pause follow the shared input policy.
A press keeps its original route through repeats and release. A new press
passes through when MIDI is disabled or its output is unavailable, unless a
separate gamepad binding also blocks the key.

## Runtime

The MIDI card leaves note cleanup to the output worker on pause, port changes,
and recovery. Use the MIDI Tester to check the number of active sent notes.

- [midi.rs](../../src/HallJoyRust/src/midi.rs) owns stroke estimation, legacy and
  editable velocity curves, per-note transitions and polyphonic aftertouch.
  [midi_performance.rs](../../src/HallJoyRust/src/midi_performance.rs) owns
  layer selection, the pedal and modifier state, and MIDI output cleanup.
  [midi_observations.rs](../../src/HallJoyRust/src/midi_observations.rs) owns
  physical voice identity, note aliases, and release decisions.
  The C++ host supplies observations, queues, profiles and telemetry.
  [midi_delivery.rs](../../src/HallJoyRust/src/midi_delivery.rs) runs the delivery
  loop on the existing worker. [winmm_midi.rs](../../src/HallJoyRust/src/winmm_midi.rs)
  enumerates, opens, sends to and closes Windows MIDI outputs.
- The worker collapses adjacent aftertouch values for the same note, channel,
  configuration and queue generation. It preserves note edges and the order
  across different notes. A batch examines at most 32 events.
- At a queue age of 50 ms the worker cancels that generation, sends releases and
  sustain-off for voices it owns and waits for released keys before replaying
  new attacks. A WinMM call already in progress can finish before cleanup.
  A failed cleanup takes the port through its bounded reopen path. The limit is a
  queue policy. The end-to-end delay also depends on acquisition and the receiver.
- The MIDI Tester displays peak output-queue age, expiration resets and merged
  pressure updates. The support log includes midi.queue_expired and numeric
  counters. Input history age remains in the support trace.

### WinMM delivery on Rust

On 2026-12-03 the Rust worker took ownership of WinMM port selection, report
ordering, retry and cleanup. The 50 ms age limit and adjacent aftertouch
coalescing retain their existing behavior. A fresh port invalidates queued
events from the previous output. Duplicate destination names continue to be
reported as ambiguous.

The Rust-linked and reference C++ Windows fixtures passed. The added loss
scenario fails a Note Off while the note and sustain pedal are owned, verifies
Note Off and CC64 off against the outgoing handle and checks that a held note
stays silent after reconnect. A fresh press then uses the succeeding handle.
The stock Microsoft GS Wavetable Synth accepted a real CC64-off test without
sending a Note On. The host had one WinMM output and no MIDI inputs. A DAW
or virtual loopback was not available locally.

The working image passed its MIDI self-test and the full 38 built-in checks.
The gamepad-only simulator built from the same source passed the no-MIDI
import/UI audit and profile tests. The disabled-MIDI fixture still verifies
zero owner, polling, scan, history and enumeration work. Working EXE SHA-256
`12232f210685516f5c33ba240820972ffd105a781e356b62b6d9fe89c6c1f008`.
Source and previous working EXE backup under
`.local/backups/20261203-135031-532551-rust-winmm/`.

## Localization and K4 receipt timestamps

Every MIDI screen and state uses the nine-language catalog, including numeric
feedback, MIDI port labels and errors. The MIDI tab and dropdowns refresh on a
language change. Port and note names are passed through as values. MSBuild
requires the strict audit before compilation, and the EXE MIDI smoke test
checks localized status for every language and preservation of a port name.

The K4 depth route now forwards real receipt timestamps for complete frames.
See the [owner trace and regression test](MIDI_K4_SPARSE_VELOCITY_2026-11-15.md#rust-depth-route-regression-2026-12-02).

The refreshed working EXE passed all 38 image checks. The strict audit first
reported 66 raw fragments against the old source and passed with 709 catalog
entries and no unresolved items after the fix. All 49 Rust tests and five
Rust-linked MIDI fixtures passed. The refreshed image is 13,331,968 bytes, SHA-256
628319db3bd1dbf8612b374f2c1afced759ced866e822bb82861791126d9d34e.
Source backup: .local/backups/midi-localization-20261202-225351/manifest.json.

## MIDI settings layout

Reset, Show full curve and the endpoint buttons use the measured width of
their localized captions. The layout wraps field labels and explanatory text
and gives the live stroke readout its own row. Paint, hit testing and scrolling
share one layout per window size, DPI and language. The motion filter is
always visible below the note thresholds, with its value above the slider.

The aftertouch checkbox controls MIDI 1.0 polyphonic key pressure. HallJoy maps
depth to a pressure value for each held note. A sound responds when its
instrument or patch uses that message. The checkbox does not change note
velocity, the note thresholds or a saved curve.

The exact-image MIDI check measured button captions, field labels and helper
text in all nine languages at three widths and three DPI settings. All 38 image
checks passed and the working EXE restarted. SHA-256
e2671352281f174ea24d50dbc184d7f374d45fbb9a26966750a0339ed3d56092.
Pre-change sources: .local/backups/midi-layout-20261202-232921/manifest.json.

## Virtual Piano (88 notes)

In Remap, enable MIDI and select the MIDI channel. Open **Piano preset →
Virtual Piano (88 notes)**. The preset uses physical QWERTY positions and
covers A0 through C8 on the chosen channel. Press the number and letter keys
for the middle white notes, hold Shift for their black keys, or hold Ctrl for
the low and high ranges. With Shift held, a position with no black key plays
its ordinary white note. Ctrl takes precedence if both modifiers are held.
Ctrl+J adds C8 to the layout supplied by Heker. The chosen octave applies
to the separate **Chromatic piano** preset.

A press chooses its note when the analog attack crosses the threshold.
Changing modifiers while it is held leaves that note's pressure and release
on the same MIDI address. The preview shows the unmodified assignments.
Editing one of those positions manually replaces its modifier assignments with
the new single note. Profile saves and exports include the modifier layers.
MIDI key blocking uses the physical binding. For example, Shift+3 plays
the same MIDI note as 3, and the bound 3 stays blocked wherever MIDI
blocking applies.
Modifier edges come from both the keyboard hook and Raw Input, including
while HallJoy is focused. Older queued edges cannot undo a newer transition.

All 36 positions were compared with the submitted archive. Rust-linked MIDI
fixtures cover all 88 distinct notes, captured modifiers across a delayed drain,
aftertouch on the original note, silent combinations, and release on
disconnect. All 51 Rust tests, five MIDI fixtures, strict UI localization
and 38 working-image checks passed. The working-image MIDI check includes
a saved profile round trip. This pass did not exercise a live DAW or instrument.
The original preset build was 1.6.19.1, 13,421,056 bytes, SHA-256
`4003e0913ceecb4803c772a4a4e37f28e43acc7db269d50a1ffa03b615bba503`.

Follow-up on 2026-12-03: the owner reported that modifier layers only worked
out of focus and that Shift plus the Russian keys К, А, Ф and Ч typed normally.
The latter came from consulting the active MIDI layer in the blocking hook.
Regression tests cover those physical bindings and modifier transitions from
different input routes, including a delayed duplicate. The Rust suite, five
MIDI fixtures and 38 working-image checks passed. Live keyboard behavior after
the change still needs physical confirmation. Working EXE SHA-256
`736ac400ce86bc2cb867107467cfbd4072349a34b042bc6611802feca46336c5`.

### Shift chords

On 2026-12-08, the Virtual Piano preset changed its missing black-key
assignments to inherit the base note. The Rust resolver also treats the
old Shift-only silence marker as missing, so saved and imported profiles
work without reapplying the preset. The Ctrl layer retains its priority
and its explicitly silent positions. The output fixture checks that
Shift+W+R+U sends G#3, B3 and E4 together, and that releasing Shift while
the notes are held leaves their Note Off addresses intact.

168 Rust tests and five linked MIDI fixtures passed. The Windows MIDI
fixture now supplies both native depth and its integer representation for
the earlier velocity test. Its captured baseline previously held native
depth at zero despite changing the integer field. The checked working
EXE passed profile readback and all 38 admission checks. SHA-256
`6b48df1931e2a377d98ee94ad92c0e20beeb99b36ef3c875b190edcc05ed8cee`.

## Assignable MIDI controls

The MIDI palette in Remap includes three draggable controls: **Shift** for the
black-key layer, **Ctrl** for the low and high notes, and **CC64** for sustain.
The assignments appear on the keyboard and use the same move, copy, swap and
remove operations as notes. A keyboard-mode USB foot pedal can trigger a
control by emitting the HID key assigned to it. Digital controls never synthesize
analog depth or note velocity.

Virtual Piano assigns both Shift keys to the black-key layer, both Ctrl keys
to the low/high layer, and Space to sustain. Saved older Virtual Piano
profiles receive these defaults on empty positions. Explicitly moved or
removed controls survive subsequent profile loads. Each sustain assignment
keeps the MIDI channel selected when it was placed.

Sustain sends CC64 value 127 on the first press and 0 on the final release if
several assigned keys share a channel. Notes keep their ordinary Note Off so
the receiving instrument can apply its pedal behavior. Keyboard removal clears
the held digital controls. Panic, pausing, a port/profile switch, and output
recovery release pedal state owned by the output, including a pedal operated
without any notes. A repeat from a held key cannot rearm a stopped pedal.
Digital actions and analog notes share the ordered journal, and a note keeps
the layer chosen on its attack.

On 2026-12-03, the WinMM fixture verified that reassigning the layer controls
changes the selected note, that separate pedal bindings share CC64 ownership,
and that Panic and keyboard removal release it. The exact EXE verified the
palette action identity, the moved pedal binding round trip, and legacy profile
migration. All 51 Rust tests, five MIDI fixtures, strict UI localization and
38 working-image checks passed. The working EXE is 1.6.19.1, 13,430,272 bytes,
SHA-256 `f221d8666290f0cd72ba18b02a7dea8cbccde391a9d1e2c181d2238032525697`. No physical pedal or DAW was exercised.

## Portable MIDI state

The working build uses fixed-size Rust state for active layer keys, sustain
aliases and the output ledger. On successful writes, note releases retire
their address. A submitted attack is eligible for cleanup even when the
driver reports an error. Cleanup sends ascending Note Off messages followed
by CC64 off for the channels touched by notes or pedals. Neutralization starts
from a bounded list before the worker calls the driver. These state changes
do not modify the port, profile files or Windows input capture.

Run `python tools/run_rust_mapping_check.py --midi-only` for the
Rust-linked fixtures. The existing WinMM fixture also runs with the C++
implementation under the native test suite. The working-image self-test
exercises the Rust control and pedal cleanup ABI without opening a MIDI port.

Verified on Windows x64 on 2026-12-03. The 54 Rust tests, five Rust-linked MIDI
fixtures, the C++ reference WinMM fixture, and all 38 working-image checks
passed. The Rust ledger test also filled all 2,048 note addresses and verified
the order of the complete cleanup. Working EXE 1.6.19.1, 13,431,296 bytes,
SHA-256 `ba175bd3732095df50998653bbe22b66513856b58ced9028e87da1030e861c36`. WinMM delivery was checked with the fixture
driver.

## Observed MIDI notes

The Rust observation engine identifies each contribution by source,
connection and physical position. It latches the MIDI address at the attack,
keeps the largest held pressure when several contributors share the same
note and sends Note Off after the last contributor releases or disappears.
Reconnect baselines keep held keys silent until a real release and attack.

The Windows adapter borrows a single immutable profile during a producer
frame. It forwards the existing acquisition baselines, samples, disconnects
and deferred snapshots through the C ABI, and receives notes and diagnostic
callbacks. Source allocation and optional trace storage are bounded and
prepared up front. The retained C++ engine is built for reference fixtures
without the Rust mapping flag.

On 2026-12-03, both observation engines passed the same alias aftertouch,
disconnect and capacity-reuse tests. The Rust suite, five linked MIDI fixtures,
strict UI localization and all 38 working-image checks passed. The exact EXE
checks that pressure falls to the remaining contributor before the final
Note Off. Working EXE SHA-256 `3b4f7c2a6bf08dc6384de8dcc0f933af2ff7de15d10800f3b0dc845ce45e5e9d`, 13,438,464 bytes.
The Windows fixtures used a test MIDI driver.


## Initial build checks

The working EXE passed 38 exact-image checks, including the MIDI smoke test,
the native keyboard catalog and the absence of the retired UAP runtime.
The 49 Rust tests, five Rust-linked MIDI fixtures and native static audits passed.
The WinMM owner fixture passed three additional repeated runs.
Working EXE 1.6.19.1, 13,296,640 bytes, SHA-256
d171f0dae1246b615f7c4a1f0fc106df5dc1b34080a3f7b770edb85f848896bb.
Source backup: .local/backups/midi-rust-20261202-223730/manifest.json.

Run python tools/run_rust_mapping_check.py --midi-only for the Rust-linked touch,
note, observation and WinMM-owner fixtures. The last fixture uses a controlled
clock and test driver for overflow, timeout, note cleanup, pressure merging,
disconnect/reopen and independent outputs. The working-build script also runs
--halljoy-test-midi-rust on the exact new EXE without opening a MIDI port.

The development host is Windows 10 build 19045. WinMM enumerates Microsoft GS
Wavetable Synth as the only output and reports zero MIDI input ports. No external
MIDI receiver or DAW route was verified in this pass. See the [M3 delivery and DAW
acceptance criteria](../development/MIDI_ROADMAP.md#m3--dependable-musical-delivery-and-usable-daw-connection).
