# Contributing to HallJoy

I welcome new keyboard support and fixes for real problems. I make the final
decisions about features, design, architecture and releases. Please agree on
a new feature with me **before writing code**. I would rather ship a few
carefully designed controls than add another setting for every edge case.

**Need help getting a keyboard working?** Use [HallJoy Discord](https://discord.gg/X5QsZJdN5a).
For a model request, post the exact model and revision, connection mode and a
reviewed `HallJoy.log` in **#keyboards**. See the [keyboard guide](../docs/KEYBOARD_SUPPORT.md)
for compatibility checks, AI assistance and protocol research.

## What belongs on GitHub

| You have | Start here |
| --- | --- |
| A reproducible HallJoy bug, including a regression on a supported keyboard | [Report a bug](https://github.com/PashOK7/HallJoy/issues/new?template=bug_report.yml) or submit a focused fix. |
| A working implementation for a keyboard | Submit a PR with the [keyboard checklist](PULL_REQUEST_TEMPLATE/new-protocol.md). No prior proposal needed. |
| Concrete protocol findings without a complete implementation | [Share protocol evidence](https://github.com/PashOK7/HallJoy/issues/new?template=new-keyboard-protocol.yml) or post the same report in Discord. |
| A new feature or a change to how the app works | [Propose it first](https://github.com/PashOK7/HallJoy/issues/new?template=feature_request.yml). Wait for my explicit approval of the scope and design. |

Please search existing issues and PRs first. Setup help, detection questions
and problems specific to one game go to Discord. If you can isolate a defect
in HallJoy, include those steps in a bug report. I may redirect support
requests, ask you to split a PR or close unsolicited features. Agreement on
a proposal does not guarantee a merge.

## One change per pull request

Fork the repository, branch from current `main` and use the
[PR template](pull_request_template.md). Include the tests and documentation
for that change. Split independent changes even if they touch the same file.
A new protocol, its layout and its tests belong together. A theme picker,
an updater and an input optimization each need separate review.

- **Keyboard support.** Verify the device and transport, real analog travel,
  built-in layout and automatic selection. Use the shared Rust implementation.
  Keep platform differences at the OS boundary. Follow the
  [tester contract](../docs/development/TESTER_BUILD_CONTRACT.md) and
  [firmware review](../docs/development/FIRMWARE_BEHAVIOR_REVIEW.md).
  State what ran on hardware and what was simulated. I handle public support
  status and the spreadsheet.
- **Bug fixes.** Give the reproduction, expected and actual results, root
  cause and smallest effective fix. Add a regression test where possible.
  For performance fixes include comparable before and after measurements
  with the hardware, workload and build settings.
- **Approved features.** Link my approval and show the user flow, defaults,
  edge cases and recovery. Fit the existing UI at small window sizes and
  different DPI settings. Translate all user-facing text. Preserve profiles,
  bindings and existing behavior. Show the cost of new dependencies,
  executable size, memory, CPU/GPU work and input latency where relevant.
  Disabled features must add no avoidable background work. Include tests
  and explain any platform limitations.

Keep unrelated formatting, rewrites and redesigns out of the PR. I do not
accept unfinished features, unsolicited telemetry, analytics, network services
or version bumps. Changes to builds, installation, update handling or
publishing require separate approval. Official updates come exclusively from
[PashOK7/HallJoy releases](../docs/releases/README.md#official-update-policy).

You are responsible for every line, including AI-generated code. Review it,
test it and be ready to explain it. List the checks you ran, failures and
anything you could not verify. Do not include private logs, secrets, third-party
firmware or copied vendor code in a PR.

## Optional Sign-off

You may include a sign-off line in commits:

`Signed-off-by: Your Name <you@example.com>`

## License Terms for Contributions

By submitting any contribution (pull request, patch, or direct commit), you agree that:

1. Your contribution is licensed under `AGPL-3.0` for the open-source version of HallJoy.
2. You grant the project owner a perpetual, worldwide, non-exclusive, royalty-free right to use, modify, relicense, and distribute your contribution under commercial license terms.

If you do not agree with these terms, do not submit contributions.
