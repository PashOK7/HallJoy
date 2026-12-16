# GitHub issue review, 2026-12-16

Read-only review of [all issues](https://github.com/PashOK7/HallJoy/issues?q=is%3Aissue),
comments, linked closing requests and releases. Ten issues, four open. Three
open pull requests are counted separately. No public changes or replies.
Latest release [v1.6.19.1](https://github.com/PashOK7/HallJoy/releases/tag/v1.6.19.1)
is Windows-only. Pre-1.7 working EXE SHA-256
827e831632abb74eb03427e7f9d1dfc872f64987272997f35a880d381a74f2ac
has offline tester receipts for Akko V3 wired, CritHit and both Apex Mini
transports. Receipts do not prove physical tests or public availability.

## Open

- [20](https://github.com/PashOK7/HallJoy/issues/20) K617RGB-MP-PT.
  Bootloader recovery request following a vendor SDK operation. No evidence
  of HallJoy triggering it. Local BR 63-key JSON digest matches the issue.
  [Existing evidence](NEO65_AND_PROTOCOL_EXPANSION_2026-09-24.md) covers
  normal operation only. No verified exit or matching BR firmware in the
  reviewed materials. Seek exact manufacturer recovery, no US substitutions.
- [16](https://github.com/PashOK7/HallJoy/issues/16)
  [Akko 5075 V3 HE](AKKO_5075_V3_HE_2026-12-05.md) 2807 wired ready for a
  tester in the current EXE. Receiver 5038 open error 32, no paired identity
  or analog proof. Test USB first, receiver separately.
- [14](https://github.com/PashOK7/HallJoy/issues/14) Linux.
  [Local native Rust port](../development/LINUX_DESKTOP.md), no public Linux release.
- [13](https://github.com/PashOK7/HallJoy/issues/13)
  [Apex Pro Mini Wireless 2022](STEELSERIES_APEX_PRO_MINI_WIRELESS_ISSUE13_2026-11-25.md).
  Shipped experimental in v1.6.19, requested separate USB and 2.4 GHz reports
  Dec 2. No later issue comment.

## Closed

- [19](https://github.com/PashOK7/HallJoy/issues/19) [CritHit](CRITHIT_C_LAVA_81_PRO_2026-12-16.md)
  closed by reporter, no public retest comment. Native reader local.
- [10](https://github.com/PashOK7/HallJoy/issues/10) MonsGeek M2 V5 HE supported since 1.6.12.
- [9](https://github.com/PashOK7/HallJoy/issues/9) AJAZZ AK680 V2 HE Sonix single-key limitation.
- [8](https://github.com/PashOK7/HallJoy/issues/8) Corsair K70 MAX no usable analog on reviewed 1.17.96.
- [7](https://github.com/PashOK7/HallJoy/issues/7) ATTACK SHARK X82 Pro HE moved to Discord, now experimental.
- [2](https://github.com/PashOK7/HallJoy/issues/2) UniversalAnalogInput contact answered.

Open PRs: #15 SDK-based Linux approach differs from local native port.
#17 configurable sparse velocity overlaps local Rust maximum-curve behavior.
#18 additive bindings remain a separate proposal. No closing PR links returned.

## Release readiness for #16

Latest asset v1.6.19.1 (623d1586) predates the 2807 fix. Current Rust
working image 827e8316 passed seven positive and nine negative wired cases
with ANSI auto-selection, no hardware opened. The version header still
identifies 1.6.19.1. Do not direct the reporter to latest for the fix yet.

The local development image enables MIDI. The separate gamepad-only
candidate a6e197c3 retains a UTF-16 MIDI settings string. That trips the
release gate, even though its MIDI import markers were absent. Verify
localization and feature guards. Reproduced the HEX80 static audit error
at line 61. The audit searches RunSession for a particular request call,
so this failure alone does not establish a hardware defect. Reconcile
both checks, run the full suite and review the versioned release before
publication. No publication or communication performed.

## Pull request review before 1.7

On 2026-12-16 the live open list contained exactly three PRs. Reviewed
each head against its base and compared it to this local tree. The local
tree is ahead of the published branch. The local copies of the diffs and
GitHub metadata are in .local/research/release-170-midi-20261216.

- [15](https://github.com/PashOK7/HallJoy/pull/15), d9911, 8b6e4366.
  GitHub reported conflicts. Its separate command-line program uses the
  Wooting Analog SDK and the older C++ mapping implementation. HallJoy now
  has native HID readers and Rust mapping on Linux. Preserve the Arch package,
  user service and no-output diagnostic use cases for review against the Rust
  binary. Its PKGBUILD and service target a different program. Do not copy
  unrelated Windows build changes into a Windows feature release.
- [17](https://github.com/PashOK7/HallJoy/pull/17), tvvoty, be54e910.
  The reported quiet fast strikes are covered by the existing Rust test
  sparse_and_unresolved_attacks_use_curve_end. The proposed manual override
  (including zero to restore the previous estimate) conflicts with the owner's
  requested automatic curve-end policy. Keep the current schema and behavior.
- [18](https://github.com/PashOK7/HallJoy/pull/18), tvvoty, d3a11409.
  Both Windows drop handlers already use release coordinates and modifier
  flags. The extra feature divides the curved contribution by the number of
  group members, including resting keys. Independent Shift bindings still
  compete by maximum. The patch also changes trigger cardinality, membership
  serialization, K4 host fallback and Rust ABI. A local git apply --check
  found six conflicting files including lib.rs and both drag handlers. The
  patch does not implement Linux profile editing for the new groups. Required
  parity cases include 50/100 percent, independent keys, trigger release,
  modifier precedence, copy/swap, legacy profiles and K4 software fallback.

The #19 reporter subsequently confirmed in-game use of the native CritHit
build. See the [retest](CRITHIT_C_LAVA_81_PRO_2026-12-16.md). For #16,
use the [1.7 preparation record](RELEASE_1.7.0_PREPARATION_2026-12-16.md)
before directing anyone to a public download.

## Owner decision for 1.7

Leave all three requests open. No remote review, merge or comment. Adapt
tvvoty's #18 locally for the shared Rust drop handler and frame builder,
Windows bridge, Linux profile editor and K4 capability checks. Preserve the
ABI size by carrying membership in the high bit of each private side slot.
Separate HID and membership before indexing key arrays, writing INI keys
or sending a firmware profile. The optional per-side mask distinguishes a
legacy group seed from an explicitly independent first key. Keep #17's
reported case as a regression test with automatic curve-end velocity.
See [validation](RELEASE_1.7.0_PREPARATION_2026-12-16.md).

## Follow-up review before publishing 1.7

Recommendations only. Close #15 with thanks for the Linux work and point
to the shared Rust port. Credit #18 as adapted in 1.7 and link the published
implementation before closing. A clean merge against the older public base
would still omit local integration work.

In #17 the default Match curve peak follows the End point even when it is
outside the graph viewport. This matches the shared Rust output. Disabling
it lets a profile force velocity 1 through 127 for unreliable strikes or use
zero to try the old estimate. The setting cannot reconstruct missing motion.
Keep automatic End handling for 1.7. Revisit a manual override only if a
player needs a different level for these strikes alone.

The Rust observer needs two significant rising samples and increasing time
to measure a stroke. Crossing the attack threshold in the first sample
can trigger fallback even at partial depth. A gap over 50 ms resets the
motion history. Unknown timing also uses End. The regression test sends
0 to 70 percent in one update with a 60 percent curve endpoint and expects
velocity 76 both with a 100 ms interval and without a usable timestamp.
