# MCHOSE Ace 68 III and JEDEL KL166 tester reports, 2026-11-24

Both reports are from HallJoy 1.6.16.0. The schema 2 analyzer verified the
latest snapshots with 30 of 30 providers, consistent source counts and no
observed queue loss. The original files are in Downloads.

## MCHOSE Ace 68 III

`message.txt` (122,785 bytes, UTC 2026-11-23 02:35:40).
SHA-256 `f6994bffcfcf9919f3aa0f04537cadd9ae9dad9cc33580e12e5a32e2c910ce6e`.
The tester reports that it did not work.

- Ace 68 -III and `3837:3003` match the existing MCHOSE ARM model.
  Firmware version 275 (BCD `0x0113`) is 1.13. HallJoy selected the
  65-byte HID collection, verified automatic enable and reported mode
  enabled on profile index 2.
- Seven connected snapshots (seq 2–8) report 67 mapped keys, zero accepted
  updates, zero provider failures and no valid sample age. The last snapshot
  is about 139 seconds after enable. Four gamepad axis bindings were set
  during the run. The only pad trace is neutral and precedes those bindings.
- The backend reports connected after verified mode enable, before its first
  decoded sample. The report cannot distinguish a silent stream from traffic
  ignored before decoding, or establish which presses occurred. It records
  successful enable and zero valid A0 samples.

See [ARM family implementation](MCHOSE_ARM_FAMILY_2026-10-02.md) for the
exact identity, built-in Ace 68 ANSI layout and 1.13 firmware evidence.

## JEDEL KL166

`HallJo12y.log` (49,410 bytes, UTC 2026-11-23 20:21:07).
SHA-256 `aa77ac873039d9a5605efbae0dcd999f18166e77d8db3938681d4be9ddcb8dce`.

- JEDEL KL166 is visible as `3151:502C`. Other metadata for the PID shows
  interface 2 with a control collection (`FFFF:0002`, 65-byte feature report)
  and interface 1 with a potential input collection (`FFFF:0001`).
- RongYuan found seven candidate collections, one control match, zero
  qualifying travel collections and zero pairs. The wired admission requires
  a 32-byte input report and a declared report ID 5 on `FFFF:0001`. The log
  does not include the input byte length or report IDs for that collection.
  Discovery stops before a board query or stream enable. The last snapshot
  reports zero analog sources.
- The OEM catalog has JEDEL board 2729 and Game Arena board 2790 on the
  same VID/PID. Profile selection still requires board identity.

See [the JEDEL catalog evidence](RONGYUAN_BATCH_7_2026-09-24.md) and
[the shared-PID entry](NEXT_PROTOCOL_REVIEW_2026-09-24.md).

Both models remain Experimental. The reports identify two different stages
for follow-up without establishing a new compatibility decision.

## Follow-up implementation

### Ace 68 III

The archived M HUB update for 1.13 has SHA-256
696a473926242d10ce0fdca0f1dd4df0d6f541e815e784db990f351f21039bb1.
Offline replay of the command 06 branch at 0x08012E32 with profile 2
showed that the firmware rereads the active settings from the profile
index held at 0x20003CBE. With both indexes set to 2, setting and clearing
the flag update the live gate at 0x2000772D. With different indexes, a
successful flash readback does not prove that the gate is on in RAM.
The report has no snapshot of the keyboard's live profile index. The
replay models the flash writer and stops at the timer wait. It does not
simulate USB timing, measure depths, or establish a profile mismatch on
the tester's keyboard.

The service at 0x0800E6A0 checks the RAM flag and uses the report builder
at 0x0800F10A. The builder writes the same A0 envelope and factory
descriptor on the command HID endpoint. Dispatcher activity resets
the firmware's initial stream counter. The earlier log establishes
neither continuous external configuration traffic nor a firmware defect.

The ordinary HallJoy stream reader now keeps one overlapped read posted
through quiet intervals. It cancels and drains that read before another
control command and before releasing the USB session. This removes
the old cancel and repost cycle caused by each 50 ms wait timeout.
Scoped Ace 68 III events record entry to the reader, the first ignored
frame class, aggregate received/accepted counts during quiet periods,
and the first valid sample. A zero sample is valid and still distinguishes
a working transport from an idle wait. Diagnostic additions contain no
raw USB reports or key values. This is a host-side improvement, with
the original zero-samples symptom still requiring a physical retest.

### JEDEL KL166

The exact OEM configuration associates 3151:502C and board 2729 with
Common68_K80AWQ68. The 68 ANSI positions match the factory HID set,
including Fn. The [normalized layout source](../research/jedel-kl166-source.json)
records the original catalog bundle and the manufacturer's product photos.
The photos confirm the physical positions. Labels follow the OEM factory
assignments where the illustrated keycap legends differ. The branded newer
web configurator linked by JEDEL uses another VID/PID family and was not
used as evidence for the reported board. JEDEL's separately distributed
[desktop configurator](https://www.jedelit.com/Download.aspx?ClassID=27)
does list the exact tuple. In index.a366e8da.js (SHA-256
59cce04e93a8bee1d90999941faeb0670a87297a9acaa475c5266cbc71770513),
the 512 factory-map bytes match the pinned OEM map exactly. Its editor
artwork adds a visual function-key row and omits two factory controls.
The HallJoy preset therefore uses the factory positions and standard
key widths verified against the product images.

The standard 32-byte, Report ID 5 descriptor match still has priority.
If it finds no travel collection, a control collection with the exact
JEDEL KL166 product name on MI_02 may pair with one FFFF:0001 MI_01
collection in the same USB container. Alternate framing is restricted
to the verified board 2729. It uses the Windows input length, bounded
from 5 to 65 bytes, and publishes only a live Report ID 5, command 1B
physical-slot sample within range. The reviewed OEM packet fields
occupy the first five bytes including the report ID. Other recognized
notifications carry no analog data. A different board on the shared PID,
including Game Arena 2790, cannot use this fallback. If assignment
metadata is unavailable, the exact factory map remains available.

The log now records the relevant collection capabilities, pairing choice,
stream start and first input. The new path covers the missing Report ID
declaration and alternate Windows report lengths without choosing a board
from PID alone. The tester's exact input length and first physical travel
are still unverified.

### Status

Fresh native Sheet read verified yellow and strict validation on JEDEL
Main!C425 and the MCHOSE Ace 68 family at Main!C539. Both models remain
Experimental. Keep the narrow board scope and existing README lists.

### Verified ordinary build

HallJoy 1.6.19.0 was built and installed through build_release.ps1.
SHA-256: 094891bd7548e1bbb3418439c9373d9f6d1a9b05c7fff25b4e717133ab08e892. The exact EXE passed all 19 registered tester
contracts. Ace 68 III and KL166 each passed three positive and five
negative scenarios. The independent pending-I/O test proved two timeouts
reuse the same read, then consume its completed report. The production-linked
profile test verified automatic selection, and the compiled catalog contains
68 distinct keys for each target preset. Native, support diagnostics and
startup-recovery checks passed. Both real keyboards were absent from the
local USB inventory. Physical travel and gamepad output on the tester units
remain subject to retest with this exact EXE.

## JEDEL follow-up received 2026-11-27

The report at 2026-11-26T20:52:37Z (92,785 bytes, SHA-256
`4a59af3a27c0784e05e708547728ff0e42b6162c6eba5f3ce7c4cf6563859e7d`) comes from HallJoy 1.6.16.0. Its `session.begin` also reports
1.6.16.0. Six completed snapshots show no analog sources. Windows
enumerates the expected JEDEL KL166 3151:502C interfaces. RongYuan
again finds seven candidate collections, one control match, zero
qualifying travel collections and zero pairs. The session never reaches
the board query or stream enable. This reproduces the old admission
behavior and leaves physical verification of the 1.6.19.0 path pending.

The current ordinary HallJoy 1.6.19.0 EXE is 12,284,416 bytes, SHA-256
`385a3be02ce5d754d674ee91dc781b621478de103b155ffb9dcb88b87476d05a`.
Its exact-image receipt retains the KL166 pairing and decoded travel,
independent release, cleanup and the built-in ANSI autoselection tests.
Ask for a fresh Open log report from the current EXE after closing the
installed copy and trying the keyboard over USB. Confirm 1.6.19.0 in
the report header. Status remains Experimental pending this retest.

The owner identified the attachment source as the local Downloads copy
`HallJoy (1).exe`. Its file and product versions are 1.6.19.0 and
its SHA-256 exactly matches the original verified 094891bd build above.
The fresh 1.6.16.0 report belongs to an older process. It cannot
establish whether the tester also launched the attached build.
