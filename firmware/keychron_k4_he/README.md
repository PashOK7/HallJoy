# K4 HE onboard integration work

Experimental firmware, not a release. Current checkpoint:
`docs/current/K4_HE_LOW_LATENCY_PROTOCOL_2026-09-21.md`.

Base: Keychron/qmk_firmware commit
`ee7390c3bbdc1f71a1cc8d54323f3f1d97868593`.
Apply `base.patch` to a clean base, copy `halljoy_onboard.c/.h` and
`usb_descriptor_override.c` into `keyboards/keychron/common/analog_matrix/`.
The patch expects the QMK checkout at `.local/research/k4-lowlatency` so the
shared C11 headers resolve from `src/HallJoyProject/HallJoy` in this project.
Build target `keychron/k4_he/ansi:keychron`. Keep pinned QMK submodules and
ARM GCC recorded in the checkpoint. Never patch the preserved legacy UAP tree.

Protocol A9/70..7E: capabilities, open, staged profile begin/chunk/commit,
start, heartbeat, stop, telemetry, explicit maintenance DFU, actual pad report
and compact burst telemetry. Status byte17 bit2 advertises A9/7B: one request,
six 22-byte fragments of a CRC-protected 130-byte coherent snapshot. Exact
0..240 travel is preserved; the legacy 12-page transport remains available. See the source
for byte layouts. HJO1 response magic and USB revision are mandatory admission
gates; do not send activation/maintenance commands to stock or legacy UAP.
Profiles use negotiated HJP1/HJP2/HJP3/HJP4 + explicit little-endian floats
and CRC32; no packed C ABI.
Profile persistence remains on the PC, active session is never persistent.

r5 keeps the legacy scanner and digital/rapid-trigger processing, but native
gamepad output uses fresh pre-gate ADC values and floating calibrated travel.
The old5-count gate and uint8 travel rounding no longer affect onboard output.
The polynomial/per-key calibration are preserved; no temporal smoothing added.
Legacy keyboard UI telemetry remains0..240; the actual controller tester
reads the high-precision output independently. Status byte17 bit3 advertises
the precision/capture capability. A9/7C with RAW1 and slot starts512 consecutive
raw samples in RAM; A9/7D reads them. Capture only allowed while OFF; its buffer
shares profile staging and is invalidated on OPEN. No automatic file logging.
Telemetry acquisition timestamps currently have millisecond resolution.
It does not establish1000fresh scans/s. Removing the analog delta gate changes
onset sensitivity; actual physical latency/noise limits are not fully qualified.
The first experimental HallJoy host is built with tools/build_keychron_onboard.ps1.
Owner confirmed the first application/profile works; r4 separates the actual
Windows controller monitor from key telemetry and accelerates key snapshots.
Scanner redesign and physical onset/noise qualification remain pending.

The native XInput interface appears only during a leased session. Ordinary
mode excludes both XInput and generic HID joystick. Mode changes re-enumerate
the whole keyboard, explicitly accepted by the owner. Existing Keychron settings
and native game-controller mode do not override HallJoy output ownership.

Hardware probe: `tools/keychron_onboard_probe.py cycle` uploads an unbound
neutral profile and tests watchdog removal without generating game actions.
Current firmware supports a guarded maintenance command for later DFU entry.

Do not write an ordinary QMK binary across the emulated EEPROM sector without
preserving settings. Sector 0x08004000..0x08007fff must be copied from the exact
connected-device dump when constructing a full image. Strip the 16-byte DFU
suffix before overlaying executable bytes. Record hashes and verify readback
before boot. Full backup excludes the separate external calibration EEPROM.

r6 adds capability bit4/A9/7E: sparse coherent full-state snapshots, five nonzero
slot:uint8/depth:uint16LE records per32-byte report. Header: A9,7E,version1,
flags(calibrated1,last2),session32LE,scan32LE,page8,count8; records at14..28,
reserved29=0,CRC16-CCITT(initFFFF) of bytes0..29 at30..31. Omitted slots release.
Up to23 pages, frozen sequence/session, sorted unique slots, atomic host commit.
Prepared after native gamepad output, using fresh precise calibrated depth;
old commands remain. No descriptor change. Measured162.667 snapshots/s vs48.1463
legacy on the installed r6; actual display FPS remains owner-evaluated.

r7 (source only, 2026-09-29, not built or flashed by the agent) adds capability
bit5 (HJO_CAP_KEEP_ALT_TAB) and mapping flag HJO_KEEP_ALT_TAB. With suppression
on, Tab/Left Alt/Right Alt stay in ordinary keyboard output (Alt+Tab) while their
analog value still drives the gamepad. The rule is the shared hjo_suppressed().
HallJoy sends the flag only when the capability bit is present, because r6 and
older reject unknown flags at profile commit. Until r7 is flashed, "Keep Alt and
Tab unblocked" cannot restore Alt/Tab on this keyboard while Block Bound Keys is on.

r8 (2026-09-29, includes r7; QMK bin SHA256 04634f34…aa335, FLASHED, readback verified)
adds capability bit6 delta upload: A9/72 byte8=1, base CRC at 12..16, accepted
only while staging equals the committed wire. It also adds bit7 PARK: A9/77
byte8=1 gives phase 3, native descriptor kept, neutral pad, no suppression,
30 min lease, reopenable by OPEN without re-enumeration. Block toggles and
pause/resume no longer re-upload 5 KB or re-enumerate the keyboard. See
docs/current/K4_BLOCK_PAUSE_FREEZE_2026-09-29.md.

HJP3 / button thresholds (2026-11-16): status now announces maximum profile
size5328. HJP1/HJP2 still decode with10% button thresholds. HJP3 keeps the
HJP2 payload and adds114 LE uint16 thresholds in thousandths at5096..5323,
CRC32 at5324. Values1..1000 are validated before publishing the profile.
Only the digital-button predicate uses these values AFTER hjo_curve_apply;
axis/SOCD thresholds and continuous axes/triggers are unchanged. Calibration,
scanner, digital typing, rapid trigger, suppression and descriptors are unchanged.
The host sends HJP3 only when a bound button key needs a nondefault threshold;
older firmware is explicitly refused for that profile, never silently ignored.

QMK target build PASS with the pinned base and ARM GCC13.4.0. Local artifact:
`build/firmware/keychron-k4he-ansi-hjp3-20261116/` (manifest and precautions).
Not flashed or physically tested. This QMK binary is not a prepared full-device
image; follow the backup/settings-preservation/readback workflow above before
any separately authorized installation. See
`docs/current/GAMEPAD_BUTTON_THRESHOLD_2026-11-16.md` for host tests and scope.

HJP4 / per-action curves (2026-11-16): profiles add a3072-byte extension
containing exact42-byte curve dictionary entries and sorted3-byte
(slot,BindAction,index) assignments. Total wire size8400, CRC32 at8396.
Equal curves are deduplicated; unchanged actions use their key's shared curve.
All counts, curves, identities, ordering and capacity are validated before
publication. The host explicitly refuses unsupported firmware or insufficient
profile memory, never truncating settings or substituting digital input.

Status70 request byte8>=4 advertises the negotiated8400-byte maximum; older
hosts receive5328. HJP1/2/3 decoding and default profiles remain compatible.
Fresh calibrated sensor depth is read once per bound key; each assigned action
uses its own curve before mapping. Button thresholds remain per key and apply
after the action curve; sticks and triggers stay continuous. The scanner,
digital typing, rapid trigger, calibration, suppression and USB descriptors
are unchanged. Accepted staging commands72..74 with the current token renew
only the ARMED preparation lease. Progress may exceed5s total; silence expiry,
active heartbeats and crash cleanup retain their previous rules.

Local HJP4 artifact and manifest: build/firmware/keychron-k4he-ansi-hjp4-20261116/.
The generic QMK binary is not a prepared full-device image. On explicit owner
request2026-11-16, a separate image preserving the freshly read internal settings
was installed on the owner's ANSI K4. Full256KiB readback, boot, HJP4 neutral
session/watchdog and100 saved calibration pairs PASS. Physical bound per-action
analog/latency validation remains owner-pending. The QMK .vectors region belongs
to the application; STM32 ROM DFU, option bytes and external EEPROM are untouched.
Use the exact-device backup/settings-preservation/readback workflow above for
any separately authorized installation. Implementation and validation record:
docs/current/GAMEPAD_BINDING_CURVES_2026-11-16.md.

Licensing: see [scope and shared-header grant](LICENSING.md) and [GPL text](COPYING).
