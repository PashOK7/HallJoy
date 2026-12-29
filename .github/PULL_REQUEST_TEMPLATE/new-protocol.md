## Keyboard support checklist

Use this alongside the [general PR template](../pull_request_template.md).
Copy the relevant sections into your PR. Explain any item that does not apply.

### Device and evidence

- Exact model, revision, firmware, USB or receiver mode, and ANSI/ISO/JIS variant
- VID/PID, HID interface, usage page, usage, report IDs and sizes
- Evidence source and the reply that distinguishes this model from similar devices
- How to decode positions and travel, including units, bounds and releases

### Implementation and safety

- [ ] Verified the correct interface before sending commands. Shared IDs are handled.
- [ ] Documented command effects, cleanup, timeouts and any required recovery.
- [ ] Used the shared Rust path with no simulated travel or per-model UI workarounds.
- [ ] Included the exact built-in layout and tested automatic selection and remaps.
- [ ] Covered malformed, truncated and unrelated reports and the normal input path.
- [ ] Verified release, disconnect, reconnect and simultaneous key behavior.
- [ ] Kept file I/O and avoidable work out of the input loop.

### Results

List checks and builds, with results. Separate real hardware observations
from replay or synthetic tests. Include known limitations, any untested modes,
and evidence that existing devices on the same route still work. Follow the
[tester contract](https://github.com/PashOK7/HallJoy/blob/main/docs/development/TESTER_BUILD_CONTRACT.md).
