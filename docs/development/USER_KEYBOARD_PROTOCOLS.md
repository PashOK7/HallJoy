# Local keyboard protocols with AI assistance

Design proposal, 2026-12-30. No importer, new device access or support changes
have shipped. The aim is to add an individual analog keyboard locally, with
no compiler, account, owner approval per file or service running alongside
HallJoy. Shipping the importer itself requires one normal application update.

## What the user does

1. On the unknown keyboard card choose **Add keyboard**. Offer **Import file**
   and **Create with AI**. Keep the ordinary setup unchanged for known boards.
   Show the selected device and connection mode. Resolve ambiguous interfaces
   before collecting anything. If there is no suitable input stream, explain
   the missing evidence and stop.
2. In an explicit, time-limited local session the user follows highlighted
   keys, varies depth, holds two together and releases each separately.
   Record only the chosen vendor input reports during this exercise. Exclude
   standard typing collections, serial numbers, paths, unrelated devices and
   full logs. Treat payloads as potentially sensitive. Show what will be
   shared and let the user copy a compact request to their preferred AI.
   Include the schema version, one synthetic example, report shape and
   labelled changes. Keep an independent validation sequence local.
   No automatic upload, recorder at startup or AI credentials in HallJoy.
3. Drop the resulting single JSON file into the same card or paste its text.
   HallJoy checks it against the local recording and a fresh challenge before
   enabling gamepad output. Show the real preview, including travel and return
   to zero. A failed check offers a precise, copyable diagnostic such as
   “Releasing A cleared W while W was held”. Retrying needs no rebuild.
4. Save for this keyboard only. A local badge opens disable, replace,
   roll back and remove. Changes release held outputs before switching.
   The same file can be shared manually. Every recipient verifies their own
   keyboard. Imported definitions stay outside the official support catalog.

## First supported format

Use one size-limited, versioned data file with a strict schema. Include device
identity and transport, input collection and report ID, byte length, framing
checks, field offsets, bit widths, byte order, signedness, travel endpoints,
physical positions, HID assignments and either an existing layout reference
or embedded geometry. Normalize report-ID conventions at the OS boundary.
Only accept complete independent snapshots initially. A missing or malformed
packet must never be treated as a valid release. Bound stale input and clear
the source on timeout or disconnect. Keep unrelated input sources active.

A minimal synthetic example has four unsigned bytes per payload in W, A, S, D
order, with zero at rest and 255 fully down. The payloads [0,0,0,0],
[120,0,0,0], [120,200,0,0], [120,0,0,0], [0,0,0,0] should give two
intermediate depths, independent release and final neutral. A binary key
report, sequence counter or LED change must fail the live test. A partial
map can enable only the verified positions. A few presses cannot establish
a full matrix. Let users extend the map by guided recording or import
a documented full map. Show unmapped keys explicitly.

Reject unknown operations, out-of-bounds fields, invalid ranges, conflicting
identity claims and malformed geometry. Validate duplicate assignments as
mapping metadata. Preserve independent physical measurements. Never allow
executable code, imports, file paths, URLs, arbitrary HID commands, firmware
or persistent device settings in a file. Parse once into bounded operations.
No per-report JSON parsing or allocation and no work when disabled.

## Integration and limits

- [Discovery](../../src/HallJoyApp/src/platform/mod.rs) keeps all built-in
  exclusions, device ownership and driver priority. Add a separate read-only
  candidate for a selected, otherwise unclaimed interface. VID/PID alone
  cannot establish a match. Keep the exact transport and report shape.
- [Descriptor parsing](../../src/HallJoyRust/src/descriptor.rs) and the
  [passive reader](../../src/HallJoyApp/src/platform/hidraw.rs) illustrate
  framing and cancellation. Do not inherit model-specific repair or activation.
  A pure shared Rust decoder should produce the same Depths as native drivers.
  Keep hardware access in the existing worker. Use an owned layout identity
  across worker and UI instead of leaking names into static preset strings.
- Follow the [offline qualification](../../src/HallJoyRust/src/qualification.rs)
  pattern. Replay the same decoder used live. Test malformed frames, wrong
  interfaces, remaps, zero, intermediate travel, simultaneous keys, packet
  loss, pause, disconnect, reconnect, conflicting drivers and cleanup.
  Validate on synthetic data first, then compare against a known passive
  fixture offline with the built-in decoder as oracle. Leave live ownership
  unchanged. Failure must preserve the previous working definition.
- Some keyboards require an activation exchange or continuous polling.
  A passive file cannot start them. Evaluate named, previously reviewed
  transport operations later, only within their proven identity and lifecycle
  boundaries. New command sequences require separate engineering and
  [firmware review](FIRMWARE_BEHAVIOR_REVIEW.md). Do not guess commands
  when a stream is silent. The [tester contract](TESTER_BUILD_CONTRACT.md)
  still applies to official integrations. Existing support and update policies
  remain unchanged.

## Fixture choices and an AI handoff

| Existing code to compare offline | Frame semantics | Decision |
| --- | --- | --- |
| [Tartarus](../../src/HallJoyRust/src/razer.rs) | One report ID followed by 20 fixed depth bytes and a position table | First parity fixture for fixed offsets. Keep any external streaming prerequisite separate. |
| [Wooting](../../src/HallJoyRust/src/wooting.rs) | A new frame starts empty. V1 uses repeated code/value records, V2 packs ten-bit values and can split channels. | Add a bounded record list with explicit terminator and duplicate policy after fixed offsets. |
| [A0](../../src/HallJoyRust/src/nuphy.rs) | A travel message updates one key. A reset clears all keys. | Separate delta mode with recovery tests. Treating every packet as a snapshot would release other held keys. |
| [K4 HE HJO1](../../src/HallJoyRust/src/keychron_depth.rs) | A host session requests status and depth pages, then validates sequence and completion. | Keep this native. A read-only session can still require outbound requests. |

Use the same labelled input and challenge format for all future families.
In the initial wizard HallJoy should fill identity and layout references
itself and keep them locked when importing an AI answer. The assistant
only supplies the decoder. A shareable file includes both sections and
must still match the recipient's selected device. For simple fixed offsets,
offer the same test to a locally suggested decoder before inviting AI help.

Illustrative AI request for the synthetic four-key example

> Return only a decoder object conforming to the enclosed schema. Offsets
> start after the normalized report ID. Use only fields whose changes track
> the labelled presses and releases. Give the positions you can demonstrate.
> If the observations cannot distinguish sensor travel from a switch or a
> counter, return the missing observation instead. Never propose device writes.

Illustrative decoder fragment for that example

```json
{
  "format": 1,
  "frame": "snapshot",
  "payloadBytes": 4,
  "value": { "bits": 8, "rest": 0, "full": 255 },
  "channels": [
    { "position": "W", "byte": 0 },
    { "position": "A", "byte": 1 },
    { "position": "S", "byte": 2 },
    { "position": "D", "byte": 3 }
  ]
}
```

Here the example assumes all four offsets were labelled. The short W+A
sequence alone cannot confirm S or D. Position names reference the chosen
layout, never a free-form expression. On a held-out test swap the press
order, vary one depth while holding the other and release in reverse.
Report a failed expectation by position and frame, with expected and
observed values. Never expose the private challenge through application logs.

## Editor exploration for K4 HE in software mode

Discussion only, 2026-12-30. An editor for a known keyboard could reuse
the import format and the test runner. It would open a copy of the bundled
definition. No user code would replace the compiled driver on disk.

The current [K4 reader](../../src/HallJoyApp/src/platform/hidraw.rs) owns
one HID handle. The [HJO1 session](../../src/HallJoyRust/src/keychron_depth.rs)
checks the operating mode and requests a complete snapshot, potentially
spanning several replies. The [route](../../src/HallJoyRust/src/route.rs)
converts physical slots to key depths. The [worker and mixer](../../src/HallJoyApp/src/platform/mod.rs)
then feed the ordinary application. This separation suggests two distinct tests.

1. For a mapping experiment, hand a complete frame to a user slot table.
   This can test a different position assignment or sensor scale without
   exposing USB commands. It cannot change the packet format.
2. For a decoder experiment, provide a bounded copy of the original replies
   to the candidate parser before conversion. Preserve independent native
   checks on identity, framing, sequence, checksum and completion. Replay
   a multi-page press, release, empty frame, incomplete sequence and disconnect.
   Explicitly check that a missing slot in a **complete** HJO1 frame returns
   to zero and that a missing page never becomes a new frame.

Test against a recording first. For live comparison, tap the single existing
reader only while testing and compare native and candidate outputs in a
separate preview. Drop preview frames under load and report gaps. Do not
poll twice or drive any outputs from preview. Test cannot prove arbitrary
changes to the request sequence. Keep the existing status and depth requests,
timeouts, cancellation and hardware ownership in native code. Exclude onboard
operations, firmware updates and writes to persistent settings.

Offer temporary activation after release of held keys. Save the selected
version locally only on explicit acceptance. Keep the built-in version
available and restore it on cancellation or failure, clearing only this
device's contributions and resetting its per-key state before resuming.
Avoid an automatic restart loop after a failed experiment.

Compile a limited, human-readable description into a bounded operation list
on Test. Retain the current native path for normal sessions. Preallocate
working memory and select the route when opening the session. Running full
Rust source would require a toolchain and a separate isolation strategy.
If arbitrary calculations become necessary, evaluate a sandboxed runtime
with memory and execution limits separately. Compare the native path,
disabled editor, live preview and active custom decoder on the same input.
Measure frame time distributions including p99, CPU, missed samples,
release and fallback latency. No performance numbers are available yet.

## First decision

Prototype the import and replay path without hardware first. Measure how
many existing recorded protocols fit full snapshots, sparse updates and
host-driven polling separately. Choose the next decoder family from that
evidence. The initial prototype succeeds when a user can fix an incorrect
file using its diagnostic, import the correction and verify travel without
editing Rust or changing a game profile.
