# MADLIONS NANO68 Pro USB, 373B:106D

2026-11-25. The tester's HallJoy 1.6.16.0 report (UTC 00:20:06,
205,163 bytes, SHA-256 50b73d925a9a0121b90c82fe0df8aba80bacf1ee3dbed6b442e6d7bf413b172f)
has 15 complete snapshot envelopes. Its HID inventory shows "Nano 68 Pro",
373B:106D, interfaces 00–02. No native or SDK source supplied live travel in
that report. The previous MAD68 Pro R A8/A9 route did not recognize this PID.

## Verified firmware and layout

- The [FGG HUB](https://hub.fgg.com.cn/) catalog bundle `index-D9yt26aK.js` lists
  373B:106D, Nano 68 Pro, magnetic-emperor-esports, usage 0001:0000, and update
  personality 373B:202E. The bundle SHA-256 is
  0ef6d7565f650dbc9ca0fc13f9ad7d2609ed47d29927a5216aa465f5635319e5.
- The original firmware catalog host resolved to the CDN's offline address.
  The [ATK CDN catalog](https://cdn.atk.pro/device/download/verb/firmwareFgg.json)
  provides the vendor manifest at the same path (SHA-256
  07bc2986314c5c45202329c3ed5155d5076b4956db9fe00975703f07368c033e).
  The three Nano68 Pro v1.08 images have distinct USB PIDs: 110C, 106B and 106D.
  The [Arbiter v1.08 image](https://cdn.atk.pro/device/download/keyboard/nano68/Nano68Pro_%E7%A3%81%E7%9A%87%E8%BD%B4_V108.bin)
  has 124,656 bytes, SHA-256
  47c047bb05a3d087f9d293e7e01618517abec5def17e6974de78c2f66f3e0cba,
  USB descriptor at 0xB200, BCD 0108, and a normal 03 reply with build
  stamp `Nov  8 2024,17:33:10`. The USB configuration at 0xEAE2 gives
  vendor interface 01 and 64-byte interrupt IN 82 / OUT 04. The descriptor
  at 0xB1A0 has no report ID or feature reports, giving 65-byte Windows
  buffers with ID 0. Stock image read and executed offline.
- The [AnalogKeys hardware report](https://github.com/nisayera/AnalogKeys/issues/1)
  independently confirms the normal A0 path on PID 106D under Linux Mint.
  Its [protocol notes](https://github.com/nisayera/AnalogKeys/blob/abaf1e4e7d2d124c97956984794a2cfc5001cd55/docs/protocol.md)
  document the same settings bit, live format and everyday keyboard behavior.
  The report does not identify the tester's firmware or validate HallJoy's Windows build.
- The official FGG HUB Nano 68 Pro binding selects the `En` layout in the
  pinned `vue-draggable-plus-cdvt9v0M.js`. The 68 HID identities from the
  extracted geometry exactly match the factory A0 descriptor set at 0xD050,
  including Home, both Alt keys and Fn. Layout token `NANO68PRO-373B-106D`
  selects the compiled `MADLIONS NANO68 Pro ANSI` preset after a valid sample.

## Behavior review

Offsets are file-relative. The dispatcher at 0x123E uses 30 explicit routes
out of 243 table entries at 0xABEC. The 05 handler at 0x1602 reads the stored
settings page at 0x20100. The 06 handler at 0xEAA calls the page writer at
0x966A before reloading the fixed 64-byte settings record into 0x20002DB8.
The partial update writes offset 7, size 1, flipping bit 3. Replay verified
exact full-page equality except for that bit and complete restoration once
cleared. It modeled erase/program and readback, with no actual flash writes.
The handler can reboot when byte 0 bit 0 is set (0xF2A) or when the low
report-rate nibble changes (0xF0E). HallJoy checks the reset bit and
changes only byte 7. Exclusive access to the exact vendor collection
prevents concurrent control writes from FGG HUB.

The normal change-only service at 0x52B4 checks the flag and waits until the
pending report is consumed. It walks 72 slots, four of which lack physical
descriptors. The conversion at 0x531E collapses depths 0–4 to zero. Reports
carry factory identity bytes 1–3, integer travel in 0.01 mm at bytes 6–7,
and the configured switch maximum in the same units at bytes 14–15.
Factory limits include 330, 334, 350, 376 and 400. A separate read of
assignment settings is unnecessary. The A0 generator reads its key tags from
the immutable table, so keyboard remaps cannot reassign sensor identities.

The replay queued W at 1.05 mm and A at 2.01 mm, then independent zero
reports. It also exercised left Alt and Fn. The normal scheduler calls
the A0 worker followed by ordinary processing (0x37D2–0x37E6), on separate
USB report paths. This establishes separation in the stock program.
Windows hardware typing coexistence, full-scale measurements, frame timing
and long play remain open. A lost release delta can leave a cached depth
until the next delta for that key or session reset. An idle held key should
retain its depth. HallJoy clears its own outputs on pause, disconnect and
exit.

| Route | Decision |
| --- | --- |
| One-byte update to the stock debug bit, followed by normal A0 | Selected for experimental delivery on the exact 106D v1.08 build. Gates: control collection, checksummed build response, complete settings read, reset flag clear before any write and readback of the modified bit. |
| Read the existing enabled A0 stream on the same build | Supported by the same reader. A pre-existing enabled bit triggers no write and remains owned by the prior configurator. |
| A8/A9 | A8 updates reference buffers and arms the calibration branch. A9 clears the calibration flags while leaving the live debug gate set in RAM. This path is excluded from the backend. |
| 55 A0, AA, DE, and VIA 02 96 | 55 A0 returns stored trigger records, AA uses the default handler, DE reads the RGB RAM buffer, and the scoped USB control handler has no VIA live-depth branch. |

The selected route has flash persistence. Normal pause and exit read the
current settings, clear only the owned flag and check readback. A lost handle
allows one cleanup attempt upon reconnect to the same collection while HallJoy
is running. A process crash, power loss or flash failure can interrupt
restoration. A pre-enabled flag is preserved. The offline model supplies
sensor caches, a due service timer, modeled USB acceptance and flash page
operations. It does not execute ADC startup, Windows HID scheduling, or
interruption during an erase.

## Reproduction and tester build

`python tools/review_madlions_nano68pro_firmware.py <vendor-106D-v1.08.bin>`
uses Unicorn and llvm-objdump. The downloaded image and manifest remain in
`.local/research/madlions-nano68-pro-20261125/`. The replay's evidence includes
firmware identity, settings preservation, calibration side effects, key
descriptors, two simultaneous keys and independent release.

`tools/layout_pipeline.py check MADLIONS` verifies the layout outputs.
`--halljoy-madlions-nano68-self-test` in the normal HallJoy image checks
activation with a modeled control transport, three positive and ten negative
cases, independent samples, cleanup and compiled layout autoselection.
The first valid A0 report establishes the runtime analog source and yellow
notice. Ordinary Open log retains identity, activation, first sample,
multikey, release and cleanup summaries without raw HID payloads.

Test over USB with FGG HUB closed. Use the keyboard normally, confirm
gradual and independent movement, release to neutral, and check Pause/Resume.
Send the ordinary HallJoy.log from Open log, including if activation fails.

## Delivery verification

The hash-pinned behavior assessment in the local research directory returns
LIMITED_ONLY for normal-a0-debug-flag. The linked receipt confirms 3
positive and 10 negative Nano68 cases, 68 physical channels, first sample,
simultaneous keys, release, cleanup and layout. Native and production-linked
profile checks passed. The installed HallJoy.exe 1.6.19.0 has SHA-256
78ef6893eab535c8f33520154670d156847ef3a43ed54adcb67aae6ffad38abe,
identical to the production candidate. No physical Nano68 was attached to
this Windows host.

2026-11-25 Sheet readback: Main!C525 changed from Not investigated to
Implemented; awaiting hardware testing. Base and effective B525:C525
backgrounds are yellow (#FFE6A3). Validation and neighboring rows are
unchanged. The full live Sheet audit matched all 283 yellow entries.

## First hardware report, 2026-11-26

UTC 2026-11-25T19:43:21Z, 154,750 bytes, SHA-256
50531b8b80829975a797b683f7787b6c191d1b004ef90f72146241f5630c26fc.
The exact control collection was admitted. Windows returned sharing violation
32 at each of 36 exclusive-open attempts over about 175 seconds. Nine snapshots
and no queue loss. No firmware query, subscription or settings write happened.
The tester reports a restart and reconnect with no known conflicting software.
The log identifies neither the handle owner nor a firmware failure.

The old busy telemetry handled M30HE only. Nano68 therefore showed a generic
communication warning despite repeated sharing violations. Nano68 now reports
the same busy state and uses a banner that identifies exclusive access without
ascribing the cause to an app. Startup records an exclusive-open check before
the UAP child starts, on the same precisely claimed HID collection. That check
closes its handle without sending a report. The normal worker retains exclusive
ownership for the actual flag operation, retries on the existing cadence, and
records the later open result. An initial sharing violation on the next run
would establish that it already exists before that UAP child. An initial
success followed by a failure would narrow the time window.

Native production tests reproduce sharing violation with no outgoing reports
and distinguish access denied. Main!C525 remains Implemented; awaiting hardware
testing with yellow base/effective fill and strict validation. No hardware
confirmation of the A0 route yet.

Verified ordinary HallJoy 1.6.19.0 for this retest, SHA-256
1e09e9377974b4f39196116b93b7d723bdfabb62a18aaeb987cb4e60a6571cd0.
Native, exact-image tester, profile, layout and recovery gates passed.


## Second hardware report, 2026-11-26

The tester's follow-up at 16:46:07Z (181,417 bytes, SHA-256
`cbda7fa755573097cb097304bea4a06c0a16c1bbb942b967f52c3ea0083a5e34`)
is preserved locally as `nano68pro-tester-164607Z.log`.
Windows enumerated the exact 373B:106D HID control collection
(0001:0000, 65/65/0). The exclusive access check returned
ERROR_SHARING_VIOLATION (32) at uptime 59471687, 16 ms before the
logged start of this HallJoy session's UAP child. All 44 worker opens
returned 32 over 215 seconds. The last complete snapshot had
access_busy=1, connected=0, mapped_keys=0 and updates=0. The Nano68
worker stopped at CreateFileW, before sending firmware identification
or settings reports. The report establishes a sharing conflict but
does not identify the other handle or its owner. See
[Win32 sharing modes](https://learn.microsoft.com/en-us/windows/win32/fileio/creating-and-opening-files).

The tester reported one instance of left/back motion in Outer Wilds
that stopped after increasing the game's deadzone and could not be
reproduced. The retained pad trace has one all-zero sample and the
report identifies no live analog source. It does not corroborate the
motion or attribute it to a device. The active HallJoy alert correctly
reports the open failure rather than a protocol or range failure.

Keep the existing exclusive boundary around the flash-backed update
and the current Experimental status. A shared open test by itself
would distinguish access modes but would not establish safe concurrent
writes. The next useful hardware observation is whether FGG HUB can
open the same keyboard on this PC with HallJoy closed. Loading the
current profile is sufficient. Close HUB before retesting HallJoy.
If available, a HallJoy USB retest on another Windows PC distinguishes
a machine-specific conflict from a broader access issue. No new
binary was warranted by this report alone.

## Shared passive reading

The reviewed 106D v1.08 producer emits A0 input reports on travel changes
when the debug flag is active. A passive Windows path could open the same
collection with GENERIC_READ and FILE_SHARE_READ | FILE_SHARE_WRITE.
Accept analog only after valid A0 reports. With the flag off, this path
waits without enabling it. Keep flash changes and their cleanup on the
exclusive path. The tester's error 32 is from an exclusive read/write
open. A shared read probe is needed to tell whether Windows allows it
and whether the keyboard is already emitting A0 reports.
[Win32 HID reading](https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/obtaining-hid-reports)
and [sharing compatibility](https://learn.microsoft.com/en-us/windows/win32/fileio/creating-and-opening-files)
describe these as separate conditions.

AnalogKeys uses HIDAPI's shared Windows open and reports 106B working
on Windows and 106D on Linux Mint. These observations establish a related
precedent. Shared reading on this tester's 106D Windows setup remains open.
[AnalogKeys hardware results](https://github.com/nisayera/AnalogKeys#supported-hardware)
and [HIDAPI Windows open](https://github.com/libusb/hidapi/blob/master/windows/hid.c#L344-L357).

## Tester access diagnostics

The ordinary worker first tries the exclusive read/write path. On a
sharing, lock or access denial for the exact 106D control collection,
it next tries shared read/write for the reviewed firmware and settings
queries, followed by a separate shared read-only handle for A0 input.
The shared read/write handle sends command 03 and reads the first eight
settings bytes with command 05. The exact firmware replay verified the
responses and observed zero flash operations.
Activation and restore command 06 remain exclusive. A shared session
never acquires the settings flag lease.

The ordinary support log records one access probe with the three Win32
results, observed firmware version and reviewed settings outcome. A
readable stored debug bit reports debug_flag_set or debug_flag_clear.
The active RAM flag can differ. Failed or malformed queries remain
separate outcomes. The A0 observation establishes live stream behavior.
A positive unreviewed build reply limits shared operation to diagnostic
sampling. Otherwise live, structurally valid A0 frames on the exact
collection can establish read-only analog and select the same ANSI
preset. A zero-depth report is acceptable. A write-settings reply ends
a shared session and clears outputs so the worker can re-evaluate access
after an external configuration change. Ordinary pause, disconnect and
I/O failure also clear the outputs.

The worker periodically releases an unproven shared reader and retries
exclusive access. no_a0_observed means no A0 arrived during the read
attempt. It does not infer a disabled flag or a hardware fault from
silence. The report distinguishes malformed A0 frames, read errors and
the first valid report. It does not identify the Windows handle owner.
Open log after trying ordinary gradual presses and releases in Gamepad
Tester. Include the report even if the virtual stick stays at zero.

### Verified tester executable

HallJoy 1.6.19.0 Release x64, `build/bin/Release/x64/HallJoy.exe`,
12,284,416 bytes, SHA-256
`385a3be02ce5d754d674ee91dc781b621478de103b155ffb9dcb88b87476d05a`.
The native production-session fake exercises all three open modes,
error 32 and access denied, the stored flag set and clear, unreviewed
firmware, shared motion/release, the ANSI layout token and no shared
settings writes. The exact EXE passed 26 tester families, including
seven Nano68 query outcomes and the shared A0 reader. Profile, layout
and startup recovery checks passed. No physical 373B:106D was attached
to this Windows host.

## Third hardware report, 2026-11-27

The diagnostic report at 17:56:37Z is preserved locally as
nano68pro-tester-20261127-175637Z.log (182,152 bytes, SHA-256
9fd6759bbe9aaff415eb30bad8213db77c0931072b75355cbc0637fdc67cf744).
The exact 373B:106D control interface returned sharing violation 32
15 ms before this HallJoy session started its UAP child. In all 18
worker attempts, exclusive open failed with error 32 and both shared
opens succeeded. The shared read/write handle received a valid
firmware identification reply for 1.10. The built-in write gate is
for the reviewed 1.08 build, so the branch logged unreviewed_firmware
and stopped shared inspection before the settings query. Consequently
the stored debug bit is unknown. There was no activation attempt
or settings write. All 18 read-only windows ended with no A0 frames,
no other reports and no read error. The final complete snapshot had
access_busy=1, connected=0, mapped_keys=0 and updates=0. The unchanged
UI outcome therefore coexists with working shared access.

The transfer distinction is proven. The conflicting open's owner and
a live depth route on this 1.10 build remain unknown. The current
official FGG firmware manifest served by the ATK mirror matched the
pinned SHA-256 in Verified firmware and layout, and lists 1.08 for
the Nano68 Pro variants. The 106D version-history query returned an
empty list. A 1.10 filename following the exact 106D 1.08 convention
returned HTTP 404 on the mirror. No exact 1.10 image or independent,
verified read-only depth route for that build was located. Keep the
activation gate and do not infer protocol compatibility from command
03. The next useful hardware comparison is whether FGG HUB alone
loads this keyboard and whether it offers a working live travel view
without calibration. The exact 106D 1.10 image is needed to review
shared activation or a read-only depth command. The result does not
supersede the Experimental trial for the exact reviewed 1.08 image.

### Firmware 1.10 activation check

The vendor updater metadata returned no upgrade data for wired PID
4205 with version 1.10 or version 0, and for the documented update
personality PID 8238 with version 0. Its version history was empty for
both IDs. The archived vendor images advertise BCD 0108 for three
distinct PIDs, including exactly 106D. The separate AnalogKeys 106D
hardware report leaves the firmware revision unspecified.

Removing the revision check alone would still leave the 1.08
activation path blocked at exclusive open on the tester's Windows
system. A shared read/write handle can send the device information
query. Applying and restoring the debug flag over that handle would
also change the transport and allow another handle to interact with
the same settings page. On 1.08 the command persists settings to
flash. For 1.10 the exact settings layout, command effect and cleanup
remain unverified. The 1.10 image or exact device evidence is needed
to review the activation path.

### Fresh source check and shared-write replay, 2026-11-27

A cache-bypassing recheck downloaded the same ATK mirror catalog
and the same legacy and V2 FGG HUB bundles as the archived copies.
The mirror's catalog still lists only 1.08 for the three Nano68 Pro
variants. The updater reports empty histories for wired PID 4205
and bootloader PID 8238. Upgrade queries for 4205 at 1.10 and 0 and
for 8238 at 0 all report no upgrade data. The same history endpoint
returned four versions for control PID 12901 (a separate model).
The vendor CDN and ATK mirror returned 404 for the two checked
1.10 filenames based on the Magnetic Emperor 1.08 download name.
No 1.10 image was located. Raw metadata and source hashes are in
firmware-110-source-recheck-20261127.json in the local research folder.

The current V2 bundle enters and exits Travel Test through a separate
simulation-mode command, 36. The local device registry initializes
from deviceConfigList and has 74 entries. It contains neither 106D
nor 202E. The legacy bundle explicitly registers both IDs for this
keyboard. On exact 106D stock 1.08, dispatch-table entry 36 resolves
to the default handler at 66D6. The V2 implementation supplies no
evidence for using that command on this board's 1.10 firmware.

A new replay of exact 1.08 interleaved a second client's write between
HallJoy's read and write of settings byte 7. Both enable and restore
set the expected debug bit in the readback and silently overwrote
the second client's change to bit 1 in the same byte. The test models
ordered USB requests and flash; it touches no physical keyboard.
The fixture receipt is v108-shared-settings-interleave-20261127.json
in the local research folder. A matching 1.10 settings layout would
leave this race unresolved if the same full-byte write were used.
The 1.10 review needs to look for a dedicated transient command or an
operation that preserves concurrent updates. No activation build was
produced because the exact 1.10 behavior is still unverified.

### Official 1.10 acquired through legacy FGG HUB, 2026-11-27

The tester's firmware screenshot identified the legacy HUB screen.
ConfigPage-W6m-4pvW.js renders the installed deviceInfo.version.
Click me to view opens the updater from index-atDYWjbU.js. Its
StepNumber helper requests the ATK Hub Cloud firmware catalog. This
legacy endpoint supplies both 1.08 and 1.10 for 373B:106D with the
Nano68 firmware mark. It supersedes the negative result from the
other catalog and updater queried above.

- [Exact vendor catalog](https://api-hub-cloud.atk.pro/firmware/14139/4205/Nano68/list)
- [Official 1.10 image](https://bpcdn.atkgear.com/hub-cloud/file/0be1ba609e505efa0f4fbace0472acae.bin)
- 1.10 image size 124,656 bytes, SHA-256 aab820ee0ee640a2c1e7e78063c2aca21f290aa8a76e320978f71bc32cd024b8.
- Device descriptor offset B4F8 identifies 373B:106D and BCD 0110.
  Configuration descriptor FE58 retains MI_01 vendor HID, 64-byte
  interrupt IN 82 and OUT 04. The 72-slot identity table at E398
  is byte-for-byte equal to 1.08. The catalog's 1.08 download is also
  byte-for-byte equal to the previously replayed 106D image.
- The device info command reports Apr  8 2025,15:17:01.

The offline replay executed the 1.10 dispatcher at 123E and producer
at 5310 with modeled flash and USB readiness. The 05/06 settings
sequence enabled A0 reports for independently pressed W and A,
reported both releases, stopped A0 and restored the original 256-byte
settings page on disable. Flash modeling recorded erase and program
for each transition. In both enable and restore, interleaving a
second client's change to bit 1 of settings byte 7 caused the stale
write to overwrite that change while the debug-bit readback passed.

Command 36 reaches the default handler in 1.10. A8 changes the RAM
debug bit and enters calibration. A9 clears the calibration state
but leaves the analog bit set. Those paths supply no reviewed
transient enable and disable pair. The replay neither opened hardware
nor modeled Windows request scheduling or concurrent command delivery.
The local source and result are review-nano68-v110.py and
nano68-v110-shared-review.json. Current 1.10 support remains
unverified on hardware. The shared settings path does not qualify
for a tester build with other writers allowed.

### Tester build with exact 1.10 admission, 2026-11-27

The wired 373B:106D worker recognizes both 1.08 Nov 8 2024 17:33:10
and 1.10 Apr 8 2025 15:17:01 after the same checksummed firmware
identification. The latter build identity comes from the exact
official stock image replay. The ANSI preset is still selected from
the exact identity after an accepted A0 sample.

The worker tries exclusive read/write first. In the reviewed
exclusive session it enables A0 when needed, then restores the
owned setting on pause or exit. The collection shape, valid build
reply, complete settings response, clear reset bit and write
readback protect the settings transaction. Unknown build stamps
retain diagnostic passive handling. A pre-enabled setting stays
owned by its original configurator.

On a busy or access-denied exclusive open, shared read/write checks
firmware and reads the settings header. Shared read-only then
listens for live analog. For the exact 1.10 build, a valid A0 report
can connect the passive reader and select the preset. If the saved
flag is clear, it records debug_flag_clear. Runtime A0 frames are
still required because the saved bit and the active RAM bit can
differ. The shared handle sends no settings writes or cleanup.
It records the open errors, firmware, saved-bit state and stream
outcome. The runtime retains the existing retry and output reset
on exit. The earlier shared-write race remains out of this path.

The exact ordinary HallJoy.exe 1.6.19.0 at
`build/bin/Release/x64/HallJoy.exe` has 12288000 bytes and SHA-256
`0ce67cbc7a28550369a432184686ecfe7dc9345ba4f5f0886ecb58880f960862`. All 26 exact-image tester
families passed. Nano68 exercised 5 positive cases, 11 negative
cases, 14 shared inspections and the passive reader. The native
production worker fake ran both firmware replies through all access
outcomes and verified current settings, multikey travel, independent
release, cleanup and the layout token. Profile, layout and startup
recovery checks passed. The new binary's result on the tester's
physical device is pending.

## Fourth hardware report, 2026-11-27

The report at 19:43:35Z is saved locally as nano68pro-tester-20261127-194335Z.log.
Size 216139 bytes, SHA-256 70a38d55394dc11e6a495211f499dd2019d5f67d60c2fad2a43edcef27edace4.
This build reached the saved settings query that the previous test skipped.
All 27 attempts returned exclusive_error=32, shared_rw_error=0,
shared_ro_error=0, settings=debug_flag_clear and firmware=0110. The
first sharing violation preceded the UAP child start by 31 ms. None of
the 26 completed shared read windows received A0 or another report.
The last window was still listening at export. There were no enable,
write acknowledgements or restore events. The final snapshot recorded
present=1, connected=0, mapped_keys=0, updates=0 and access_busy=1.
The report confirms the firmware identity and the inactive stream with
the saved analog flag clear. The conflicting handle's owner is unknown.

A candidate next access mode on the exact vendor collection is
GENERIC_READ | GENERIC_WRITE with FILE_SHARE_READ alone. Win32 checks
the sharing modes against both existing and new handles. On a local
temporary file, either an existing reader or an existing writer
reproduced the report's three open outcomes. The additional mode opened
with the existing reader and failed with error 32 with the writer.
Holding the additional mode allowed a second reader and denied a new
writer. This proves the distinction for the file fixture. The Nano68
HID behavior remains unmeasured. Compare the additional mode on this
device before relaxing any firmware-write boundary.
[Microsoft CreateFileW sharing rules](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew).

## Shared-reader activation tester, 2026-11-27

The previous tester allowed shared reads from a stream that was already
running. The physical report found the v1.10 flag clear, so this build
tries to activate the stream without requiring a fully exclusive handle.

After a sharing, lock or access denial, HallJoy retries the same exact
vendor collection with GENERIC_READ | GENERIC_WRITE and FILE_SHARE_READ.
It immediately probes a second handle for GENERIC_WRITE. Only a sharing
violation from that second open establishes the required write boundary.
Both opens occur before any firmware report. The first handle remains open
through the existing firmware proof, settings read, flag change, A0 stream
and owned cleanup. The existing attempt limits and reconnect cleanup apply.
Other readers may remain connected.

An unconfirmed writer boundary falls through to the existing passive
reader. An unreviewed firmware reply can also fall back to diagnostic
reading. The previous mode with FILE_SHARE_WRITE still allows information
and settings queries only. Firmware write commands stay on the verified
writer path. The logger records writer_access with share_read_error,
second_writer_probed, second_writer_error and write_owner. A working
stream uses access=shared_readers and records first_sample and cleanup.

The native production worker fixture exercised 1.08 and 1.10 with both
fully exclusive and shared-reader activation. It also covered a refused
share-read open, an unexpectedly open second writer and access denied
without a sharing proof. The native suite and the ordinary 1.6.19.0
x64 build passed. All 26 exact-image tester cases passed, including
Nano68 writer_access=1. The profile, layout and startup recovery gates
also passed. Physical HID access in the new mode awaits the tester's log.

Ordinary tester image: build/bin/Release/x64/HallJoy.exe, 12289024 bytes,
SHA-256 cef13497e0c3badbcba55cac28a4b49deb57e74cc7c873aef3eea966a39b2858. Previous source and rollback
manifest are in before-shared-readers-20261127.zip in local research.


## Fifth hardware report, 2026-11-27

The shared-reader activation build produced the report at 20:52:34Z.
The original is archived locally as nano68pro-tester-20261127-205234Z.log.
Size 119011 bytes, SHA-256 caea80bd98e1804c1429d3bc9a026bc47ad66d1c87372bf24be359c4f074d4bf.

All 11 attempts on the admitted 373B:106D collection (0001:0000, 65/65)
returned exclusive_error=32 and share_read_error=32. The second-writer
probe was never reached because the first share-read open failed.
Shared read/write inspection and shared read-only listening both opened
on all 11 attempts. The device reported firmware 1.10 with its saved
analog debug flag clear. Ten completed listening windows saw zero
reports, including zero rejected packets and zero other reports.
The last window was still listening at export. No activation or restore
write ran. The final native snapshot was present with connected=0,
mapped_keys=0, updates=0 and access_busy=1.

The preflight sharing violation occurred 15 ms before the UAP child
started. This rules out that child as the cause of the initial denial.
The open matrix is consistent with an existing write-capable open,
but it does not identify its owner or rule out a HID-stack sharing
constraint. No new firmware or support-status conclusion follows.
Resolving the sharing conflict on this tester's machine remains the
next discriminator before another transport change.

## Intermittent reboot follow-up, reviewed 2026-11-28

In the Discord screenshots, the same tester reports analog working after
one Windows reboot and failing again after the next. The working screenshot
shows a connected source with analog updates. The failed screenshot shows the
HID busy banner. The Process Monitor screenshot filters by HallJoy.exe,
CreateFile and SHARING VIOLATION. This view excludes other outcomes and
does not show successful opens by other processes. HallJoy's busy flag can
represent Win32 32 or 33, while the fifth hardware report specifically
recorded 32. The current screenshots do not identify the failure code,
owner or activation access mode for these runs.

No newly downloaded report was uniquely associated with either screenshot.
The banner's stock v1.08 wording is a fixed UI string and cannot establish
the connected firmware version. Request ordinary Open log exports while the
failure is present and, separately, while it works. Collect the failed report
before unplugging or restarting. Compare firmware build, writer open result,
activation mode and first accepted A0. The intermittent result remains
Experimental.

## Paired hardware reports, reviewed 2026-11-29

Both HallJoy 1.6.19.0 logs are archived under the model's local research
directory. They identify the same 373B:106D vendor collection (0001:0000,
65/65/0). Both latest snapshots contain all 30 providers and the HID
candidate identity/interface sets are identical.

- Working run, 2026-11-28T20:54:04Z, 101018 bytes, SHA-256
  d4cc519cf2853da328e8e256b97c63075fa2cbff3147a98ff03e15b308b8508f.
  The access preflight passed. The worker verified stock 1.10 (0110),
  received a settings write acknowledgement, verified activation, and
  accepted A0 with access=exclusive. The snapshot showed 68 mapped keys,
  626 updates and zero failures. The retained aggregate showed ten
  exercised channels, three held together and at least 28 releases.
  The pad trace varied in both left-stick axes and the right trigger,
  then returned to neutral. The report ends during the live session.
- Failed run, 2026-11-28T20:58:15Z, 47601 bytes, SHA-256
  17cce022c6b1a31ef31410710803b022e01b431f471d463841f0f2056fd45559.
  The access preflight returned Win32 32 at uptime 44546, 32 ms
  before uap.child_started. The worker's exclusive and share-read
  writer opens each returned 32. Shared read/write inspection and
  read-only listening succeeded. The same firmware 1.10 reported a clear
  saved debug flag. The listener received zero packets. No settings
  write or analog publication was attempted.

This is the first hardware confirmation of usable analog with 1.10.
The failed boot reproduces a sharing conflict before firmware activation.
The tester's startup ordering observation is consistent with another
handle taking up compatible write access before HallJoy, or with an
equivalent stack-level access conflict. The local reports identify
neither a process nor its intent. To identify the holder, inspect
successful opens on the exact vendor collection as well as HallJoy's
failed open, with Process Monitor collection started during boot if
necessary. The November 29 follow-up did not identify a holder or
confirm a fix after reboot. The December 5 support decision below
supersedes the provisional Experimental assessment.

### Supported scope, 2026-12-05

The owner approved Supported for the wired `373B:106D` NANO68 Pro ANSI on stock firmware 1.08 and 1.10. The successful 1.10 hardware run confirms analog on the tester's keyboard. Version 1.08 is covered by firmware analysis and production-path replay. The HID-busy diagnostic still applies when another handle prevents the write needed to activate the stream.
