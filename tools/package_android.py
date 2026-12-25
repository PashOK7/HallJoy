"""Assemble the Android preview from the two Rust cdylibs using SDK 35.

The only Java inputs are the NativeActivity and Android framework callbacks.
Run the compiler and Android SDK tools through the common build budget.
The default preview certificate is temporary. For repeat installs supply a
dedicated keystore and pass its password only through the environment.
"""
import argparse
import os
from pathlib import Path
import re
import secrets
import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile

if __package__:
    from .check_shared_app import sources as shared_sources
    from .rust_notices import for_package
    from .package_common import ROOT, icon_png, project_version, publish
else:
    from check_shared_app import sources as shared_sources
    from rust_notices import for_package
    from package_common import ROOT, icon_png, project_version, publish

APP = ROOT / "src/HallJoyAndroid"
OUTPUT = ROOT / "build/obj/HallJoyAndroid"
ABIS = {"arm64-v8a": ("aarch64", 183), "x86_64": ("x86_64", 62)}
LIBRARIES = {abi: f"lib/{abi}/libhalljoy.so" for abi in ABIS}
JAVA_CLASSES = ("HallJoyActivity", "HallJoyActivity$PortRequest",
                "HallJoyActivity$DocumentRequest", "HallJoyMidiService", "HallJoyIme")
APP_ID = "org.halljoy.android"
PASSWORD = "HALLJOY_ANDROID_KEYSTORE_PASSWORD"
PAGE = 16 * 1024


def version_code(version):
    if not re.fullmatch(r"[0-9]{1,2}(?:\.[0-9]{1,2}){2}\.[0-9]{1,3}", version):
        raise ValueError("Invalid version or Android version code overflow")
    major, minor, patch, build = map(int, version.split("."))
    code = ((major * 100 + minor) * 100 + patch) * 1000 + build
    if not code:
        raise ValueError("Empty version code")
    return code


def check_native(blob, abi, version, *, checks=False):
    """Check ABI, dynamic exports and 16 KiB PT_LOAD alignment before signing."""
    if len(blob) < 64 or blob[:7] != b"\x7fELF\x02\x01\x01":
        raise ValueError(f"{abi}: missing 64-bit little-endian ELF header")
    (_, kind, machine, rev, _, ph, sh, _, header, psz, nph, ssz,
     nsh, _) = struct.unpack_from("<16sHHIQQQIHHHHHH", blob)
    if (kind, machine, rev, header) != (3, ABIS[abi][1], 1, 64):
        raise ValueError(f"{abi}: wrong ABI or executable type")
    if psz != 56 or nph == 0 or ph < 64 or ph + psz * nph > len(blob):
        raise ValueError(f"{abi}: invalid program table")
    executable = False
    for i in range(nph):
        typ, flags, offset, addr, _, size, memory, align = struct.unpack_from(
            "<IIQQQQQQ", blob, ph + i * psz
        )
        if typ == 1:
            if size > memory or offset + size > len(blob) or (flags & 3) == 3:
                raise ValueError(f"{abi}: invalid load segment")
            if align < PAGE or align & (align - 1) or (addr - offset) % align:
                raise ValueError(f"{abi}: 16 KiB pages unsupported")
            executable |= bool(flags & 1 and size)
    if not executable or version.encode("ascii") not in blob:
        raise ValueError(f"{abi}: missing code or stale HallJoy version")
    if ssz != 64 or sh < 64 or sh + ssz * nsh > len(blob):
        raise ValueError(f"{abi}: invalid section table")
    sections = [struct.unpack_from("<IIQQQQIIQQ", blob, sh + i * ssz)
                for i in range(nsh)]
    exported = set()
    for _, typ, _, _, offset, size, link, _, _, step in sections:
        if typ != 11:  # SHT_DYNSYM
            continue
        if step != 24 or size % step or offset + size > len(blob) or link >= nsh:
            raise ValueError(f"{abi}: invalid dynamic symbol table")
        strings = sections[link]
        start, length = strings[4:6]
        if strings[1] != 3 or start + length > len(blob):
            raise ValueError(f"{abi}: invalid dynamic string table")
        for pos in range(offset, offset + size, step):
            name, info, other, section = struct.unpack_from("<IBBH", blob, pos)
            if info >> 4 not in (1, 2) or info & 15 != 2 or other & 3 or not 0 < section < nsh:
                continue
            end = blob.find(b"\0", start + name, start + length)
            if end != -1:
                exported.add(blob[start + name:end])
    app = {b"ANativeActivity_onCreate", b"android_main"}
    probe = b"Java_org_halljoy_tests_HallJoyChecks_checkTransfer"
    if checks:
        if probe not in exported or app.intersection(exported):
            raise ValueError(f"{abi}: unexpected native test library")
    elif not app <= exported or probe in exported:
        raise ValueError(f"{abi}: missing NativeActivity entry point or mixed test symbols")


def verify_apk(apk, libraries, notices):
    with zipfile.ZipFile(apk) as z, apk.open("rb") as stream:
        names = z.namelist()
        if len(set(names)) != len(names) or z.testzip() is not None:
            raise ValueError("Corrupt or ambiguous APK")
        if set(n for n in names if n.startswith("lib/")) != set(LIBRARIES.values()):
            raise ValueError("Unexpected or missing native library")
        if not {"AndroidManifest.xml", "resources.arsc", "classes.dex"} <= set(names):
            raise ValueError("Missing APK metadata")
        dex = z.read("classes.dex")
        if b"Lorg/halljoy/tests/" in dex:
            raise ValueError("Instrumentation code in application APK")
        if not dex.startswith(b"dex\n") or any(
            f"Lorg/halljoy/android/{name};".encode() not in dex for name in JAVA_CLASSES
        ):
            raise ValueError("Android service or activity missing")
        if z.read("assets/THIRD_PARTY_NOTICES.md") != notices:
            raise ValueError("Unexpected dependency notices")
        for abi, name in LIBRARIES.items():
            entry = z.getinfo(name)
            stream.seek(entry.header_offset)
            header = stream.read(30)
            n, extra = struct.unpack_from("<HH", header, 26)
            if entry.compress_type != zipfile.ZIP_STORED or (entry.header_offset + 30 + n + extra) % PAGE:
                raise ValueError(f"{abi}: library is not directly loadable")
            if z.read(name) != libraries[abi]:
                raise ValueError(f"{abi}: packaged library changed")


def notices_file(extra):
    appendix = extra.read_bytes()
    if not appendix.startswith(b"# HallJoy Rust dependencies on Android\n"):
        raise ValueError("Supply the Android license appendix for this build")
    return b"\n\n".join([(ROOT / "LICENSE").read_bytes(),
                         (ROOT / "THIRD_PARTY_NOTICES.md").read_bytes(), appendix])


def ndk_host():
    if os.name == "nt":
        return "windows-x86_64"
    if sys.platform == "darwin":
        return "darwin-x86_64"
    if sys.platform.startswith("linux"):
        return "linux-x86_64"
    raise ValueError(f"No supported NDK host for {sys.platform}")


def build_environment(target_dir):
    env = os.environ.copy()
    # Do not expose a signing password to build scripts in the dependency graph.
    env.pop(PASSWORD, None)
    env["CARGO_TARGET_DIR"] = str(target_dir)
    env["CARGO_BUILD_JOBS"] = "2"
    env["RAYON_NUM_THREADS"] = "1"
    env["RUST_TEST_THREADS"] = "1"
    return env


def native_environment(target_dir, toolchain, arch, sysroot=None):
    if arch not in {abi[0] for abi in ABIS.values()}:
        raise ValueError("Unexpected Android architecture")
    triple = arch + "-linux-android"
    key = triple.replace("-", "_")
    compiler = toolchain / ("clang.exe" if os.name == "nt" else "clang")
    c_driver = toolchain / (triple + "28-clang" + (".cmd" if os.name == "nt" else ""))
    ar = toolchain / ("llvm-ar.exe" if os.name == "nt" else "llvm-ar")
    for path in (compiler, c_driver, ar):
        if not path.is_file():
            raise ValueError(f"Android NDK tool missing: {path.name}")
    env = build_environment(target_dir)
    env["CARGO_TARGET_" + key.upper() + "_LINKER"] = str(compiler)
    env["CC_" + key] = str(c_driver)
    env["AR_" + key] = str(ar)
    flags = ["-Clink-arg=-Wl,-z,max-page-size=16384",
             "-Clink-arg=-Wl,-z,common-page-size=16384",
             "-Clink-arg=--target=" + triple + "28"]
    if sysroot is not None:
        std = sysroot / "lib/rustlib" / triple / "lib"
        if not any(std.glob("libcore-*.rlib")):
            raise ValueError(f"Missing Rust standard library for {triple}")
        flags.insert(0, "--sysroot=" + sysroot.as_posix())
    # Cargo's encoded form preserves paths with spaces. --target limits
    # these linker flags to Android objects, including on Windows hosts.
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    return env


def build(args):
    toolchain = (args.ndk or args.sdk / "ndk/27.2.12479018") / "toolchains/llvm/prebuilt"
    toolchain = toolchain / ndk_host() / "bin"
    cargo = ["--locked", "--offline", "--manifest-path", str(APP / "Cargo.toml")]
    configs = {arch: native_environment(args.target_dir, toolchain, arch, args.rust_sysroot)
               for arch, _ in ABIS.values()}
    subprocess.run(["cargo", "test", *cargo, "--test", "foreground", "--", "--test-threads", "1"],
                   env=build_environment(args.target_dir), cwd=ROOT, check=True)
    targets = ["--lib"]
    if args.checks_apk is not None:
        targets += ["--example", "halljoy_checks"]
    for arch, env in configs.items():
        subprocess.run(["cargo", "build", *cargo, "--target", arch + "-linux-android", "--release", *targets],
                       env=env, cwd=ROOT, check=True)
        depfile = args.target_dir / (arch + "-linux-android") / "release/libhalljoy.d"
        checked = shared_sources(depfile, "android")
        print(f"SHARED_RUST_SOURCES=PASS android={arch} first_party_files={len(checked)}")


def assemble(args, folder):
    version = project_version()
    code = version_code(version)
    notices = notices_file(args.notices)
    libraries = {}
    for abi, (arch, _) in ABIS.items():
        path = args.target_dir / (arch + "-linux-android") / "release/libhalljoy.so"
        blob = path.read_bytes()
        check_native(blob, abi, version)
        libraries[abi] = blob

    exe = ".exe" if os.name == "nt" else ""
    tools = args.sdk / "build-tools/35.0.0"
    android = args.sdk / "platforms/android-35/android.jar"
    jdk = args.java_home / "bin"
    java = jdk / ("java" + exe)
    aapt = tools / ("aapt2" + exe)
    align = tools / ("zipalign" + exe)
    signer = [java, "-jar", tools / "lib/apksigner.jar"]

    def run(*cmd, password=None):
        env = os.environ.copy()
        env.pop(PASSWORD, None)
        if password is not None:
            env[PASSWORD] = password
        result = subprocess.run(cmd, env=env, cwd=folder, stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                check=False, timeout=180)
        text = result.stdout.decode("utf-8", "replace")
        if result.returncode:
            raise RuntimeError(f"{Path(cmd[0]).name} failed\n{text[-1800:]}")
        return text

    sources = sorted((APP / "java").rglob("*.java"))
    for name in ("classes", "dex", "assets"):
        (folder / name).mkdir()
    shutil.copytree(APP / "res", folder / "res")
    drawable = folder / "res/drawable-nodpi"
    drawable.mkdir(exist_ok=True)
    with (drawable / "halljoy.png").open("xb") as f:
        f.write(icon_png())
    with (folder / "assets/THIRD_PARTY_NOTICES.md").open("xb") as f:
        f.write(notices)
    run(aapt, "compile", "--dir", "res", "-o", "resources.zip")
    run(aapt, "link", "-I", android, "--manifest", APP / "AndroidManifest.xml",
        "--version-code", str(code), "--version-name", version,
        "-A", "assets", "-o", "resources.apk", "resources.zip")
    run(jdk / ("javac" + exe), "-encoding", "UTF-8", "-source", "8", "-target", "8",
        "-g:none", "-proc:none", "-bootclasspath", android, "-d", "classes", *sources)
    classes = sorted((folder / "classes").rglob("*.class"))
    run(java, "-cp", tools / "lib/d8.jar", "com.android.tools.r8.D8", "--release",
        "--min-api", "28", "--lib", android, "--output", "dex", *classes)
    if len(list((folder / "dex").glob("*.dex"))) != 1:
        raise ValueError("Expected one DEX file")
    with zipfile.ZipFile(folder / "resources.apk") as source, \
            zipfile.ZipFile(folder / "input.apk", "x") as z:
        for i in source.infolist():
            z.writestr(i, source.read(i))
        z.writestr("classes.dex", (folder / "dex/classes.dex").read_bytes(), zipfile.ZIP_DEFLATED)
        for abi, name in LIBRARIES.items():
            z.writestr(name, libraries[abi], zipfile.ZIP_STORED)
    run(align, "-P", "16", "4", "input.apk", "aligned.apk")
    password = os.environ.get(PASSWORD)
    key = args.keystore
    if args.preview:
        password = secrets.token_hex(24)
        key = folder / "temporary.p12"
        run(jdk / ("keytool" + exe), "-genkeypair", "-keystore", key, "-storetype", "PKCS12",
            "-storepass:env", PASSWORD, "-keyalg", "RSA", "-keysize", "3072",
            "-alias", "halljoy-preview", "-dname", "CN=HallJoy local preview",
            "-validity", "10000", "-noprompt", password=password)
    if not password or not key or not key.is_file():
        raise ValueError(f"Supply a preview keystore and {PASSWORD} or use --preview")
    run(*signer, "sign", "--ks", key, "--ks-pass", "env:" + PASSWORD,
        "--v1-signing-enabled", "false", "--v2-signing-enabled", "true",
        "--v3-signing-enabled", "true", "--v4-signing-enabled", "false",
        "--out", "HallJoy.apk", "aligned.apk", password=password)
    apk = folder / "HallJoy.apk"
    run(*signer, "verify", "--verbose", "--min-sdk-version", "28", apk)
    run(align, "-c", "-P", "16", "4", apk)
    metadata = run(aapt, "dump", "badging", apk)
    expected = [f"name='{APP_ID}'", f"versionCode='{code}'", f"versionName='{version}'",
                "minSdkVersion:'28'", "targetSdkVersion:'35'",
                "launchable-activity: name='org.halljoy.android.HallJoyActivity'"]
    if any(v not in metadata for v in expected):
        raise ValueError("Unexpected manifest\n" + metadata[:1200])
    verify_apk(apk, libraries, notices)
    if getattr(args, "checks_apk", None) is not None:
        if not args.preview:
            raise ValueError("Android checks require a disposable preview key")
        # A separate, non-launchable instrumentation APK. Compile against
        # the app classes but never include one APK's code in the other.
        checks = APP / "tests" / "instrumentation"
        (folder / "test-classes").mkdir()
        (folder / "test-dex").mkdir()
        run(aapt, "link", "-I", android, "--manifest", checks / "AndroidManifest.xml",
            "--version-code", str(code), "--version-name", version, "-o", "test-resources.apk")
        # Android's boot class stubs omit LambdaMetafactory.metafactory.
        # Let javac emit Java 8 bytecode and let D8 lower the test lambdas.
        run(jdk / ("javac" + exe), "-encoding", "UTF-8", "--release", "8",
            "-g:lines,source", "-proc:none", "-classpath", os.pathsep.join((str(android), "classes")),
            "-d", "test-classes", checks / "HallJoyChecks.java")
        classes = sorted((folder / "test-classes").rglob("*.class"))
        run(java, "-cp", tools / "lib/d8.jar", "com.android.tools.r8.D8", "--release",
            "--min-api", "28", "--lib", android, "--classpath", "classes", "--output", "test-dex",
            *classes)
        with zipfile.ZipFile(folder / "test-resources.apk") as source, \
                zipfile.ZipFile(folder / "test-input.apk", "x") as z:
            for i in source.infolist():
                z.writestr(i, source.read(i))
            z.writestr("classes.dex", (folder / "test-dex/classes.dex").read_bytes(), zipfile.ZIP_DEFLATED)
            for abi, (arch, _) in ABIS.items():
                path = args.target_dir / (arch + "-linux-android") / "release/examples/libhalljoy_checks.so"
                blob = path.read_bytes()
                check_native(blob, abi, version, checks=True)
                z.writestr(f"lib/{abi}/libhalljoy_checks.so", blob, zipfile.ZIP_STORED)
        run(align, "-P", "16", "4", "test-input.apk", "test-aligned.apk")
        run(*signer, "sign", "--ks", key, "--ks-pass", "env:" + PASSWORD,
            "--v1-signing-enabled", "false", "--v4-signing-enabled", "false",
            "--out", "checks.apk", "test-aligned.apk", password=password)
        checks_file = folder / "checks.apk"
        run(*signer, "verify", "--min-sdk-version", "28", checks_file)
        run(align, "-c", "-P", "16", "4", checks_file)
        if "name='org.halljoy.tests'" not in run(aapt, "dump", "badging", checks_file):
            raise ValueError("Unexpected test APK identity")
        print("ANDROID_INSTRUMENTATION_PACKAGE_CHECK=PASS")
    print(f"ANDROID_PACKAGE_CHECK=PASS version={version} arm64+x86_64 page=16KiB")


def cli():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--target-dir", type=Path, default=OUTPUT)
    p.add_argument("--build", action="store_true", help="Run the input tests and build both Rust libraries first")
    p.add_argument("--ndk", type=Path, default=os.environ.get("ANDROID_NDK_HOME"))
    p.add_argument("--rust-sysroot", type=Path, help="Optional isolated Rust standard libraries for both targets")
    p.add_argument("--sdk", type=Path, default=os.environ.get("ANDROID_SDK_ROOT") or os.environ.get("ANDROID_HOME"))
    p.add_argument("--java-home", type=Path, default=os.environ.get("JAVA_HOME"))
    p.add_argument("--notices", type=Path, help="Reuse a reviewed Android Rust notice file")
    p.add_argument("--output", type=Path, default=ROOT / "build/packages/HallJoy-Android.apk")
    p.add_argument("--checks-apk", type=Path, help="Build separate emulator checks signed with the same preview key")
    identity = p.add_mutually_exclusive_group(required=True)
    identity.add_argument("--preview", action="store_true", help="Use a one-time local preview key")
    identity.add_argument("--keystore", type=Path, help="Reuse a single-key store with password from " + PASSWORD)
    args = p.parse_args()
    if args.rust_sysroot is not None and not args.build:
        p.error("--rust-sysroot is only used together with --build")
    if not args.sdk or not args.java_home:
        p.error("Set JAVA_HOME and ANDROID_SDK_ROOT")
    args.sdk = args.sdk.resolve(strict=True)
    args.java_home = args.java_home.resolve(strict=True)
    if args.keystore:
        args.keystore = args.keystore.resolve(strict=True)
    if args.checks_apk is not None:
        if not args.preview or args.checks_apk.suffix.lower() != ".apk":
            p.error("--checks-apk needs --preview and a separate .apk path")
        if args.checks_apk.resolve() == args.output.resolve():
            p.error("Choose different output paths for the app and emulator checks")
    if args.output.suffix.lower() != ".apk":
        p.error("Output must be an APK")
    if os.name == "nt" and not os.environ.get("HALLJOY_BUILD_CPU_JOB"):
        cmd = [sys.executable, "-B", str(ROOT / "tools/build_cpu_budget.py"),
               "--run", sys.executable, "-B", str(Path(__file__)), *sys.argv[1:]]
        return subprocess.run(cmd, check=False).returncode
    args.target_dir = args.target_dir.resolve()
    args.target_dir.mkdir(parents=True, exist_ok=True)
    os.environ.setdefault("JAVA_TOOL_OPTIONS", "-Xmx512m -XX:ActiveProcessorCount=2")
    if args.build:
        if args.ndk is not None:
            args.ndk = args.ndk.resolve(strict=True)
        if args.rust_sysroot is not None:
            args.rust_sysroot = args.rust_sysroot.resolve(strict=True)
        build(args)
    with tempfile.TemporaryDirectory(prefix="pack-", dir=args.target_dir.resolve()) as temp:
        folder = Path(temp)
        with for_package("Android", args.notices) as appendix:
            args.notices = appendix
            assemble(args, folder)
        if args.checks_apk is not None:
            publish(args.checks_apk, (folder / "checks.apk").read_bytes())
        publish(args.output, (folder / "HallJoy.apk").read_bytes())
    return 0


if __name__ == "__main__":
    sys.exit(cli())
