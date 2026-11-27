# Ace 68 II Gamepad Tester and Pause/Resume feedback — 2026-11-24

OPI reports that Windows joy.cpl shows working input and that HallJoy's
Gamepad Tester behaves differently. The screenshot shows the keyboard update
counter at 0 Hz now and 44 Hz max, and the on-screen pad neutral at that instant.
The follow-up reports that a shortcut can pause HallJoy but only the mouse can
resume it. The post also asks for an option to “double the triggers”.

## Identified report

`HallJo3323y.log`, 1,722,354 bytes, SHA-256 `a286061c3ca493ec75ed9e18e0f959b3d9d093225d3b6c94488bcaacdb88f2bd`.
Header HallJoy 1.6.16.0, UTC 2026-11-23T18:21:15Z, matching the screenshot.
The source is MCHOSE Ace 68 II, `41E4:2116`, firmware `0x0121` (1.21),
profile slot 2, backend `mchose_jet75`. The source reports 67 mapped HID keys.
Across 69 captured native records this provider reached 15,851 valid
updates and reported zero failures.

## Controller output and update rate

The log records 4,336 sampled reports built for pad 1. Of those, 3,805
show non-neutral output. LX reaches -32768 and +32767. LT and RT each
reach 255, and 472 trace records have both triggers positive at once.
LY, RX and RY remain zero in the captured frames. Most recorded binding
states use LX and the two triggers. A late binding additionally assigns
RX to a mouse pseudo input and does not show RX movement in this capture.
The report is evidence of output construction. Windows receipt is from the
tester account, and tab repaint/visible values are outside this telemetry.

`BuildAnalogDiagnosticsLines` prints a 0.5-second sample of the successful
keyboard-update counter and a high percentile across active windows.
`mchose_jet75_backend.cpp` counts decoded A0 events. The reviewed 1.21
stream sends updates when the keys move and can be silent with a steady hold.
The numbers describe the traffic HallJoy decoded, without estimating USB
polling frequency, controller report cadence or latency. The trace is
sampled and the display's 44 Hz cannot establish the maximum physical rate.

The pad bars read `Backend_GetLastReportForPad`. The visible tester requests
repaint from the pad state on each UI tick, independently of the slower
keyboard telemetry refresh. The referenced 1.6.16 source has the same
pad repaint and report-read paths as the checkout before the fix. The log
alone could not isolate what differed between the two displays.

## Follow-up with the original recording

The 35.695-second recording supplied by the owner, HallJoy - jeżdzenie
2026-11-23 19-20-05.mp4, has SHA-256
a13b27adbe809663c22b6a1a1f6c7754bceec74142adb93de98e255ca96fed68.
Frame timestamps and measurements are saved locally in
.local/research/opi-gamepad-20261124/video-frames.json. The first
measured plateau spans 92 frames, from 12.941917 s to 14.837983 s.
The positive LX bar stays 44 pixels long while blue depth on D ranges
from 7 to 35 pixels. The LX bar changes at 14.858817 s. Two more
holds of the displayed LX value occur around 17.60–18.96 s with D
and 23.25–24.81 s with A.

The displayed LX value of 8110 appears once in the support trace,
on the D binding at uptime 25868453 ms. It advances to 16580 after
78 ms and reaches 32767 after 547 ms. The trace logs the computed
XUSB report that also feeds the virtual controller output. That
publication occurs before the ViGEm scheduler and driver submission.
The recorded movement upstream and the frozen bar establish a stale
Tester display in this sequence. Windows receipt is supported by
OPI's separate joy.cpl report. The support trace has no corresponding
client-side Windows samples for that sequence.

In 1.6.16, the keyboard preview used posted display-paced frames. The
Tester sampled its pad hash in WM_TIMER and then posted an invalidation
that awaited WM_PAINT. Windows can defer both messages while posted
work is queued. This is a code-level explanation for the measured
symptom. The recording has no Windows message trace.
[WM_TIMER priority](https://learn.microsoft.com/en-us/windows/win32/winmsg/wm-timer) ·
[GetMessage ordering](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getmessage)

A completed keyboard canvas frame now checks for a changed controller
report on the visible Tester page. A change immediately paints that
page on the same UI thread. The UI timer still covers input without
a canvas frame, including the keyboard fallback. The pad bars continue
to read Backend_GetLastReportForPad with the original report values.
The change leaves the HID decoder, curve calculations and controller
submission path intact. Diagnostics text is cached at 100 ms while
ordinary pad painting follows changes. The Windows regression drives
the production snapshot and Tester window without pumping a timer or
queued paint, and checks hidden and unchanged states.
[RedrawWindow](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-redrawwindow)

## Local verification and test build

Native backend checks and the normal Windows release build passed.
The simulator ran the production Tester window and passed
gamepad_tester_frame_sync for changing LX, release, trigger changes,
the hidden page and unchanged reports. The exact simulator image
also passed the real ViGEm child gate with four applied controllers,
neutralization, removal and no surviving host. An independent
XInputGetState poll saw the expected axes and triggers in three slots.
One of the four XInput slots was occupied at baseline. This run
verifies the local driver path with synthetic reports. The physical
Ace 68 II and Windows configuration in OPI's report still need a retest.

The verified HallJoy 1.6.19.0 test executable is
build/bin/Release/x64/HallJoy.exe, 12,189,696 bytes,
SHA-256 125b1a8e00a006570bc0cf5949c59f8789a87bec36eb6ad43825a2ec7fdfe622.
Build and portable check logs are in .local/research/opi-gamepad-20261124/.

## Pause, Resume and trigger bindings

The log contains three complete Active → Paused → Active cycles. Every
`jet75.cleanup_mode_result` is 0 (verified), and each next session enables
the stream again. The report does not identify the action's input source,
the configured shortcut, or whether a failed press reached HallJoy's
keyboard hook. This firmware path releases the analog mode on Pause.
Resume while paused depends on ordinary keyboard input. Existing prior
latch repairs and the dedicated keyboard hook are present in both the
reported revision and the current checkout. Hardware shortcut reproduction
remains pending.

At intake, one key could drive both triggers using Shift-drop to add the
second action to that key. Each trigger still stored only one binding.
The follow-up below clarifies which form of duplication OPI wanted.

This intake retains the existing Experimental classification for 41E4:2116
while the report is investigated. The separately implemented 3837:3003
Ace 68 III does not share this evidence.

## Tester confirmation and multiple trigger bindings (2026-11-25)

OPI confirmed the Gamepad Tester fix and reported a displayed rate up to
61 Hz on the test build. This measures observed analog updates. His follow-up
clarified that he wants two keyboard keys assigned to RT or LT, as with
stick directions and buttons. Shift-drop moved the existing trigger because
HallJoy had one HID slot for each trigger and used the same setter for both
drop modes.

Each software gamepad trigger now holds up to eight unique keys. Shift-drop
from the gamepad adds a key. A plain drop from the gamepad replaces the list,
as with a stick direction. Ctrl-drag copies an existing keyboard binding.
Moving an assigned trigger to an empty key moves only that binding.
Each key runs through its existing per-action curve. The virtual trigger uses
the highest resulting value and falls back to the other held key on release.
The binding is visible on every assigned key and removing one preserves the
others. The keyboard protocol and support classification are unchanged.

Profiles preserve the first HID in LT or RT. Numbered entries LT2..LT8
and RT2..RT8 retain additional keys. Older profiles load the original
single key. The current K4 HE onboard firmware profile encodes one key per
trigger. HallJoy retains the editable profile and reports that limit when it
cannot send the requested mapping.

Pre-change sources and the prior executable were backed up with verified
hashes in .local/research/trigger-multikey-20261125/before.zip. Archive paths
are relative to HallJoy-main for selective file restoration. The keyboard drag
handler's original bytes and hash are in before-key-drag.zip alongside it.

Native and production-linked Windows tests passed. They cover per-action curves,
the stronger of two inputs, release to the remaining key, neutral, removal,
pad compaction, saved profiles, legacy single-key profiles and invalid input.
The isolated Windows result is trigger_multikey_append_replace_remove_persistence=PASS.
The first export fixture omitted the settings header. Re-running the Windows
gate with a normal settings file passed without changing the release candidate.

The installed ordinary HallJoy 1.6.19.0 executable is 12,190,720
bytes with SHA-256 95f4b31be3a6cc267b6e3c42743336594ad025a6ce7882615e6bb5250c8eb792. Its 21 tester-delivery cases,
embedded resources, profile and layout checks and startup recovery passed.
The catalog includes MCHOSE Ace 68 ANSI. The previous Gamepad Tester regression
also passed. OPI's test of the new trigger bindings is pending.
