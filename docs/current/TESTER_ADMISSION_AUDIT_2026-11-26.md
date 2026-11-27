# Tester admission audit — 2026-11-26

Scope: recent named tester builds and the backends they share, using current
HallJoy sources, local support reports and recorded tester replies. A software
branch, a physical log and a tester statement are separate types of evidence.
The table records the audit before the fixes below.

| Model or route | Finding and evidence |
| --- | --- |
| MCHOSE Ace 68 III, 3837:3003 | Confirmed on hardware log 2026-11-23T02:35:40Z: mode enable on profile 2 and seven connected snapshots with zero accepted analog samples. Current mchose_mix87_backend.cpp still sets connected after enabling and after a manual mode change, before decoding A0. The persistent overlapped reader improves reception and diagnostics but has no physical retest in the available logs. This proves a misleading connected state and does not identify the reason samples were absent. |
| Other MCHOSE devices on the generic Jet75 path | Current mchose_jet75_backend.cpp also sets connected after mode enable before its first A0. The special M30, Nano68, Ace60 and Ace68 GT branches use different session logic. Ace68-II tester OPI independently confirmed the earlier Gamepad Tester fix on a working stream. |
| SteelSeries Apex Pro TKL Gen 3, 1038:1642 | Reproduced by tracing the host control flow. F5 keycap region and the initial B6 assignments must succeed before F3/50 live reads. The region is output as metadata and does not select the sensor matrix. Invalid live mapping refresh also exits the session. The backend already keeps a separate physical-key publication. The available hardware log reached 97,533 complete matrices and contains no F5/B6 refusal. Treat this as a current conditional software defect, not a diagnosis of the reported gameplay symptom. |
| SteelSeries Apex Pro Mini Wireless USB, 1038:1626 | The new session allows unknown B4 factory layout values with a common-key fallback, but returns on a failed B4 exchange before attempting A2. This conflates the optional layout query with a transport that genuinely stopped working. The B1 exchange has an echo, while A2 has none. On a timeout, any recovery must establish reply synchronization before accepting unframed A2. No HallJoy hardware retest is visible in issue #13 or the inspected local logs. |
| RongYuan USB stream, including Womier M68 HE Pro, JEDEL KL166 and Akko 5075 V5 HE | When the wired control or input open finally fails with Win32 32/33, the worker reports a communication anomaly and does not publish accessBusy in its native telemetry. The UI needs accessBusy for the specific busy banner. This is the same diagnostic class as the former Nano68 behavior. The wired control path already tries shared access in some cases. These facts do not identify the holder or establish a busy error on each named tester's current build. |
| JEDEL KL166, board 2729 | The earlier physical report found the expected control collection but no paired input before any board query. The follow-up broadened Windows metadata handling after a standard match fails and retains the board proof before the alternate route. No matching post-change log in local downloads. |
| Akko 5075 V5 HE | The earlier log predates the native integration and lacks an exact board ID. The current exact USB and board scope, including ANSI and ISO variants, is still awaiting physical proof. Its separate per-model logger records pairing and identity. |
| Womier M68 HE Pro, board 3719 | Physical depth is present after the previous enable/reopen fix. The sticking report is a separate release issue. In the longest reviewed retained intervals the calculated pad input followed the still-positive native depth and went neutral when native depth reached zero. The newer interrupt-versus-snapshot diagnostic still needs a matching physical log. |
| MonsGeek FUN68 HE 3091, MG75S HE 1674, Akko TAC75 HE BY | Positive physical evidence exists for these exact revisions. FUN68 3091 has 9,602 valid pages, independent release and up to three active channels; that report has empty gamepad bindings. MG75S 1674 USB/RF 2.00 has a gameplay retest. TAC75 BY has the tester's affirmative retest. These results do not extend to FUN68 2811, the separate MG75S 4035 revision, or other TAC75 controllers. |
| AJAZZ AK980 MAX 0C45:8043 | The prepared tester path is read-only diagnostics. The old log exposed the receiver and does not demonstrate a working analog acquisition on the target keyboard. |

Source entry points: mchose_mix87_backend.cpp RunSession, mchose_jet75_backend.cpp
generic Run, steelseries_apex_backend.cpp RunGen3, steelseries_apex_mini_protocol.h
Session::Start, rongyuan_stream_backend.cpp Open/Telemetry and keyboard_ui.cpp
BusyNotice. The model reports in this directory pin the original data.

Recommended regression coverage per delivered path: mode ready with no A0 shows
waiting without an artificial disconnect timeout, first valid zero establishes
live proof, an unavailable optional remap leaves proven physical input running,
and a final Win32 32/33 is visible as busy independently of I/O faults.

## Implementation

- Mix87 and generic Jet75 report a waiting state after the mode is enabled.
  The UI asks for the first key travel sample, including a decoded zero, before
  reporting live input. Quiet intervals remain valid for these change-driven
  streams. Receive failures, mode changes and stop still clear live state.
- Apex Pro TKL Gen 3 USB keeps its exact HID identity, firmware, F2 factory
  sensor population, validated ADC calibration and complete F3/50 matrices.
  F5 region and B6 assignments are optional. B6 is read across live frames.
  A failed or partial B6 sweep removes the assigned view while physical input
  and its factory geometry remain live. A later complete sweep restores remaps.
  An absent UI layout token does not veto physical input. A late F5/B6 reply
  can be skipped once while the expected F3 echo is still proven.
- Apex Pro Mini Wireless USB still requires both verified firmware replies,
  matching B1 calibration envelopes and bounded A2 sensor pages. A timed-out
  optional B4 read can fall back to common physical positions after B1 proves
  synchronization. A late B4 can be skipped once in that bounded B1 exchange.
  A fatal B4 I/O failure or failure to synchronize prevents unframed A2.
- In the RongYuan wired stream, a final Windows sharing or lock violation on
  control or input is shown as a busy HID interface, with the failing stage and
  Win32 code in HallJoy.log. A successful shared open does not set the busy
  state. Access denied is distinct from a sharing violation.
- The exact-image cases exercise waiting and first-zero admission, multi-key
  travel and release, optional SteelSeries metadata failures, assignment
  fallback and recovery, and RongYuan open-time busy diagnostics. The fixtures
  use reconstructed replies. The open Womier release report still needs an
  updated hardware trace while physical input stays positive after release.

## Verified build

The ordinary Release x64 HallJoy 1.6.19.0 at
`build/bin/Release/x64/HallJoy.exe` passed the native suite, the production-linked
profile and layout checks, and 25 exact-image tester cases.

SHA-256 `7e37f6a9071a49efe45148e2773722cad48bf64e5de62a1a856ecd38cd4c3b4b`.
The corresponding local receipt is under `.local/tester-delivery/`. Source
backups and their SHA-256 manifest are under
`.local/backups/tester-admission-audit-2026-11-26/`.

Hardware follow-up remains open.
