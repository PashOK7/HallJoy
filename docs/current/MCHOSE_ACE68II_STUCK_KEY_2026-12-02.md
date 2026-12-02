# MCHOSE Ace 68 II intermittent stuck depth (2026-12-02)

The tester describes a released D that stayed active until the next tap.
The matching HallJoy 1.6.15.0 report was written at 2026-11-30T15:31:33Z.
It is 983,924 bytes, SHA-256
43e51093f0aeb01d51b2ba6a6479fd8dc9ab437004f1cfda09fceedbf1d3c4b3.
USB product name Ace68-II and 41E4:2116 identify that hardware despite the
tester calling it the original Esports edition. Firmware is 1.21 (0x0121).
The relevant HallJoy session started with keyboard profile slot 2.

## Evidence

D is HID 0x07 on positive left-stick X. In 44 sampled pad reports
from uptime 21,420,687 to 21,431,156 ms, the native value is 915 of 1000
and LX is +29,982. During the first part of this interval W independently
returns to zero. At 21,433,578 ms D changes again, a new Windows Raw Input
D-down and D-up follow, and the native value and LX return to zero at
21,433,687 ms. This matches the sequence described by the tester. The
trace is change-triggered and sampled. There is no captured Windows
D-up for the start of the plateau and no raw A0 packet history for this
provider. The physical release timing and the presence or absence of that
specific USB report remain unproven.

The stale depth reached the controller report builder. This places the
observed value upstream of Gamepad Tester painting, curve processing and
controller submission. The log shows no session failure around the
plateau. A missing per-key update does not increment a packet-error counter.

## Candidate in HallJoy

The release-mirror 1.6.15 session and current mchose_jet75_backend.cpp both
cancel and repost the overlapped HID read after each idle 50 ms wait. They
retain a successful completion at the cancellation boundary. There is still
an unnecessary gap between requests. The driver often queues input, so this
code pattern alone does not establish a lost report. A change-only stream
keeps the previous depth until a new event for that key. Current code writes
zero on a valid zero-depth event, and unrelated keys do not clear D.

Keep one pending HID read across idle waits, as the Ace 68 III transport
already does, and record bounded completion/depth evidence for bound keys.
A follow-up needs to distinguish an A0 release never delivered to Windows
from a completed packet dropped or rejected in HallJoy. Keep valid steady
holds and shallow analog below the digital actuation threshold. A timer or
Windows key-up alone cannot establish zero depth. No runtime or support
status change was made during this log review.

## Background operation

Global settings offers Minimize button: hide to system tray and Close
button: hide to system tray. Each is opt-in. The current source supports
the --minimized argument but has no in-app opt-in to launch with Windows.
See [tray behavior](TRAY_WINDOW_BEHAVIOR_2026-09-27.md).

## Stock 1.21 release replay

Firmware SHA-256 105e3c69e2f0df779eb66fb345949530829241f0f1f27125bd47c830fe2621e9.
With load base 0x5000, factory table 0x12D04 maps D to slot 11 and W
to slot 71. The event service at 0xA382 compares sampled depth to the
last queued value at 0xA410. A change commits that cache at 0xA41A
and invokes the A0 builder at 0xA1F8. The builder writes zero depth
for a reading of 9 or less. The USB submission path at 0x7AF2 clears its
pending flag only if 0x5462 accepts submission. A busy result leaves
the same report pending and prevents the builder from overwriting it.

The pinned firmware instructions were replayed with synthetic sensor RAM,
modeled scheduler readiness and modeled USB submission. D's 312-to-0
transition produced A0 D=0 with maximum 341. Three simulated busy returns
preserved that report, including while W changed to 197. A successful
submission released the pending slot and W followed. Steady state produced
no new report. These paths preserve a queued release while the endpoint
refuses submission. Firmware treats controller submission as completion
for this software queue. Physical sensor behavior, controller timing,
host receipt and the tester's missing edge remain outside the replay.

## Transport change

The generic Jet75 change-event reader now posts one overlapped read across
idle waits and checks stop every 50 ms without canceling for an idle timeout.
Cancellation drains the in-flight request before cleanup can exchange
control reports. Terminal receive errors retain the Win32 error and use
existing session recovery. There is no elapsed-time or digital-key release
fallback. The physical key still retains depth while legitimately held.

Ace 68 II logs accepted A0 samples for gamepad-bound keys through the
existing rate-limited trace as trace.src ace68ii, including zero on release.
Those lines can be compared with trace.os_key and trace.pad. A missing
trace line alone cannot prove transport loss because the trace is bounded.

The isolated Windows I/O regression checks one post over several idle
waits, terminal disconnect propagation, and one drained cancellation.
The stock replay and its results are retained locally under
.local/research/windows-startup-ace68ii-20261202/. Hardware reproduction
remains pending.
