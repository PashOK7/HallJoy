# Security review

Last review: 2026-12-29, source commit `06655c120586`, by an AI assistant (Claude).
It covers what is listed here. It is not proof that HallJoy has no other defects.

## Network access

| Where to | When | Started by | Turn off |
| --- | --- | --- | --- |
| `api.github.com`, latest release of `PashOK7/HallJoy` | Once per launch | HallJoy | **Check for updates at startup** (off by default) |
| The same | At most once in 24 hours | HallJoy | **Check once a day** (off by default) |
| The same | Click on **Check for updates** | User | Do not click |
| `github.com`, files of that release, with redirects over HTTPS | Click on **Install update** | User | Do not click |
| `github.com`, `discord.gg` in the browser | Click on a link | User | Do not click |
| `127.0.0.1`, incoming only | While Input Overlay is on | User | Turn Input Overlay off |

The requests go through curl of the system, or wget on Linux without curl. They contain
the fixed name `HallJoy-Update-Check` and no version, settings or keyboard data. GitHub
sees the IP address. Android has no update check. There is no telemetry, and no code
sends logs.

Developer tools in `tools/` and `command/` contact GitHub or vendor sites when a
developer starts them. They are not part of the application.

## Threats and limits

- **Altered download.** The size and SHA-256 come from the GitHub API, the file from the
  release. This finds a damaged file. It does not prove who published it: whoever controls
  the GitHub account can replace both. That needs a signature with the key of the
  project owner, which does not exist yet.
- **A program that hangs or never stops writing.** Helper programs and the downloaded
  program end after 30 seconds, on **Cancel**, or when their output is too long.
- **A failed replacement.** The old program is put back. If that fails, HallJoy names the
  file where it is.
- **Older version.** Only a higher version than the running one is offered.
- **Transport.** curl and wget must use TLS 1.2 or newer. The system decides on newer
  versions and on post-quantum key exchange, because HallJoy has no TLS code of its own.
- **Web pages.** The overlay server accepts only `127.0.0.1` and `localhost` as Host, its
  own Origin and a random session cookie, and limits request size, clients and idle time.
  If all 16 slots are taken, a connection without a session is closed after one second.
  The pages carry a Content Security Policy and cannot be put into frames.
- **Pressed keys.** `/data` and `/data/state` answer 404 until the user turns the page on.
  They follow **Shown keys** and need the same session cookie as the overlay.
- **Other users of the computer.** The Linux helper runs through polkit, accepts a fixed
  set of device rules and refuses files it did not create.
- **Damaged files and keyboard data.** Profiles, layouts and reports have size limits.

Not covered: a program that already runs as the same user. It can change HallJoy, its
settings and its folder without any defect in HallJoy.

A log contains keyboard models, assignments and values of bound gamepad and MIDI
controls, so that it can show which bound keys were used. It has no typed text, serial
numbers or paths. For AULA HERO84 HE it can also contain the travel of unbound keys.
Read it before you post it.

## Checks

```sh
python src/HallJoyProject/tests/network_policy_static_audit.py
python -m unittest discover -s tools/tests -p test_network_policy.py
cargo audit --file src/HallJoyLinux/Cargo.lock   # and every other Cargo.lock
```

`command/Test.cmd` runs them on Windows. The network policy fails if a new address,
network client, listener, helper program or network crate appears outside its list, if
updates come from another project, or if a workflow gets more than read access. The
Rust test `requests_follow_the_settings` counts the requests for every setting.

The policy reads source text. It cannot see what a dependency does inside.

## Before a release

1. Run `command/Test.cmd` without a failure or a skipped vulnerability check.
2. Read every change of the lists in `network_policy_static_audit.py`.
3. Compare the table above and [Input and local data](../INPUT_AND_PRIVACY.md) with the
   program.
4. With both update options off, start HallJoy and check in a network monitor that it
   does not connect to anything.
5. Update the date and commit at the top.
