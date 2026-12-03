# SteelSeries Apex Pro Mini Wireless (2022), GitHub issue #13

## Experimental USB implementation

The ordinary HallJoy build supports wired SteelSeries 1038:1626 on FFC0:0001
with 65-byte input/output reports and a 642-byte Feature capability. It checks
both controller versions before requesting analog data. The enabled build uses
interrupt reports, with one outstanding command and exclusive collection
access. It reads the factory geometry via B4, calibration via STM B1 and
current ADC values via STM A2. It sends no calibration, profile, or mode writes.

The 61-key ANSI preset was extracted from GG device 238's ANSI selection zones
in render/735.js and intersected with the official profile/sensor index map.
The verified layout token is published after factory ANSI and the first full
analog matrix. A keycap region change does not affect the preset. Unknown or
different geometry keeps common physical channels and manual layout selection.
This trial uses factory key assignments in HallJoy.

The session normalizes each physical value against its saved per-key bounds.
Missing or invalid calibration entries are isolated. If no calibrated physical
channel remains, HallJoy still attempts the ADC read and reports why the sample
cannot be normalized. Out-of-region channels and padding do not prevent a read.
Only a complete matrix is published. The 8 ms interval between matrices leaves
time for the stock controller, and a failed HID transaction ends the session
before another read is sent. Pause, disconnect, and read failure clear the
published depths and layout identity. A failed on-wire trial is suppressed for
that device until removal is seen or the backend is restarted.

Admission can stop before analog for a foreign USB identity, a mismatched
collection, an exclusive open / queue flush / transfer failure, an unreviewed
version of either controller, invalid calibration reply framing, cancellation,
or concurrent ownership. Ownership is checked before opening and again before
publication. Unframed ADC values outside the 12-bit envelope are refused before
publishing the matrix. Values and personal paths stay out of the normal support
report. The apex.mini_* events record first request, first sample and its
ANSI/count metadata, complete matrices, max simultaneous active channels, total
normalized releases and cleanup. apex.mini_refused includes the stage (Nordic
version 0, STM version 1, layout 2, calibration 3, first frame 4, live 5) and a
packed reason/page. Reasons are transport 1, firmware 2, calibration envelope 3,
no usable calibration 4 and sensor envelope 5. The reply shape record identifies
a calibration report ID / command / count / offset mismatch (bits 0 / 1 / 2 / 3)
or a sensor report ID / ADC-width mismatch (1 / 2). Earlier HID refusals use the
shared apex.* transport events.

The exact-image fixture drives the production session through firmware and
geometry proof, calibration, first sample, two simultaneous positions,
independent depth, release and cleanup. It checks varied keycap region, unknown
layout, missing calibration for one position and out-of-region slots. Refusal
cases cover foreign identities, collection shape, both firmware versions,
transport failure, malformed calibration and ADC replies, and total absence of
calibration after requesting live samples. The production layout test checks
that the same token autoselects all 61 keys and revokes verified selection when
proof disappears. These are software checks. Hardware confirmation still needs
USB timing, travel range, multi-key operation, ordinary typing and reconnect.
The passive capture observed an exclusive-open conflict with GG, so the first
hardware check uses wired USB with GG closed.


## Verified tester delivery and status

Ordinary HallJoy 1.6.19.0, Release x64, 12,245,504 bytes. Installed hash:
080a87a2662b567cd8365d41464c77c434c34536dcf4a14dff0d05df05392a24.
Native checks, exact-image tester delivery (24 families), compiled layout
catalog, production-linked ANSI automatic selection, and profile recovery
passed. The Mini fixture recorded five positive scenarios, eight refusals and
61 physical channels. Its hardware-open count is zero. The verified binary
is build/bin/Release/x64/HallJoy.exe. Physical USB validation belongs to issue #13.

Main!C725, exact SteelSeries / Apex Pro Mini Wireless, changed from Research
incomplete to Implemented; awaiting hardware testing. Readback verified the
dropdown, both neighboring rows and the base and effective yellow fill of
B725:C725 (RGB 1, 0.9019608, 0.6392157). The live yellow audit matched all
284 entries. Readback is retained at
.local/research/steelseries-mini-wireless-issue13/sheet-yellow-readback.json.

## Prepared issue reply and verified build (2026-11-26)

The current ordinary HallJoy.exe is Release x64 1.6.19.0, 12,275,712 bytes,
SHA-256 eca7a028c03e6da33bf287b967061d843181758d3cacffadcfcc67f4e28ef3f2.
Its Mini USB receipt covers seven positive and ten negative scenarios,
including a timed-out layout query followed by verified calibration
synchronization. All 26 tester-family checks and the compiled layout
audit passed. Hardware validation remains open in issue #13.

The reply asks the owner to use the stock firmware 3.24.1 over USB, with
the receiver unplugged and GG closed, then check automatic ANSI selection,
partial and full travel on two independent bindings, release and typing.
Open log provides HallJoy.log after either a successful or failed run.

Delivery is planned through the next ordinary HallJoy release. After the
release is published and the Mini USB check passes on its exact asset, reply
to issue #13 with that release link and the USB test steps above. Include
the requested note that ChatGPT wrote the reply.

## Experimental 2.4 GHz receiver implementation, 2026-11-28

The stock 1038:1624 receiver accepts a separate read-only route on the same
65/65/642 collection. Its local 0x90 version report and the paired keyboard's
Nordic 0xD0 and STM 0x45/0x90 version replies must each report 3.24.1.
The receiver forwards the remote B4 layout query as 0xF4 and the B1
calibration and A2 depth requests under 0x45. Its dispatcher at 0x816808
selects the radio path before its local table, retaining the original
command bytes. The paired keyboard's radio callback at 0x25DF4 queues its dispatcher
at 0x22FD8, which masks the radio bit and reaches the reviewed STM handler. Factory ANSI plus
a complete calibrated sweep selects the existing 61-key preset.

The local replay at .local/research/steelseries-mini-wireless-issue13/
replay_dongle_depth.py, SHA-256 8488b8e8497148e2c0812dac9f6e7fca8bbcddc83df5a7e128bc5060464267f8, executes the actual receiver
dispatcher, outbound fragmentation (0x819264), inbound reassembly
(0x8192F4) and pass-through to the host (0x816A5C). It verifies byte-exact
delivery of the request, including the receiver's stock 35-byte fragment
size, all three version replies, five calibration pages and three independent
keys across depth pages. The synthetic depth sweep includes different levels
and separate releases. It also exercises the receiver's no-peer and busy
branches. Radio events, real pairing, SPI ready/transfer, the task queue
and USB delivery are modeled. Windows/RF timing, sleep, typing, analog range
and stability on physical hardware remain unmeasured.

The firmware sends 40 0A (busy) and 40 0F (peer unavailable) as short status
payloads on the same HID collection that carries echo-free ADC pages.
A status prefix can also represent a legitimate raw ADC value. Until there is
hardware evidence for a stronger discriminator, HallJoy discards the full
sweep on those prefixes and clears analog output. An explicit status or a
missing reply permits a new session after 5.5 seconds, beyond the firmware's
5-second outstanding request timer. Firmware or envelope mismatches require
reconnect or restart. The radio session starts with a 32 ms gap between
sweeps and serializes all requests. It issues no calibration, profile,
mode or pairing writes. The wired route retains its 8 ms spacing and is
selected first when both Mini device paths are available at enumeration.

For issue #13, validate USB and 2.4 GHz in separate runs with GG closed.
For the receiver run, disconnect the keyboard cable and connect through the
paired dongle. Confirm ANSI selection, gradual depth and independent release
for two simultaneous keys, normal typing, and reconnect after sleep or power
cycling the keyboard. Export HallJoy.log through Open log after each run.
The Mini session and cleanup events carry the transport PID; radio retries
record the status and stage. Bluetooth remains outside this trial.

Live Main!C727 retains Implemented; awaiting hardware testing. Readback
verified the exact model, dropdown and base and effective yellow fill for
Main!B727:C727. No status change was needed.

The behavior assessment is retained in receiver-assessment/assessment.json
under the private issue #13 research folder. It records the ambiguity and
GG ownership restriction with their evidence.

The installed HallJoy 1.6.19.0 Release x64 is 12,323,840 bytes, SHA-256
bfeae7b3ad07190b3018700ed2080230f6bd128ea52e1df641ea228bc6a236e4.
All 30 production-image contracts and the profile, layout and recovery gates
passed. The exact 2.4 GHz case passed four positive and eleven negative scenarios,
with all 61 ANSI channels and zero hardware opens. The USB case retained seven
positive and ten negative scenarios. This is the local candidate for the next
release and the two hardware tests.

## Offline research before implementation

The official 3.24.1 firmware contains a **wired experimental candidate**.
The STM controller records live ADC values for 70 firmware indices. Its read
handler can return 32 values at once. Replay linked the actual Nordic USB command
dispatcher to the actual STM handler across simulated SPI. Two HID transports
must be qualified separately. The 2.4 GHz receiver has a command-forwarding
branch, but its live radio exchange was outside this replay.

Disposition: **Research incomplete** for HallJoy integration. Firmware execution
proved concurrent sensor data and coexistence with the normal keyboard callback in
one modeled mode. Real USB/SPI timing, typing and the physical input range still
require verification. No runtime admission, support status change, or tester
binary was made for this issue.

## Hardware and logs

[GitHub issue #13](https://github.com/PashOK7/HallJoy/issues/13) identifies the
2022 ANSI 61-key model. The exact GG descriptors and firmware USB descriptors
identify wired keyboard 1038:1626 and 2.4 GHz receiver 1038:1624. Both descriptors
report bcdDevice 0381. On both products, MI_03 is FFC0:0001 with Windows report
lengths IN/OUT 65 and Feature 642 (report ID zero included). MI_04 is FFC1:0001
with IN 65 only. Bluetooth is a separate unreviewed transport.

| Attachment | Receiver MI_03 | Wired MI_03 | MI_04 on both |
| --- | ---: | ---: | ---: |
| apex_probe_report.txt | 296 | 304 | 0 |
| apex_probe_report_2.txt | 320 | 341 | 0 |
| apex_probe_report_3.txt | 312 | 874 | 0 |

The 2,447 input reports are summaries of passive reads. They include version,
profile and connection messages. The scripts did not issue a sensor request.
With GG open, some exclusive opens returned sharing violation 32 while shared
opens worked. This is an ownership observation, not a diagnosis of analog data
loss. The passive logs contain neither host OUT nor USB feature transactions.

## Official GG and firmware route

- GG 120.0.0 defines the STM version tunnel on both exact model descriptors
  (wired device specification lines 69-96, dongle lines 44-46 and 119-129).
  The wired prefix is 05, and turning on bit 6 in the receiver prefix targets
  the keyboard over radio. This is a known transport for the STM version query.
- The shared GG base descriptor names 83 as a paged onboard profile read
  (lines 1335-1354), BC as connection status (lines 23-24), and 17 as the Rapid
  Tap state (lines 663-666 and 2535-2547). MI_04 is the sync interface. GG's
  decoder handles connection, battery, profile, macro and settings changes
  (lines 640-751). A notification about an actuation change carries configured
  thresholds and a key mask.
- Nordic USB branch 22FD8 parses ordinary OUT and Feature reports through the
  same 53-entry table at 445E8. Opcode ID 05 takes the write-selected branch
  23360, which forwards the inner STM command at 28E30 and returns its reply.
  The outer selector is transport framing. The tested inner A2 is a sensor
  read. The legacy D7 is equivalent to local read 97 on 1626 (bit 6 is masked
  out by this dispatcher) and returns a single Rapid Tap setting byte. The
  existing SteelSeries analog parser has different caps and reply semantics.
- In the exact STM image, scanner processing at 08007860 copies current sample
  values into the 70-index array (store at 08007AE2). STM dispatcher 08009198
  maps A2 to 08008D8C through its 21-entry table at 0800D540. This handler
  returns requested indices as little-endian raw ADC words, up to 32 words
  per reply. A full reply has raw words starting at payload byte zero, without
  a command echo. Request pages of 32, 32 and 6 cover the firmware matrix.
  Firmware provides no frame sequence or atomic snapshot across pages.
- The STM B1 handler at 080084FC returns two calibration words per slot from
  the same calibration table used by the normal scan path (080078CE and
  0800790A-08007914). With a 70-slot calibration table, its strict range check
  reports status 7 for count 1 at offset 69. The official GG 256-entry
  profile index table names indices 0-67. Match the relevant region and
  physical keys before using it as the ADC mapping.
- The receiver dispatcher at 816808 has 31 local entries at 816B28 and checks
  bit 6 before the local dispatch. A transport branch exists independently of
  its local profile and connection commands. Working multi-key radio A2 reads
  and their timing remain unverified.

## Reproduction and next acceptance criteria

Run from HallJoy-main:

~~~powershell
python .local/research/steelseries-mini-wireless-issue13/replay_stm_adc.py
~~~

The fixture verifies the three firmware hashes and table sizes. In the normal
STM scan-mode fixture (mode byte 0 and scan state 2), it drives four synthetic
ADC frames through stock scanner code. Three independent indices change from
700/700/700 to 1000/3200/1800, then to 1200/2900/2400, then return to baseline.
All 70 words match across three pages per frame, with one keyboard callback per
frame. Modes 1 and 2 also populate the ADC buffer in the fixture, but mode 1
toggles GPIO on each read and neither mode shows the normal keyboard callback.
There is no reason to switch modes for the wired candidate.

The Nordic replay starts at its OUT dispatcher and follows the stock handler
and tunnel coordinator. SPI ready flags and transfer callbacks are simulated,
the STM reply is generated by the real STM read handler, and the Nordic USB
send callback captures the resulting payload. Separately the STM calibration
response and its end boundary are reproduced from initialized fixture RAM.
No physical keys, Windows API timings, MCU ADC/DMA timing, RF link or
persistent storage behavior were exercised. The sampled range is synthetic.

For a first wired tester build, use the verified ANSI geometry and check its
autoselection in the built catalog. Keep polls bounded and verify how the
device responds if the SPI ready waits at Nordic 3C498 and 3C4AE stall.
On hardware, check shallow movement, simultaneous holds, release, typing and
sustained polling with GG closed and open. Measure the complete-matrix rate
and check recovery after pause, sleep and reconnect. The radio path needs its
own measurements.

## Source pins

Official [GG 120.0.0 installer](https://engine.steelseriescdn.com/SteelSeriesGG120.0.0Setup.exe),
SHA-256 88b091f2a316d2bdbaed6cc78437b44fb57ae7252cf13be5a7466e468eb7cb26.
Internal device entries 272111142 keyboard and 272111140 receiver.

| Asset | SHA-256 |
| --- | --- |
| Nordic 3.24.1, 307200 bytes, flash base 1C000 | a351393392573bc5cba61b335f5f516f13a2d7fc6902860b65d379f90c9b6b98 |
| STM 3.24.1, 51200 bytes, flash base 08007000 | 20820e6eb4d0d0e278c7a4968dff1ec078e872edfa1a8a47d34c082efd073956 |
| Receiver 3.24.1, 184320 bytes | 7ad309bc6bbb869118937718ee56323ca6158cbb47fa1745a9ed240e66af89fe |
| GG keyboard descriptor, decrypted | 862af35363e7a025837e7afcd2919a4e8dc1e36bfda0067276aa9789dd2d58c1 |
| GG receiver descriptor, decrypted | f92f61e842cfa023f2ff3e9a8638a47c069aa5a7156f02264771893fe0ea7e37 |
| GG model shared descriptor, decrypted | 67d570bcd241345efa27b7dea174696913d5c1694ce16dd2b7853532383e79c8 |
| GG base_apex_2022_wireless descriptor, decrypted | e21d0065fed0ff1568a497948f0a80859dd809acdddb2642cc5d84d3e10e0022 |
| apex_probe_report.txt | 7cb3e8b70f007a3221bb255f97d9ad6b11195ee27e972c015c87d8446ce3cfd9 |
| apex_probe_report_2.txt | cd7bd1720fa3978d46055944b68ada0127e706ff767e12e03b91428c45b970ff |
| apex_probe_report_3.txt | f50c51aaef2726b52a0616ae3069ea9267cc4f592fb48068dab54bf10652cf3a |
| replay_stm_adc.py | 6fe9743915d89943fdb0c0c8a71ba3b1a9f8a87d8ee66b5200c99dc54f20bc28 |

The receiver internal window starts at 23000. Its external window maps file
offsets starting at 1A000 by adding 7F3000. USB descriptor file offsets: keyboard
29078, receiver 2BF38. Private logs and firmware stay under .local/research/.

## Public test requested 2026-12-02

The [issue reply](https://github.com/PashOK7/HallJoy/issues/13#issuecomment-7344736520)
points to the published [v1.6.19 release](https://github.com/PashOK7/HallJoy/releases/tag/v1.6.19).
It asks for separate USB and 2.4 GHz tests with GG closed, ANSI autoselection,
independent LT and RT travel and release, and one HallJoy.log per transport.
Issue #13 stays open for physical test feedback.
