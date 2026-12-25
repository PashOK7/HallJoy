# HallJoy GitHub issue review, 2026-12-22

Read-only review of [GitHub issues](https://github.com/PashOK7/HallJoy/issues)
and replies via GitHub CLI. Eleven issues, five open and six closed. No open
PRs. The latest published [v1.7.0](https://github.com/PashOK7/HallJoy/releases/tag/v1.7.0)
includes a Windows EXE. No public comment, closure, release or implementation
change was made. This is a triage snapshot, without a support promotion.

- [#21](https://github.com/PashOK7/HallJoy/issues/21) opened Dec 18, no replies.
  AJAZZ x NACODEX AK680 MAX wired RGB dual 1K + 0.08 mm. Reporter entered
  upgrade mode in the SparkLink web driver, now sees Boot V1.0.1 and no name.
  Recovery request. No boot VID/PID, board identifier or exact image verified.
  Request label and driver screenshots and boot USB hardware IDs. Keep this
  separate from [known RongYuan profiles](AJAZZ_AK680MAX_SUPPORTED_2026-11-05.md).
- [#16, Dec 17 reply](https://github.com/PashOK7/HallJoy/issues/16#issuecomment-7813619296)
  materially updates the [previous review](GITHUB_ISSUES_2026-12-16.md).
  The tester confirms 1.7.0 wired Akko 5075 V3 HE, 82-key ANSI selection,
  steady partial LT/RT and independent releases. The API comment contains
  a truncated inline RF report, not two complete downloadable logs.
  At 16:52:34 UTC the 3151:5038 receiver identifies 2807 and gets three
  identity_pair_rejected events (detail 827412536). Prior open error 32
  no longer explains this run. Check src/HallJoyRust/src/rongyuan_receiver.rs
  profile() and rongyuan.rs halljoy_ry_stream_first_rf(). 2807 is known on
  3151:502F only. The receiver currently resolves 5038 via 5030 profiles.
  Follow up on the wired status separately and qualify the exact RF transport
  before claiming wireless support. The report does not prove RF depth.
- [#20](https://github.com/PashOK7/HallJoy/issues/20) has the owner's account
  reply. No further comments. [YBY351 recovery](REDRAGON_K617_BR_RECOVERY_2026-12-17.md)
  remains separate from the K617 application-mode reader.
- [#14](https://github.com/PashOK7/HallJoy/issues/14) Linux release request.
  Local port, no published Linux asset in the latest release. No maintainer reply.
- [#13](https://github.com/PashOK7/HallJoy/issues/13) Apex Pro Mini Wireless
  2022. No response after the Dec 2 request for separate USB and RF tests.

Most recent closure was [#19](https://github.com/PashOK7/HallJoy/issues/19)
on Dec 16. No later closures at review time.

## Follow-up work, 2026-12-22

Draft replies for #13, #14, #16 and #21 are in the private work packet
`.local/backups/issues-20261222-akko/issue-replies.md`. None posted. No public
release, tag or issue changes. Leave #20 open pending matching YBY351
recovery evidence. The K617 normal-mode reader cannot fix that bootloader.

### #21 recovery investigation

[AJAZZ's driver index](https://www.a-jazz.com/h-col-156.html) explicitly maps
AK680MAX 双1K+0.08mm磁轴单模RGB to the [HJ web driver](https://hj.sparklinkplayjoy.com/)
along with ALUX60 TITAN. The site currently serves
[index-nAeTS8-M.js](https://hj.sparklinkplayjoy.com/assets/index-nAeTS8-M.js)
(SHA-256 `0c57990b619bf9e95e3daf7f86c3456dda9d47d59b12f0aa50df295d2cf31b59`).
The WebHID picker lists 1CA4:0601, 1CA5:2E01 and 1CA5:2E02, FFA0:0001.
These are driver candidates, not an identification of the reporter's keyboard.
[OpenDriver](https://github.com/swrd1337/OpenDriver/blob/9a6e33691104a65a9831b7a52ed38c723ffdec31/docs/PROTOCOL.md)
describes XS135_AK680MAX_App on 1CA4:0601. This does not prove a matching image.

The official client sends SYNC on connect. Its 0x81 handler reads a little-endian
u32 from payload bytes 1–4 and logs 主板ID in the console, then reads run mode
at byte 7. Boot (255) skips the normal application name request. The console
also logs the serial. Request only the numeric ID, VID and PID. The Network
entry for getUpdate.php carries the same fields as decimal query parameters.
If BoardID is zero, retain it as inconclusive. Boot V1.0.1 alone cannot
select a board or prove the existing application is still intact.

The driver sends BoardID, VID, PID without an action field. Three read-only
requests to that legacy index using the picker pairs and synthetic BoardID=0
returned HTTP 200 with a missing-action error. The exact tester request was
not available. Direct anonymous queries to the newer SparkLink index returned
401. No verified factory binary or non-writing recovery command identified.
Do not substitute RongYuan images, another HJ device or a filename inferred
from retail branding. No updater, firmware or HID command run. Private source
and response snapshots are under the work packet's ajazz directory.

### #16 USB confirmation and wireless trial

The above review describes public 1.7.0. See the [tester evidence](AKKO_5075_V3_HE_2026-12-05.md)
for the subsequent USB promotion. The working tree now distinguishes wired
3151:502F board 2807 from remote board 2807 on 3151:5038. Only the latter
retains a hardware trial notice. No public binary was replaced.

The shared Rust receiver selects the V3 physical profile only after the remote
identity response. It uses the 82-key ANSI map, firmware-dependent units and
3.5 mm range. It skips the unused E6 query. The 1B stream starts before
synchronized E5 reads, with interrupt-only operation when synchronization is
unavailable. The ordinary desktop log records identity, scale, route,
subscription, first input, first complete table when present and cleanup under
`rongyuan.rf`. No firmware changes. Verify partial simultaneous W and A,
release one and keep the other still, then check typing with blocking off.
A physical wireless test is outstanding.

The previous built catalog and planned sheet passed the layout gate first.
Main B32:C32 was then updated after a fresh full comparison. Readback verified
Supported, green base and effective colors, validation and surrounding rows.
The structure audit found 155 blocks, the layout check covered 112 models and
the live notice check covered 286. The private packet holds the promotion plan,
full readback and original sources. Restore only reviewed packet entries after
checking current hashes. Reconcile the sheet separately if reverting USB.

### Local Windows build verification

HallJoy 1.7.0 in `build/bin/Release/x64/HallJoy.exe` matches the tested
candidate, SHA-256 `ef62dd94998180b32d3ca445e3bb3636bf1553fbde25982baadbaaf5c6392222`.
The publisher restored the running window. This is a local build only.

- The original native run failed in support_log_windows and process_generation_supervisor.
  Both passed separately without modifying the tests or their timeouts.
  The latter completed 1,008 generations. Initial failure cause unconfirmed.
  Profile transactions and all 19 recovery cases plus repeat startup passed.
- The NoMark replay caught a log timing error. A cancellation during the
  post-send wait could misreport a successful subscription. Log dispatch
  before pumping the first sample. Verify the event order in the fixture.
  The corrected core passed 479 tests and the Windows app passed 150.
  Two core and eight application tests are ignored by default.
- Normal release wrapper passed the support diagnostics, 52 image checks,
  53 delivery cases, overlay, layout and startup recovery gates. Final
  layout catalog checked against the live readback, 112 supported models.
  V3 ANSI contains 82 keys plus a knob. The V3 RF receipt passed 13 positive
  and 10 negative scenarios including automatic layout and independent
  releases. Hardware opened = 0. No claim about actual RF speed or stability.
- Private evidence under `.local/backups/issues-20261222-akko/` includes
  `before.zip` (SHA-256 `00c3b70810f8a95cfe13aa6ca129424614f6b1d8ab42e4a2d1052f41e5be2aa9`),
  `profiles.before.py`, `references.before.json`, `build2.log`, `phases2.log`,
  `rf-receipt.txt` and `final-layout/`.

### #21 follow-up, community recovery image located

The [same reporter's second issue](https://github.com/tuk3kCS/everglide-ae64-pro-webdriver/issues/51)
was closed by the collaborator who [provided a Drive folder](https://github.com/tuk3kCS/everglide-ae64-pro-webdriver/issues/51#issuecomment-7886209204)
on Dec 20. No reporter confirmation of recovery. The [linked image](https://drive.google.com/file/d/1g23Tc5OwwArEKzaZ-FUd1_jwgyy-xFHA/view?usp=drivesdk)
is XS135_AK680MAX_App_v0.0.6_20241228a(1).bin, 78288 bytes, SHA-256
`6d9e27ad00806b6e511d03989c83fe4a92054e9b2460d91fe4fbb12ae267e11d`.
No proof of manufacturer provenance or distribution rights. Keep the binary private.
The companion ZIP directory contains an Electron updater. No updater was run.

- Header board 0x06040601 (100926977), payload at 0x5C, size 0x13174
  at +0x0C, CRC32 0x60E43457 at +0x1C. Both size and CRC32 match.
  The image also returns that board constant at 0x9910/0x9914, called at
  0x5FDE before the response builder at 0x839C serializes the 32-bit value.
  AK680 MAX at 0x12B4C, USB device descriptor at 0x12BAC with 1CA4:0601,
  App V0.0.6 at 0x62BB. Key table at 0x10FC6 has 15+15+14+14+10 keys.
  OpenDriver mentions a different application version (1.0.0).
- The legacy index returned the missing-action error for this candidate's
  tuple. A control query for IPI Cloud98 still returned its download.
  Do not assume the whole service is down. The XS135 filename on that host
  returned HTML. The new API returned 401. Neither the bootloader version
  nor a matching filename verifies the reporter's particular unit.
- Private evidence in `.local/research/ajazz-issue21-20261222/`.
  AK680-check.html compares the reviewed SHA-256 locally, filters USB
  1CA4:0601 FFA0:0001 and uses one v1 SYNC only. It requires a valid
  0x81 response, matching board, Boot mode and Boot V1.0.1, fails closed,
  and has no updater or network path. Node fixture offline-check.cjs
  passed with the real file and simulated reports. No physical test,
  no recovery claim, no change to HallJoy admission or Sheet status.
  Provide the checker alongside the updated draft if replying. No message sent.

### #21 public follow-up, 2026-12-22

After explicit owner authorization, posted the [signed English answer](https://github.com/PashOK7/HallJoy/issues/21#issuecomment-7952927202)
with the offline checker in a collapsible code block and a link to the
existing community image. No binary was uploaded. Verified the posted body
and the issue state (closed as completed at 13:35:04 UTC). This closes the
support question. Physical recovery and manufacturer provenance remain unconfirmed.
