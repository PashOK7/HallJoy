# ATTACK SHARK X82 HE and Akko TAC75 HE reports reviewed 2026-12-26

## X82 HE over USB

Report 2026-12-23 06:05:29 UTC, 1.6.12.0, SHA-256
1a515533d4cf0eeacba823b0753d2f67a5dca925b7b57df7f19c2e71af4298ee.

Board 3086 on 3151:5029 reached attackshark-pro with 83 mapped keys.
Initial RongYuan rejection was followed by successful Shark identification.
The final connected snapshot recorded 76,600 updates and zero failures.
The separate last Shark checkpoint recorded 86,758 updates and 678 expired
pages. All 26 I/O error counters were zero. Over 405.093 s the three page
counts were 42,843, 20,751 and 21,421. These are individual page samples,
not whole matrix scans. The 758 pad traces contained 182 distinct RT values
including the initial unbound zero. Bound W reached full RT 255 and repeatedly
returned to 1 with zero native depth, mapped 5/1000 and global_low=0.
The report alone cannot attribute a dropout to a specific expiry. In Rust
shark_hid.rs timestamps and evaluates the pages on the polling thread using
saturating subtraction. There is no measurement of expiry on this unit in Rust.

Retain Supported for wired board 3086. See the [earlier hardware test](TESTER_LOGS_HE65V2_X82HE_2026-10-24.md).
The Rust Shark qualification exercises both 5029 and 5030 with board identity,
layout, depth and release. Hardware evidence in this report is for 5029 only.

## TAC75 HE over USB

Report 2026-12-23 18:48:04 UTC, 1.6.19.0, SHA-256
f1955093f51dc50383a8ca8da408c6784a6d0243cc7f29899b4c8ea4ffaed147.

RongYuan board 2782 on 3151:502D, firmware 0504, connected with 85 mapped
entries and 935 updates, zero failures. The RT binding was removed before
the first snapshot with nonzero updates. Only one neutral pad trace is present.
MAD68 Dual had zero collections and was absent in all snapshots. The old
banner in the screenshot does not establish a MAD68 connection. The legacy
UI merged inventory and protocol notices. The report lacks the notice mask
needed to identify the precise cause. Rust support_advisory.rs assigns the
MAD68 warning to protocol 26, separate from the stream on protocol 22.

Board 2782 still has layout None in rongyuan_wired_catalog.rs. The existing
83-position [BY preset](AKKO_TAC75_HE_BY_2026-11-24.md) uses ATC75 UUIDs on
38EE:0016. Verify 2782 geometry and channel assignments separately before
adding autoselection and qualifying analog output. Retain the current split.

## Local validation

Windows Rust 1.7.1.0 image SHA-256
e12f72d4a39e297ec59145673ccd6dc148ec56b04855a1fc7469bbbeb23af7f1.
Shark, support, stream reports, TAC75 BY and layout catalog CLI checks passed.
The catalog includes 83 positions each for X82 HE ANSI and Akko TAC75 HE ANSI.
The BY self-test does not exercise 2782. No live hardware, UI or release changes.
