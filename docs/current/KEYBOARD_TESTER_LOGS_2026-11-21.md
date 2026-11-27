# Keyboard tester log review — 2026-11-21

Five files match the screenshots by header UTC, build and USB inventory.
Hashes identify the local source logs. No raw tester logs are included here.

| Model | HallJoy | Log UTC | SHA-256 |
|---|---|---|---|
| Akko 5075 V5 HE | 1.6.16.0 | 2026-11-18 19:25:36 | `a0ed12b15d117e13be31605919e2bb0ba01446fc9c92e4d8f61520e4fa1b7189` |
| Akko TAC75 HE | 1.6.16.0 | 2026-11-20 22:11:17 | `b0b18a85c30cc16f5af1eeef55956a549e9a4a502374b6c4f079c547d2117367` |
| ROG Falcata | 1.6.16.0 | 2026-11-21 04:44:01 | `af7c385898d5d43fc4dce7e4c377e178f74331b35f75b878e6398835f1923619` |
| Womier M68 HE Pro | 1.6.19.0 | 2026-11-20 20:07:10 | `23a8c2e5674a5e1b45e98c07b2da560959d4e26876c0ce5beec757cdbf50370e` |
| MonsGeek MG75S HE | 1.6.19.0 | 2026-11-17 23:30:18 | `47c28afcbaf11ea2d54085b48f25117143fedcae7feb4f8b2c3e33d57de3b84d` |

## Womier M68 HE Pro

The new `womier.depth_ready` event establishes a live depth page 31 ms
after subscribing, 4.625 s before the first interrupt report in this session.
This confirms idle detection on the tester's USB 39AB:9016 board 3719 with
firmware 5.02. The report captures one startup and no later reopen. At the
last snapshot, 67 channels were mapped with 17,987 updates and zero provider
failures. No table-read failure is recorded. Through the last printed milestone
of 16,384 pages, the table recorded zero recovered press and release edges.

The profile log has global output cap 995/1000 and upper input endpoint
900/1000, with zero per-key overrides. The pad trace contains pre-curve values
of 900 and mapped values of 995. Observed LX endpoints were -32604 and +32603,
and both triggers reached 254/255. The profile cap explains that ceiling.
A 100% output cap allows full output at the existing input endpoint.

Some matched keyboard/analog records returned to zero after the Windows
key-up, with the largest recorded gap 1.563 s. The report logs digital
actuation and analog zero, which occur at different travel points. It does
not log physical rest or prove which recorded interval the tester felt as
sticking. The final pad trace is neutral. Live table replies and zero recorded
corrections do not establish whether the table itself held the reported value.
The next diagnostic question is whether the interrupt and table both hold a
nonzero depth during an observed release, and what the mapped pad does at
that same instant. Experimental.

## Akko TAC75 HE

The implemented RongYuan stream entry is board 2782, VID/PID 3151:502D.
The tester's keyboard enumerates with 38EE:0016. The 1.6.16 report starts
without a source and later connects on `addressed-099402` (protocol 3, FF60:0061)
with 82 mapped positions, distinct from the reviewed stream route. Snapshot
3 reports 74 updates and 589 failed polls. Snapshot 4 reports 104 updates
and 830 failed polls with the communication warning active. The current
addressed backend increments the failure counter for a failed write or a
missing accepted reply after the late window. This report does not
distinguish those cases and contains no board ID proving 2782 on this tuple.
The [follow-up investigation](AKKO_TAC75_HE_BY_2026-11-24.md) identifies
the separate official BY driver, 83-position geometry, and the fallback
address mismatch. Keep the existing reviewed-board Experimental scope.

## Akko 5075 V5 HE

The report sees `Akko Keyboard` 38EE:0001, interfaces 00, 01 and 02.
All 23 snapshots lack an analog source. The USB pair is shared with known
RongYuan boards including 3853 and 3269, as recorded in the
[FUN60 Ultra report](FUN60_ULTRA_2352_2026-10-10.md). The log provides no
board reply or specific firmware version. Match the exact Akko configurator
entry to the hardware and establish the read protocol before using this
tuple for discovery. The [official Akko product page](https://akkogear.eu/products/5075-v5-he-magnetic-keyboard)
lists wired and tri-mode 5075 V5 HE variants. The [follow-up investigation](AKKO_5075_V5_HE_2026-11-24.md)
matched four wired boards in the official driver and implemented the experimental
stream profiles and their ANSI/ISO layouts.

## ASUS ROG Falcata

All ten retained snapshots lack an analog source. The HID inventory sees
`ROG SPEEDNOVA 8K RECEIVER` 0B05:1AD0 and generic ASUS 0B05:19B6
interfaces. The log has no protocol response tying the keyboard to the generic
interface, or confirming the transport in use for keystrokes. Begin with
wired identification and verify the receiver mode separately.
[ASUS documents the Falcata as a split 75% model with wired and SpeedNova modes](https://rog.asus.com/support/faq/1055676/).
The [follow-up M703 firmware review](ROG_FALCATA_M703_2026-11-24.md) confirmed wired 0B05:1C2F and a
one-key limit in the stock travel monitor. Main!C66 is Research incomplete.

## MonsGeek MG75S HE

The file is byte-for-byte identical to the already reviewed Rocket League
message (30).txt. See the [previous analysis](MONSGEEK_MG75S_HE_2026-11-17.md).
It confirms 83 mapped channels, 65,626 complete sweeps and zero failures.
Supported for board 1674, 3151:5009, RF 2.00 and ANSI.

## Compatibility readback

MainA33:C33 and A66:C66 read gray, A45:C45 and A792:C792 read yellow,
and A590:C590 reads green on B:C, with matching base and effective colors
and strict validation in C. The live catalog check matches all 284 yellow
entries. No support decision requires a status change on this evidence.
