# Local keyboard profiles without rebuilding HallJoy

2026-12-16. Design proposal only. No runtime, support or release change.

Goal: let a user copy a narrow diagnostic summary into any browser assistant
and paste a proposed device profile back into HallJoy. No service integration
or automatic upload. The app supplies the schema version, supported fields,
verified observations and a list of compatible templates. Exclude typed input,
serials, paths, unrelated devices and raw HID reports. Separate observations
from guesses and allow an explicit insufficient-evidence result.

## First scope

Start with wired RongYuan. Today Rust generates static profiles at build time
and Windows uses compiled model indices. Introduce a shared Rust session
profile resolved once before entering the sample loop. Keep immutable
built-ins and stored user mappings intact. Do not invent indices for
Windows or interpret JSON per report. Windows and Linux should consume the
same verified profile and layout selection.

The pasted text is untrusted data. Only allow a versioned subset of parameters
for an independently verified built-in transport, such as a known physical
matrix template, preset and bounded travel range. Enforce size, types, key
positions and bounds. No executable code, arbitrary commands, binary payloads,
external files, network access or changes to keyboard settings. A profile
cannot prove protocol identity or expand permission to send commands. Where
the transport cannot be proven independently, require a reviewed HallJoy
catalog update or a new backend. Shared VID/PID and a board number alone
are insufficient.

## User flow and tests

Show a diff against detected hardware and defaults. Preview without gamepad,
MIDI or input suppression. Verify real variable depth, two simultaneous keys,
independent release, quiet hold, ordinary typing and cleanup. Restore the
previous session on cancel, timeout, failure or disconnect, neutralize outputs
and respect existing reprobe policy. Save only after explicit confirmation,
scoped to the verified revision and transport. Provide reset and prefer
official support on upgrade. Never promote a local profile to Supported.

Use [Ronin HS65](../current/EVOFOX_RONIN_HS65_3934_2026-12-16.md) as an
offline regression pair. Both revisions share a matrix but have different
provisional endpoints. Confirm a fabricated sibling cannot unlock probing.
The original diagnostic log identified the board but did not establish the
matrix or scale. Those required separate vendor evidence.
