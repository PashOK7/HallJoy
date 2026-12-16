# ATTACK SHARK R98 HE — 2026-12-05

The owner approved Supported after STILMA reported on Discord that the
R98HE worked for proportional throttle and brake in ETS/ATS. The report
identifies the retail model. The exact support scope comes from the
existing device catalog.

Supported route: wired USB `3151:5029`, RY5088 board `3743`,
factory/Fn mappings and the built-in 98-key ANSI preset
`ATTACK SHARK R98 GT + R98 HE + R98 Pro + R98 Ultra ANSI`.
The shared layout token is `624A0C77FAD9EE19`. R98 Pro board 3754
shares the token and PID, so the testing notice is suppressed only
for board 3743 after live native identification. Custom remap readback
is outside this route's scope.

[Family implementation](ATTACK_SHARK_FAMILY_SUPPORT_2026-09-20.md) and
[layout provenance](ATTACK_SHARK_FAMILY_LAYOUTS_2026-09-20.md).

The Rust working build and its ATTACK SHARK self-test passed. The
portable notice-mask test passed. Working EXE SHA-256: `341bab013445f5e23f229710f3ca6f414e8b62d1bd3e6e05cce4f75858912730`.
The compiled layout catalog and the live support-notice catalog passed
against the updated sheet. Main!C110 was read back as `Supported` with
the correct colors and the existing dropdown. R98 GT and R98 Pro remain
awaiting hardware testing.
