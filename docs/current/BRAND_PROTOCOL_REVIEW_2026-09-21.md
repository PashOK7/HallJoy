# Brand protocol review — 2026-09-21

## Support criterion and outcome

Owner clarified that physical testing of every model is not required for Supported
when the known protocol and implemented route are established. This supersedes
previous yellow wording for the four locally implemented additions. It does not
assert that every device by a brand must work, or that new hardware was tested.

Sheet Main C294/C300/C304: Supported with custom firmware (K6/Q2/Q4 HE ANSI).
C542: Supported (Wooting 80HE+, including ordinary/split ANSI/ISO).
The earlier implementation, checks and local candidate remain unchanged.
These code additions are local; GitHub and the installed v1.6.0 EXE are unchanged.
README and SUPPORTED_HARDWARE now describe the local supported set.

## NuPhy: all remaining five catalog models inspected

Primary manufacturer bundle: https://drive.nuphy.io/static/js/main.23dc78ef.js
Snapshot: docs/research/final-layout-sources/nuphy.js
SHA256: 8b8fe5fdb1c13092bd3f38476688e4435b2ffdfcca552ba4b36d5fe149f27fba

| Sheet row | Model | Manufacturer USB PID | Outcome |
|---|---|---|---|
| 409 | BH65 / BH65 HE in Drive | 6130 | Yellow: known protocol, depth scale unverified |
| 410 | Field75 HE | FE70 | Supported |
| 411 | Field75 HE V2 | 6132 | Yellow: known protocol, depth scale unverified |
| 412 | Halo65 HE | 6112 | Yellow: known protocol, depth scale unverified |
| 413 | WH80 wired | A011 | Yellow: known protocol, depth scale unverified |

All five have VID 19F5, usage page 1 / usage 0 in the manufacturer's device
catalog, matching HallJoy's generic admission. No PID allowlist change is needed.
Modules 69731, 70396, 26068 and 96470 identify the exact models. Module 86736's
factory registers non-mechanical devices on the shared Pt protocol class;
module 97822 export Rx=X delegates to isMechanical, not to model generation.

The shared A0 calibration parser (Mt string index 491, parseCalibrationStatusBuffer)
reads the key identity at bytes 1..3 and travel at bytes 6..7, BE16. HallJoy's
existing UAP path reads key code at 2..3 and value at 4..5, BE16, normalized by
800 (1600 for Air60/Air75). The current manufacturer parser does not establish
the meaning/range of bytes 4..5 on the four additional models. This is a specific
missing compatibility fact, not proof of an incompatible protocol or a broken
keyboard. Do not substitute bytes 6..7 or assume a new scale without evidence.
No calibration, firmware, lighting or device command was sent.

Field75 HE has independent firsthand upstream support evidence: the UAP author
explicitly identifies it as personally tested at
https://github.com/AnalogSense/universal-analog-plugin/issues/1 .
The shipped generic decoder already covers it. Existing Air60/Air75 stay green.
Wireless/dongle WH80 is not established by this wired-device review.
The bundle also mentions Gem80 HE / Halo65 HE Pro outside the present Sheet's
NuPhy rows; no new catalog rows or support claims were created for those names.

Static inspection only: string pools were decoded from literals and checksum
rotation using restricted arithmetic, without executing vendor JavaScript.
Scratch decoded maps: .local/nuphy-reviewed-pools-20260921.json (54 pools).

## Razer: actual boundary, not a failed download

The preceding investigation did not attempt to download Razer firmware.
OpenRazer identity support alone does not prove HallJoy analog report compatibility.
Huntsman V3 Pro 8KHz PID 02CF has identification evidence, but no verified payload
matching the shipped report-7/report-11 decoders was established here.
Other new Razer revisions remain unpromoted; no claim of impossibility.

Tartarus Pro has a concrete existing fork implementation:
https://github.com/DenkiSuki/Soup/commit/2ef6356
It adds PID 0244, report ID 6, a dense fixed array of twenty 8-bit key depths
normalized by 255. HallJoy's admitted Huntsman models use report IDs 7 or 11.
This is a separate decoder/integration, outside the owner's current instruction
to avoid different-protocol work. The fork does not establish Tartarus V2 Pro.
Related primary identity evidence:
https://github.com/openrazer/openrazer/issues/2633
https://github.com/openrazer/openrazer/issues/2793

## Sheet verification and scope

Workbook: https://docs.google.com/spreadsheets/d/1ueQ4labXpuBOmGjCkUcJllNJ68Jzx4py2MuQm-p-R7c/edit
Nine status cells changed. Four NuPhy dropdowns gained the exact status
Known protocol; depth scale unverified, with one narrow conditional rule.
All existing dropdown choices and other rules were retained. Readback confirmed
five green B:C pairs (RGB .65882355/.8666667/.70980394) and four yellow B:C pairs
(RGB 1/.9019608/.6392157), with the intended model names and values.
No runtime edits, hardware tests, visual runs, build or publication this follow-up.
Backups: .local/backups/brand-protocol-review-20260921.

## NuPhy Halo65 HE follow-up, 2026-12-02

Sleepy reported variable input before changing NuPhy IO settings, loss of
input when trying FiveM and after interacting with Virtual Gamepad, and
recovery after toggling the setting. The final switch position and installed
firmware version are unknown. The HallJoy 1.6.16.0 report from December 1
at 14:32:28 UTC (213,477 bytes, SHA-256
`fab515b6ce73cc27ded5515a42d2557d3c32dd213e6cc4fd5e99dc599abfd707`)
shows the Halo65 HE `19F5:6112` and an Xbox 360 controller
`045E:028E`. All 15 snapshots showed one SDK source and zero native sources.
The captured gamepad report was neutral and no varying bound-key depth was
captured. The report does not cover the successful test.

The [official NuPhy IO bundle](https://drive.nuphy.io/static/js/main.879eac07.js)
identifies `19F5:6112` via HID usage page 1/usage 0, uses the 67-key ANSI
key array (module 97075 export `r3`), and enables Gamepad Mode for firmware
117 onward. Its gamepad UI passes changes to `setGamepadFunction` with the
current keyboard mode. The official catalog entry has business ID
`1930211384677928961`. Its firmware history attributes the introduction of
gamepad simulation to version 117. The formal firmware API reported version
119 on December 2. Vendor SHA-256 values match the extracted BINs.

| Firmware | VID:PID in stock image | USB configurations | BIN SHA-256 |
| --- | --- | --- | --- |
| 116 | `19F5:6112` | Three HID interfaces | `67c7ca220341e0654ba3c44874952a7486a49b8edf09643eeb87f799e8dc031f` |
| 117 | `19F5:6112`, `19F5:6113` | Three HID interfaces or four with a HID gamepad | `2e65d59e6e9b61a7fb11569dcd0f0f010309b3921904dfa053e92c9539389d46` |
| 119 | `19F5:6112`, `19F5:6113` | Three HID interfaces or four with a HID gamepad | `60d9d0bad20091b41df0bab58efec1371d4e478f96bbff87d36d8b19d044e6d8` |

The gamepad configuration inserts a Generic Desktop Game Pad interface at
MI_00 and moves the 64-byte vendor report collection from MI_01 to MI_02.
Both configurations describe the vendor collection at page 1, usage 0.
The stock image therefore explains why changing gamepad mode can require a
new HID session. It does not show whether travel stops coming from the
keyboard or whether HallJoy keeps reading a stale collection. NuPhy IO also
uses `6113` in its Halo65 HE Pro registry, so that PID alone cannot select
an exact retail model. The observed `045E:028E` is separate from the NuPhy
HID Game Pad and does not prove that the bound axes moved.

The generic UAP decoder already admits usage 1:0 for NuPhy and uses the
first 16-bit A0 value at bytes 4–5 with a generic scale of 800 for this PID.
Independent depth across the physical matrix and the correct scale remain
unverified. The gray review notice comes from the exact `6112` catalog
entry and can coexist with a connected SDK source. Keep Research incomplete.

For a decisive hardware comparison, switch Virtual Gamepad off in the
same NuPhy mode, close NuPhy IO, reconnect USB, and run HallJoy. Slowly
press two bound keys and release them independently in Gamepad Tester.
Check the Xbox axes in `joy.cpl` before using FiveM. If repeating the
toggle causes a failure, capture Open log at failure and after recovery
with the firmware version and switch state marked. This separates HID
reconnection, changing key depth, and game/controller selection.

### Virtual Gamepad warning

HallJoy checks the current Windows USB topology for the exact Halo65 HE
product string on `19F5:6113` and an `MI_00` Game Pad collection (usage
1:5) under the same USB device. It uses metadata and does not change the
keyboard settings. The scan repeats on topology changes.

The yellow warning appears when the built-in controller is present and
the UAP snapshot has no matching analog source. If UAP already lists this
PID, HallJoy first observes a letter or digit down on one of its keyboard
interfaces and leaves time for UAP to publish a sample. If several devices
share the alternate PID, this key-activity check is skipped because the
raw path alone cannot distinguish them. An idle registered
source alone cannot cause the warning. An observed nonzero depth on this
PID or removing the built-in controller dismisses the warning. Other
analog keyboards do not count as evidence for the Halo65. While the
warning is visible, the user can turn off Virtual Gamepad in NuPhy IO
and reconnect USB. The notice transition is recorded as
`support.nuphy_virtual_gamepad` with value 1 (shown) or 0 (cleared).
The model remains Research incomplete pending analog report validation.

The ordinary 1.6.19.0 build passed the native-layout inventory test, notice
policy tests, exact-image support self-test, and 31 tester delivery cases.
Installed EXE SHA-256 `5901435314dda1b98a46fb37949cffc0b54cb3d919da9828ef8ff710b6b884ac`. The actual Halo65 HE
mode transition remains a hardware check.

### NuPhy models with a confirmed USB gamepad mode (2026-12-02)

The NuPhy IO board registry and the stock binaries from its official firmware
service identify these wired configurations.

| Model | Firmware | Normal VID:PID | Gamepad VID:PID | Controller interface |
| --- | --- | --- | --- | --- |
| Halo65 HE | 1.1.9 | 19F5:6112 | 19F5:6113 | MI_00 HID Game Pad, usage 0001:0005 |
| BH65 | 1.1.2 | 19F5:6130 | 19F5:6135 | MI_00 HID Game Pad, usage 0001:0005 |
| Field75 HE | 2.1.1 | 19F5:FE70 | 19F5:FE71 | MI_00 HID Game Pad, usage 0001:0005 |
| WH80 | 1.2.3 | 19F5:A011 | 19F5:6139 | MI_00 HID Game Pad or XInput (USB class FF/5D/01) |

Sources: [NuPhy IO update history](https://www.nuphy.io/en-US/firmwareUpdate),
[NuPhy IO board registry](https://drive.nuphy.io/api/nuphyIo/keyBoardList), and
[Windows HID hardware IDs](https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/hidclass-hardware-ids-for-top-level-collections).
The official per-board endpoint is
getLastFirmwareVersionsByType?businessId={keyBoardId}&type=1.
BIN hashes and descriptor offsets (device descriptors followed by configurations):

| Model | SHA-256 | Offsets |
| --- | --- | --- |
| BH65 | 2e8c2186de7d187e306f03b87358f930a70862a9434138b19891651d85b713a3 | FBCC/FBE0, 14C74/14CD0 |
| Field75 HE | 5b9fcb928555e22608600450c001e0e8c176d8de9ad7cd42ec6bbe4612b1a335 | E3F0/E404, 13CCC/13D28 |
| WH80 | d11bbbf33ada74e1cd72644b9e9fd23022bf0685c11eb43f9135ca7ccc408970 | 11C80/11C94/11CA8, 154E8/15544/155B8 |

HallJoy applies the warning rule above separately for each model and requires
the matching product string and the controller interface under that USB parent.
One model's working analog input cannot suppress another model's warning.
The scope is wired USB. The public firmware images reviewed for Air60 HE (120),
Air75 HE (110), and Field75 HE V2 (111) expose only their regular keyboard
interfaces. NuPhy IO has identifiers for Air75 HE and Field75 HE V2 gamepad
variants, but the reviewed public images cannot validate them. The diagnostic
leaves hardware support statuses to the existing compatibility checks. A
live toggle and analog recovery on each physical keyboard are still pending.

The 1.6.19.0 build passed the native-layout inventory test, notice policy,
linked-image support self-test, 31 tester delivery cases, and the profile
and layout gates. Installed EXE SHA-256
0ceb5501a50738da27796a759547df584faae4ee4e04032a4974bb133bacb596.
