"""Boot isolated Linux input and ALSA regression cases without root or USB passthrough."""

from __future__ import annotations

import argparse
import gzip
from pathlib import Path
import subprocess
import tempfile


# Dependency order for the Debian bookworm kernels.
MODULES = (
    "usb-common usbcore hid hid-generic usbhid evdev uinput configfs udc-core "
    "libcomposite usb_f_hid dummy_hcd soundcore snd snd-timer snd-seq-device "
    "snd-seq snd-seq-dummy"
).split()
LIBS = "libc.so.6 libgcc_s.so.1 libm.so.6 libasound.so.2".split()
LOADERS = {"x86_64": "ld-linux-x86-64.so.2", "aarch64": "ld-linux-aarch64.so.1"}
A0 = bytes.fromhex("05 01 09 00 a1 01 15 00 26 ff 00 19 00 29 08 95 40 75 08 81 02 c0")
KEYBOARD = bytes.fromhex(
    "05 01 09 06 a1 01 05 07 19 e0 29 e7 15 00 25 01 75 01 95 08 81 02 "
    "95 01 75 08 81 01 95 06 75 08 15 00 25 65 05 07 19 00 29 65 81 00 c0"
)
# One synthetic event node with keyboard scan codes, mouse buttons and motion.
# This additional interface exercises the Linux relay, independent of the
# CritHit analog format. It is not a descriptor claimed for the retail device.
COMBINED = KEYBOARD[:-1] + bytes.fromhex(
    "05 01 09 01 a1 00 05 09 19 01 29 05 15 00 25 01 75 01 95 05 81 02 "
    "75 03 95 01 81 01 05 01 09 30 09 31 09 38 15 81 25 7f 75 08 95 03 81 06 c0 c0"
)
DEVICES = {
    # A numbered control pair (6) and a different, read-only stream (7).
    "MAD68Dual": [
        KEYBOARD,
        bytes.fromhex("06 87 ff 09 20 a1 01 85 06 15 00 26 ff 00 75 08 95 3f "
                      "09 20 81 02 09 21 91 02 c0"),
        bytes.fromhex("06 88 ff 09 21 a1 01 85 07 15 00 26 ff 00 75 08 95 02 "
                      "09 21 81 02 c0"),
    ],
    # FF60:0061, interrupt IN and OUT including report ID 9.
    "HERO84": [
        KEYBOARD,
        bytes.fromhex("06 60 ff 09 61 a1 01 85 09 15 00 26 ff 00 75 08 95 3f "
                      "09 62 81 02 09 63 91 02 c0"),
    ],
    # Two independent event sources on an intentionally unreviewed revision.
    "MAD68ProR": [KEYBOARD, A0[:-1] + bytes.fromhex("09 00 95 40 75 08 91 02 c0")],
    "K4": [
        KEYBOARD,
        bytes.fromhex("06 60 ff 09 61 a1 01 09 62 15 00 26 ff 00 95 20 75 08 81 02 "
                      "09 63 15 00 26 ff 00 95 20 75 08 91 02 c0"),
    ],
    # Synthetic PID. Only the feature and info replies qualify the test stream.
    "Rapid": [
        KEYBOARD,
        bytes.fromhex("06 00 ff 09 01 a1 01 85 11 15 00 26 ff 00 75 08 95 13 "
                      "09 01 81 02 09 02 91 02 c0"),
    ],
    "CritHit": [
        bytes.fromhex("06 93 ff 09 01 a1 01 09 01 15 00 26 ff 00 95 40 75 08 81 02 c0"),
        A0,
        COMBINED,
    ],
    "NuPhy": [
        bytes.fromhex("05 01 09 05 a1 01 05 09 19 01 29 08 15 00 25 01 75 01 95 08 81 02 c0"),
        KEYBOARD,
        A0,
    ],
}


def archive(args, path: Path, model: str) -> None:
    with gzip.open(path, "xb", compresslevel=1) as stream:
        index = 0

        def add(name: str, data: bytes = b"", mode=0o100755):
            nonlocal index
            index += 1
            key = name.encode("ascii") + b"\x00"
            fields = (index, mode, 0, 0, 1, 0, len(data), 0, 0, 0, 0, len(key), 0)
            header = "070701" + "".join(f"{n:08x}" for n in fields)
            stream.write(header.encode("ascii") + key)
            stream.write(b"\0" * (-stream.tell() % 4))
            stream.write(data)
            stream.write(b"\0" * (-stream.tell() % 4))

        # Some kernels default the initial RAM disk root to 0777. Use
        # normal system directory permissions on the guest root as well.
        for folder in ". bin etc lib dev sys proc tmp qa qa/glibc".split():
            add(folder, mode=0o40755)
        init = Path(__file__).with_name("linux_device_guest.sh").read_text(encoding="utf-8")
        add("init", init.encode("utf-8"))
        add("bin/busybox", args.busybox.read_bytes())
        if args.musl:
            add(f"lib/ld-musl-{args.arch}.so.1", args.musl.read_bytes())
        add("etc/passwd", b"root:x:0:0::/:/bin/sh\nnobody:x:65534:65534::/tmp:/bin/sh\n")
        add("etc/group", b"root:x:0:\nnobody:x:65534:\n")
        add("qa/halljoy-fixture", model.encode("ascii"))
        if args.udev_tools and model == "K4":
            # Optional guest-only copy of udevadm and its matching loader dependencies.
            # Nothing here executes the supplied binaries on the host.
            add("qa/udevadm", (args.udev_tools / "udevadm").read_bytes())
            if args.access_helper:
                add("qa/halljoy-access", args.access_helper.read_bytes())
            for lib in sorted(args.udev_tools.glob("lib*.so*")):
                if lib.name in LIBS or not lib.is_file():
                    continue
                add("qa/glibc/" + lib.name, lib.read_bytes())
        if args.android_usb:
            add("qa/android-usb", b"1")
        if args.suspend_cycle:
            add("qa/suspend-cycle", b"1")
        if args.input_timing:
            add("qa/input-timing", b"1")
        add("qa/alsa.conf", b"seq.default { type hw }\n")
        add("qa/halljoy-linux", args.app.read_bytes())
        add("qa/suite", args.suite.read_bytes())
        for name in [LOADERS[args.arch], *LIBS]:
            add("qa/glibc/" + name, (args.libs / name).read_bytes())
        drivers = {p.stem: p for p in args.modules.rglob("*.ko") if p.stem in MODULES}
        # Built-ins are kernel-specific. Do not silently skip a missing module.
        listing = args.modules / "modules.builtin"
        builtins = {Path(line).stem for line in listing.read_text().splitlines()} if listing.is_file() else set()
        for i, name in enumerate(MODULES):
            if name in builtins:
                continue
            if name not in drivers:
                raise FileNotFoundError(f"{name}.ko missing in {args.modules}")
            add(f"qa/{i:02}-{name}.ko", drivers[name].read_bytes())
        for n, descriptor in enumerate(DEVICES[model]):
            add(f"qa/desc{n}", descriptor)
        add("TRAILER!!!", mode=0)
        stream.write(b"\0" * (-stream.tell() % 512))


def launch(args, path, model):
    command = [args.qemu or f"qemu-system-{args.arch}"]
    console = "ttyS0"
    if args.arch == "aarch64":
        command.extend(["-machine", "virt"])
        console = "ttyAMA0"
    if args.firmware_dir:
        command.extend(["-L", args.firmware_dir])
    command.extend([
        "-accel", "tcg", "-cpu", "max", "-smp", "2", "-m", "768M",
        "-nodefaults", "-no-reboot", "-display", "none", "-monitor", "none",
        "-nic", "none", "-serial", "stdio", "-kernel", args.kernel, "-initrd", path,
        "-append", f"console={console} quiet panic=-1 halljoy-dummy",
    ])
    try:
        proc = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                              stderr=subprocess.STDOUT, timeout=120)
    except subprocess.TimeoutExpired as exc:
        print((exc.stdout or b"")[-4096:].decode("utf-8", "replace"))
        raise
    output = proc.stdout.decode("utf-8", "replace").replace("\r", "")
    print(output, flush=True)
    expected = 2 if model == "CritHit" else 1
    markers = [f"DEVICE_CHECK=PASS {model}"]
    if model == "MAD68Dual":
        markers.append("GUEST_TYPING_RECOVERY=PASS orderly=1 killed=1")
    if model == "HERO84":
        markers.append("GUEST_HERO_LOG_CHECK=PASS")
    if model == "CritHit":
        markers.extend(("GUEST_PAD_LOG_CHECK=PASS", "ALSA_LOG_CHECK=PASS"))
    if args.suspend_cycle:
        markers.append("GUEST_SLEEP_CHECK=PASS")
    if args.input_timing:
        markers.append("GUEST_TIMING_CHECK=PASS")
    if model == "K4":
        if not args.android_usb:
            markers.append("ACCESS_RECOVERY_CHECK=grants")
        if args.udev_tools:
            markers.append("UDEV_RULE_CHECK=PASS")
        if args.access_helper:
            markers.append("ACCESS_HELPER_CHECK=PASS")
    if (proc.returncode or not all(mark in output.splitlines() for mark in markers)
            or output.count("test result: ok. 1 passed") != expected):
        raise SystemExit(f"{model} kernel tests did not complete successfully")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--arch", choices=LOADERS, default="x86_64", help="guest CPU architecture")
    parser.add_argument("--qemu", help="override qemu-system-<arch>")
    parser.add_argument("--firmware-dir", type=Path, help="QEMU firmware lookup directory")
    parser.add_argument("--kernel", required=True, type=Path, help="Debian vmlinuz on x86-64 or Image on AArch64")
    parser.add_argument("--modules", required=True, type=Path, help="matching tree of uncompressed .ko files")
    parser.add_argument("--busybox", type=Path, default=Path("/bin/busybox"))
    parser.add_argument("--musl", type=Path, help="loader if using an Alpine dynamic BusyBox")
    parser.add_argument("--libs", type=Path, help="directory with the guest glibc loader and libraries")
    parser.add_argument("--app", type=Path, required=True, help="halljoy-linux executable")
    parser.add_argument("--suite", type=Path, required=True, help="cargo test --no-run executable")
    parser.add_argument("--model", choices=DEVICES, help="limit to one synthetic device")
    parser.add_argument("--udev-tools", type=Path,
                        help="optional directory containing udevadm and shared libraries for the K4 guest")
    parser.add_argument("--access-helper", type=Path,
                        help="exercise the packaged helper against the disposable K4 guest and systemd udevadm")
    parser.add_argument("--android-usb", action="store_true",
                        help="run the Android native transport test on the K4 fixture")
    parser.add_argument("--suspend-cycle", action="store_true",
                        help="exercise guest-only suspend-to-RAM with a CMOS wake alarm and the CritHit fixture")
    parser.add_argument("--input-timing", action="store_true",
                        help="report guest-side HID to evdev timing and verify a burst of 128 transitions")
    args = parser.parse_args()
    if args.access_helper and (not args.udev_tools or args.model not in (None, "K4")
                               or args.android_usb or args.suspend_cycle or args.input_timing):
        parser.error("--access-helper needs --udev-tools and the Linux K4 fixture")
    if args.input_timing:
        if args.model not in (None, "CritHit") or args.android_usb:
            parser.error("--input-timing needs the CritHit guest")
        args.model = "CritHit"
    if args.suspend_cycle:
        if args.arch != "x86_64" or args.model not in (None, "CritHit") or args.android_usb:
            parser.error("--suspend-cycle needs the x86-64 CritHit guest")
        args.model = "CritHit"
    if args.libs is None:
        args.libs = Path(f"/usr/lib/{args.arch}-linux-gnu")
    if args.udev_tools and args.model not in (None, "K4"):
        parser.error("--udev-tools requires the K4 fixture")
    if args.android_usb:
        if args.model not in (None, "K4"):
            parser.error("--android-usb requires the K4 fixture")
        args.model = "K4"
    with tempfile.TemporaryDirectory(prefix="halljoy-guest-") as directory:
        for model in [args.model] if args.model else DEVICES:
            path = Path(directory) / (model + ".cpio.gz")
            archive(args, path, model)
            launch(args, path, model)


if __name__ == "__main__":
    main()
