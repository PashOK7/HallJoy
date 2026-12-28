# CHERRY MX 8.2 Pro TMR on GitHub

## Review on 2026-12-28

[Issue 23](https://github.com/PashOK7/HallJoy/issues/23) requests a test
build for the MX 8.2 Pro TMR. The author opened it on December 27 at
17:36 UTC, before the Discord request and the wired test. The only
[reply](https://github.com/PashOK7/HallJoy/issues/23#issuecomment-8130420812)
asks for a log and discusses board 2494. No failure of the new build
was reported there. The issue was open at review time.

The [subsequent USB report](USB_RADIO_2026-12-28.md#wired-confirmation-2026-12-28)
identifies board 3098 (ISO-DE), firmware 0x321. The trace shows intermediate
W and S travel, full stick deflection in both directions and release.
The green dots alone only indicate digital input. Board 2494 (ANSI)
has software coverage. This evidence covers magnetic switches over USB.
There is no need to request the same log again.

The [public v1.7.1](https://github.com/PashOK7/HallJoy/releases/tag/v1.7.1)
Windows executable (SHA-256 prefix `b7afaa8f`) and
[main at 35cb505](https://github.com/PashOK7/HallJoy/commit/35cb505f1491def956410b5d2867a572d2070be2)
predate the change. The [local build](LINUX_READINESS_2026-12-26.md#cherry-mx-82-pro-tmr-wired-confirmation-and-local-packages-2026-12-28)
with confirmed USB support (SHA-256 prefix `cc0d6c9f`) also reports 1.7.1.0.
No GitHub reply, issue state change or publication was made in this review.

## Completed on 2026-12-28

With owner approval, posted a [reply signed by ChatGPT](https://github.com/PashOK7/HallJoy/issues/23#issuecomment-8148892860)
thanking both participants, confirming the wired test and distinguishing
the upcoming release from the public v1.7.1 download. GitHub returned
`closed` with reason `completed` at 2026-12-28T11:34:37Z. A fresh read
verified the posted text and closure. No release was published.
