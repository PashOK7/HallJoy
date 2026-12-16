# Dark Project ALU87B Gamma ANSI investigation, 2026-12-14

## Report

HallJoy 1.6.19.1, UTC 2026-12-14T14:57:02Z, report SHA-256
`311cc2e8b41c401a224c4c2a928f55624a72aa02ebcd8d42f4c91124ffe12fdd`.
Windows enumerated `1CA4:0101`, product `DPKB_GAMMA_87_ANSI`, interfaces
00/01/02. All three diagnostics snapshots cover 30/30 providers and report
no analog source. The RM 6x21 provider reported not present. Metadata alone
does not identify the firmware, report bytes, or ownership of the vendor collection.
This report predates the Gamma integration below.

## Evidence from the configurator

[Manufacturer](https://www.darkproject.eu/product/87bGamma) and
[downloads](https://darkproject.eu/drivers/) list Gamma and a firmware update
for Web Software support. The package is identified below.

Static review of the [WEB LAB mirror](https://github.com/allllpina/darkproject-fix/blob/41f9381aaf830cada03f6d21811e5872cba7359f/main.67f2a4ad434666c9.js),
SHA-256 `458b78b4dad28719ca28b0810a3d10a22a93e6c558b4afc64259cc68068f5601`.
The Git blob hash matched the pinned tree. This is a third-party snapshot.
Keep downloaded sources and reports local.

- GAMMA87_ANSI uses the exact ID, product name and FFA0:0001 collection.
  Despite the SparkLinkSeries class name, this differs from HallJoy SparkLink FFB0.
- ApplyTravelTest / OnTimerTravelTest alternates pages 1 and 2 at a nominal
  30 ms per request. RM6X21PacktoDevice and CombineData send 64-byte output
  reports with ID 0, command 0x12, selector 2. Calibration uses selector 6
  and separate state-changing commands. Keep calibration out of travel polling.
- initializeHidEvents recognizes 0x5C and response opcode 0x92, collects
  58 bytes from offset 6 and 60 per continuation from offset 0. At 356 bytes
  it interprets 178 little-endian words in thousandths of a millimeter.
  This describes host parsing, not guaranteed device framing or throughput.
- getKeyInfo resolves Matrix_LEDCode via the USB pair despite an internal
  ALU87A label. The 148-entry array contains exactly the same 87 distinct
  occupied key names as Matrix_KEYButtons. Zero-based W/A/S/D are 44/90/91/92.
  Eleven names lie outside the 126 positions used by HallJoy aula_round.rs,
  including Space 137 and Left/Down/Right 145/146/147. The existing RM decoder
  expects two 63-value halves. Adding an ID alone cannot establish compatibility.

## Official firmware package retrieved on retry

The [Gamma firmware ZIP](https://darkproject.eu/api/files/c64094b8-f8ff-4d49-8dd9-afe668c5eb90)
downloaded successfully after the earlier HTTP 403. The ZIP passed CRC checks.
Its only member is Dark_Project_Gamma_Firmware_v1.0.7_20241207.exe.
Static extraction from the updater's embedded file archive required no execution
or device access. Keep the package and images local under
`.local/research/dark-project-gamma-20261214/`.

The config.ini device section Device_a14UH4 matches USB 1CA4:0101 and
FFA0:0001 and names GK8440 v1.0.7 for board 33816833 (0x02040101). General
names v1.0.6 for Spark IAP Device. Both extracted images match their declared
sizes and contain JC_GK8440 and the respective App version strings. The
additional XS117_INFI67 files are not selected by the matching entry.
This identifies the package contents only, not the tester's running firmware.

| Local file or ZIP member | Bytes | SHA-256 |
| --- | ---: | --- |
| dark-project-gamma-firmware.zip | 15145165 | be1b27365246edf5802251fb6f60040c13501c623291e39fd44ede0a7fd9cdd4 |
| Dark_Project_Gamma_Firmware_v1.0.7_20241207.exe | 16161792 | 24d4d4603d8d1584ad9af66950b49f577955fb324b0dd72105f76def15da2600 |
| GK8440_App_v1.0.7_20241207a.bin | 81348 | 641773ccfdc636e810776d11c6653917d72a44b81fb858cc5902efc19acd7656 |
| GK8440_App_v1.0.6_20241204b.bin | 81364 | 718b0cad0dd7ee861e3de0cc96ee0924893404c7684686b715d40226be31f175 |

## Firmware replay and host integration

The WEB LAB indices above describe the mirror only. Firmware replay **supersedes**
the earlier 178-word hypothesis for both reviewed GK8440 builds. W is position
44, A/S/D are 64/65/66, Space is 111, Fn is 116 and Left/Down/Right are 119–121.
No LED padding belongs in the sensor decoder.

Local evidence under `.local/research/dark-project-gamma-20261214/` includes
`gamma_replay.py`, `gamma_results.json`, `assessment.json` and `REPORT.md`.
Replay starts after input validation at 0x0800B600 (v1.0.7) or 0x0800B5F8
(v1.0.6) and stops before enqueue at 0x0800B4E4 or 0x0800B4DC respectively.
The version, scale, factory rows, Fn0 replies and travel frames were produced
by the firmware with synthetic RAM and UID. Two 0x12/2 requests return 63
little-endian words each, including simultaneous partial and full travel,
independent release and all-zero snapshots. V1.0.7 dispatch at 0x0800BDAA
selects 0x20003596 or +126 bytes and serializes via 0x0800DB2C.
No scan-out, typing, filtering, device reset or USB timing was simulated.
Behavior review therefore remains incomplete on physical coexistence, packet
loss, filtering, configurator contention and crash recovery.

The wired 1CA4:0101 entry uses the existing RM 6×21 path. Windows uses the
existing HID transport and Linux uses hidraw. The Rust decoder handles both.
The 87-key ANSI TKL template matches every nonempty factory usage in order.
The layout token 64DDFB0DDDAA2AAA requires the exact board. Firmware label
text is optional. No command enters calibration, changes a profile or flashes
the keyboard. The initial implementation used the family polling pause,
independent of WEB LAB's 30 ms timer.

### Admission and tests

- Require exact USB and FFA0:0001 with 64-byte unnumbered reports both ways.
  Wrong collection, lengths, unavailable handles, other ownership and failed
  queue flush cannot safely carry the two-part exchange. Use discovery,
  selection and proof evidence in the ordinary support log.
- Require a checksum-valid 60-byte sync envelope, board 02040101, usable
  range and correlated physical rows. The reported scale on both versions
  is 100 µm nominal precision with 3700 µm maximum. No quantization is added.
  Structural errors, timeouts, missing continuations and implausible depths
  reject the round. The halves have no sequence identifier. A fresh session
  is required after uncertain transport. Identical valid delayed responses
  cannot be distinguished by software alone.
- Disabled, duplicate and remapped Fn0 actions do not determine identity.
  For the verified Gamma matrix, empty or incoherent action data falls
  back to physical positions. Transport errors are never hidden.
- The production EXE replay uses reconstructed frames and a fake transport.
  It covers four binding/firmware scenarios and ten refusal cases. It checks
  the automatic layout, active depths on both halves, release and clearing.
  The portable replay also drops the last continuation while D is held.
  Normal Windows support logs include bounded evidence for the first sample,
  multiple active keys, decreasing active count and session cleanup.

## Open checks

Confirm firmware version and Travel Test availability without updating.
Check partial travel, simultaneous W and D, independent releases, Space and
arrows, and normal typing. The web UI tracks one last button, so a single
indicator cannot establish a device limit. Verify actual packet boundaries,
scale, loss recovery, contention, cleanup and settings persistence before
runtime qualification under the firmware behavior and tester delivery rules.
No physical keyboard test or measured USB update rate in this review.

## Delivery and status, 2026-12-14

- Windows Release x64 SHA-256 `1fc3342ef3b0f84cce656f05df0272072b8a15a03a81af51f23488391c705b59`, 14,983,168 bytes. All 45
  tester-delivery cases passed, as did overlay and embedded license checks.
  The installed image matched the candidate byte-for-byte. The isolated
  Gamma replay also passed on the installed path with normal user rights.
  The earlier rejected candidate had a second App V guard. The regression
  covers absent labels with duplicate actions. Both platforms now scope
  the physical fallback to the confirmed board and its factory matrix.
- Portable Rust tests passed (354 passed, 2 ignored), Linux x86_64 cargo
  check with tests passed. No Linux hardware run. Layout pipeline checked
  87 keys, and AULA backend and protocol-family routing audits passed.
- Dark Project ALU87B Gamma, Main!C205 changed from Not investigated to
  Implemented; awaiting hardware testing. Read back the yellow B205:C205,
  strict dropdown, matching model, and unchanged neighbors A204:C204 and
  A206:C206. Local notice catalog passed. Fresh sheet-readback.json
  (677 models) agrees on Gamma. The cross-sheet notice audit still finds
  the previous GamaKay TK75 TMR yellow row. The Supported comparison also
  lacks ATK RS6 V2. Neither unrelated decision was changed in this task.

## Physical report and wired ANSI decision, 2026-12-14

The follow-up report at 17:34:07 UTC, SHA-256
`8f46fecfed7240f8871acdbb13cea678ed63eb4be2dc85ad092727fcaa4427d6`,
supersedes the pending physical test for GK8440 1.0.7 on Windows. The
initial probe and worker agreed on 1CA4:0101, FFA0:0001, board 02040101,
App_V1.0.7, 3700 um maximum and 87 mapped positions. Nine complete snapshots
show one connected native source. All ten retained provider records show
generation 1, no failed updates and no access or lifecycle errors.

The counter advanced from 1942 to 14498 over 193078 ms, averaging 65.03
complete matrices per second. Consecutive windows ranged from 64.63 to
65.14 Hz. This is measured application throughput. The tested Windows worker
requested a nominal 1 ms wait after a successful matrix. The report
does not separate wait time, HID latency or map refresh cost, so it cannot
establish a firmware ceiling or a worst-case gap.

All four WASD channels reached full travel. At uptime 104802453 the bound
D and W inputs were 55.2% and 53.2% with stick X/Y 16999/16288.
Records include independent returns to zero while another key remained
above 20%, both signed stick extremes and left trigger 0 through 255.
The trace ends at neutral. During a 1015 ms digital D hold the 26 interior
trace points (excluding the first 100 and last 50 ms) stayed at 74.1 to
76.1%. A short A zero between two movements coincided with distinct OS
release and press events. The trace is change-driven and time-limited.
It cannot prove all-key testing, uninterrupted delivery or the absence
of all transient issues. No physical Linux or 1.0.6 run is implied.

The wired ANSI promotion used the original decoder, timing and transport.
Require the installed Gamma replay to return no testing notice on the
verified USB route and still check the automatic 87-key layout.


### Promotion checks

The live row is now Main!C206 following the earlier unrelated insertion.
Changed Implemented (awaiting hardware testing) to Supported. Readback
verified B206:C206 green in both base and effective formats, the same
status dropdown and unchanged A205:C205 and A207:C207. The current Sheet
also contains the intervening ATK and GamaKay corrections. The promotion
plan, backups and readback are local under .local/dpgamma-*.

The 679-model readback passed the 107 Supported layout and 288 notice
checks. Compiled layout evidence came from a passing profile transaction
suite. All three affected reference checks and the notice preflight passed.
The broader native suite stopped at the pre-existing DiscoveryThread
expectation in analog_host_generation_static_audit.py. It was not changed.

The Windows Rust working image passed all 46 delivery cases and license
checks. The overlay process returned 1460 on shutdown once. The complete
overlay check passed when repeated on the identical image. Installed via
the normal publisher after verifying the hash, then ran the installed
Gamma self-test with normal user rights (exit 0). Installed SHA-256
`83de1c2e0e67bbda34735861d3c2ab556243bffb6dddb39bd4dbca82a0180ae1`.
No release published or messages sent.

## Response-driven wired Gamma polling, 2026-12-14

The earlier 65.03 Hz measurement predates this change. The 1 ms wait
came from the shared Aula MAX worker. The v1.4 artificial limits audit
already lists this wait under HJ-V14-P2-015. Neither the GK8440 replay
nor the WEB LAB UI timer establishes a mandatory inter-scan delay.
A separate local Windows run of 512 unsignalled event waits with a
1 ms request and timeBeginPeriod(1) during compilation measured 1530 us
mean, 1483 us median and 1788 us p95. This measures scheduler overhead
on the development host only. It cannot predict the tester's new rate.

The shared Rust decision requires the exact 0x02040101 policy and the
GK8440 factory table. It changes pacing only. Other identities, generic
admission and non-matching factory tables retain their previous cadence.
Windows production and Linux start another scan after publication with
no added sleep. Both still block on actual I/O. Stop, removal, bounded
timeouts and neutral cleanup remain in effect. Windows reads its device
change flag without a timed wait and prepares the physical usage map
once per session. The legacy and aggressive diagnostic clients retain
the old pacing.

Both halves still run sequentially. Each 0x12/2 request receives three
reports. Continuations lack independent transaction identifiers, so
pipelining or accepting stale replies could mix halves. Keep the queue
flush, checksums, travel validation and whole-matrix publication.

The initial Fn0 proof still reads two generations. Periodic 0x23 checks
formerly occupied 14 consecutive transactions every two seconds.
A live Gamma session now inserts at most one batch between full scans
and schedules the next check two seconds after completion. Applying a
new profile can therefore take another 13 scan intervals. Rust commits
only two consistent generations, retains the last coherent map on a
mismatch and propagates transport errors. A coherent all-zero map still
uses physical keys. No firmware, protocol commands, support status,
layout or analog scale changed.

Ordinary Windows HallJoy.log contains bounded `evidence.aula6x21 gamma timing`
windows of at least five seconds. `hz_x10` counts complete publications
per second in tenths, including stationary frames. Read time includes both
transactions and decoding. Publication covers the host depth update and
notification. Gap includes the intervening work across window boundaries.
Map counters include calls that retain the last coherent assignment table.
No raw reports or key values are added. Compare several steady windows,
including simultaneous movement, hold and independent release, against
the measured 65.03 Hz baseline. Check maximum gaps, retained maps, failed
updates and reconnects. A physical post-change rate is still pending.

### Verification

- Rust portable HID catalog library tests on Windows passed (356 passed,
  two ignored). The simulated clock advances 1 ms per IN report. The
  scheduled case verifies six IN reads per scan plus exactly one extra
  report per map batch and no added wait, including a final torn frame.
  Separate coverage rejects mixed generations, bad padding and I/O loss.
- Linux engine cargo check passed for x86_64-unknown-linux-gnu with
  --no-default-features. No physical device or desktop run was used.
- Aula backend, protocol family routing and project context audits passed.
  The Windows replay now interleaves a complete matrix after each map
  batch and checks that the remap first appears on the 14th reply.
- The Rust working image passed the 46 delivery cases, license checks,
  overlay checks and the installed Gamma self-test (exit 0). SHA-256
  `ff3324f33e0437fc2db273fa8f8be8f5c044a252c045aae00ba8a4847bdb2d84`.
  Backups and build logs are under .local/backups/gamma-poll-20261214.
  No external messages or release publication.

## Physical follow-up reviewed 2026-12-15

The tester reported successful operation after receiving the 14.32 MB
response-driven build. The only report attached in the follow-up thread
is the earlier 508885-byte report at 2026-12-14T17:34:07Z. It contains no
`gamma timing` windows. The 65.03 Hz measurement remains the baseline
for the previous build. The new report is qualitative, with no measured
post-change frequency, latency, or independent stability duration.

Wired ANSI remains Supported. Native readback of Main!A206:C206 before
and after the HATOR update verified the same model, Supported dropdown
and green base and effective B:C backgrounds. No change to this row.
