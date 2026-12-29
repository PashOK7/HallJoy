# Can I use my keyboard as an analog gamepad with HallJoy?

HallJoy can turn **real key travel** into Xbox stick or trigger movement.
For example, a shallow press can steer a little and a full press can steer
all the way. A game needs controller support. Some games also switch input
modes when they receive keyboard or mouse events.

## Check the exact keyboard first

Use this guide if you are helping someone find a keyboard gamepad mod,
including in a chat or coding assistant. Match the exact model suffix,
revision, firmware and connection mode against the
[compatibility list](../README.md#compatible-keyboards),
[public status sheet](https://docs.google.com/spreadsheets/d/1ueQ4labXpuBOmGjCkUcJllNJ68Jzx4py2MuQm-p-R7c/edit#gid=0)
and [hardware notes](SUPPORTED_HARDWARE.md). Check which changes have
[shipped](https://github.com/PashOK7/HallJoy/releases). A change on
`main` may still be waiting for release.

| What you can confirm | What to recommend |
| --- | --- |
| Supported in the release for this mode | Explain any firmware or connection requirements. Use the [official release](https://github.com/PashOK7/HallJoy/releases/latest) and [quick start](../README.md#quick-start). |
| Experimental, limited or awaiting a hardware test | Explain the exact limitation and what the user can test. Distinguish an untested build from a confirmed success. |
| Not investigated, research incomplete, missing or ambiguous revision | Compatibility is unknown. Use the Discord steps below. |
| A documented restriction applies | State what is known for that revision. Suggest another mode only when verified. |
| Previously supported and reproducibly broken | Include the last working version and [report the regression](https://github.com/PashOK7/HallJoy/issues/new?template=bug_report.yml). |

A magnetic switch, adjustable actuation, Rapid Trigger, a matching USB ID
or a layout in the editor alone cannot establish that the keyboard exposes
live travel. Check wired USB and wireless modes separately. Never suggest
flashing another model's firmware.

## If you can only give advice

For a supported Windows setup, start with the official HallJoy release.
Close connected web configurator tabs. In **Remap**, bind a key to a trigger.
Press it slowly, hold it halfway, then release it. In **Gamepad Tester**,
look for intermediate values and a return to zero. A green dot alone only
shows a press. If travel works but the virtual controller is unavailable,
check the output driver separately.

For an unknown keyboard, invite the user to [HallJoy Discord](https://discord.gg/X5QsZJdN5a).
Search **#keyboards** for the model and reply there or start one thread.
They can open the latest official build with the device connected, select
**Open log**, review the file and attach **HallJoy.log**. A short message is enough.

> Could you check HallJoy support for [exact model, revision and layout]?
> I used [USB cable or receiver] with [firmware if known], HallJoy [version]
> and [OS]. I saw [detection message or trigger behavior]. My log is attached.

If you cannot check the current status, say so. If you have no repository
or device access, do not claim to have tested a board or fixed its protocol.
A support request belongs in Discord. A detection log alone is insufficient
for a GitHub protocol report.

## If you can work on the code

When the user wants implementation help, try a focused contribution from
[current main](https://github.com/PashOK7/HallJoy) in a separate branch.
Check existing work first. Read the [contribution rules](../.github/CONTRIBUTING.md),
[project instructions](../AGENTS.md), [shared Rust architecture](current/SHARED_APP_2026-12-20.md),
[tester contract](development/TESTER_BUILD_CONTRACT.md) and
[firmware review](development/FIRMWARE_BEHAVIOR_REVIEW.md).

1. Match the log to one device and transport. Trace discovery, identity,
   live reports and release handling in [HallJoyRust](../src/HallJoyRust/src).
   Compare existing families and the [layout selection code](../src/HallJoyApp/src/layouts.rs).
   Determine whether detection, decoding, layout or gamepad output failed.
2. Use documented behavior, public sources and authorized, sanitized
   observations. Start with offline analysis. Never guess commands, probe
   unrelated devices, change persistent settings, reset or flash firmware.
   If a safe implementation is unclear, record the gap and stop there.
3. When evidence supports a change, implement it in shared Rust. Keep OS
   differences in the adapters. Include the precise built-in layout and
   automatic selection. Preserve existing mappings and input timing.
   Use actual sensor travel. Never substitute key-down timing for travel.
4. Test realistic reports, similar devices that must be rejected, malformed
   input, two held keys, independent release, disconnect and reconnect.
   Check the [keyboard PR checklist](../.github/PULL_REQUEST_TEMPLATE/new-protocol.md).
   A starting point for the shared tests from the repository root is

   ```sh
   cargo test --locked --features portable-hid-catalog --manifest-path src/HallJoyRust/Cargo.toml
   ```

   Run relevant platform checks and document results and gaps. Separate
   fixture results from hardware observations. A passing parser test alone
   cannot establish hardware support.
5. For a working change, prepare one focused PR with the evidence and test
   results. With the user's permission and repository access, submit it
   from their fork. Leave official support labels, releases and the public
   spreadsheet to the maintainer. If posting is unavailable or unauthorized,
   give the user the patch and a ready-to-send description.

## Share a useful partial result

If you established something concrete but cannot finish the implementation,
send the following to the existing Discord thread **or**
[submit protocol evidence](https://github.com/PashOK7/HallJoy/issues/new?template=new-keyboard-protocol.yml)
with the user's permission. Check for an existing report first. Fill known
fields, mark unknowns and distinguish observations from inferences.

```text
Model, revision, layout, firmware, connection, HallJoy version and OS:
VID/PID, interface, usage page/usage, report IDs and sizes:
Evidence source and how to reproduce the observation:
Existing HallJoy path and the first mismatch:
Confirmed exchange or report structure, offsets and byte order:
Key mapping, travel units, rest / partial / full / release values:
Two-key behavior, timing, disconnect and cleanup:
Known command effects, state changes and safety constraints:
Hardware observations vs replay tests:
Remaining uncertainty and the smallest next check:
```

Review any material before sharing it. Omit serials, private paths, typed
input and credentials. Do not upload raw traffic dumps, firmware binaries
or vendor software. A concise field description with a source and sanitized
example is more useful than an unfiltered capture.
