import json
import hashlib
from pathlib import Path
import re
import sys
import xml.etree.ElementTree as ET

repo = Path(__file__).resolve().parents[3]
lock_path = repo / "tools" / "dependency-lock.json"
lock = json.loads(lock_path.read_text(encoding="utf-8"))
workflow = (repo / ".github" / "workflows" / "native-backend-checks.yml").read_text(encoding="utf-8")
from windows_build_contract import desktop_pipeline
build = desktop_pipeline()
plugin_build = (repo / "third_party" / "UniversalAnalogPluginFixed" / "tools" /
                "build_fixed_plugin.ps1").read_text(encoding="utf-8-sig")
guidance_policy = (repo / "src" / "HallJoyProject" / "HallJoy" /
                   "dependency_guidance_policy.h").read_text(encoding="utf-8-sig")
notices = (repo / "THIRD_PARTY_NOTICES.md").read_text(encoding="utf-8-sig")
vigem = lock["binaryInputs"]["vigemClient"]
vigem_bytes = (repo / vigem["path"]).read_bytes()
vigem_provenance = json.loads((repo / "src/HallJoyProject/third_party/ViGEmClient/PROVENANCE.json").read_text(encoding="utf-8"))
vigem_props = repo / "tools/vigem_client_embedded_debug.props"
vigem_props_tree = ET.fromstring(vigem_props.read_bytes())


def full_sha(value: str) -> bool:
    return re.fullmatch(r"[0-9a-f]{40}", value) is not None

overlay_root=repo/'third_party/UniversalAnalogPluginFixed/overlay/Soup/soup'
overlay_files=lock['sources']['soup']['patchedOverlayFiles']
overlay_integrity=(set(overlay_files)=={p.name for p in overlay_root.iterdir() if p.is_file()} and
    all(hashlib.sha256((overlay_root/name).read_text(encoding='utf-8-sig').encode('utf-8')).hexdigest().upper()==digest
        for name,digest in overlay_files.items()))


# Match each checked-in job to its own pinned runner, including the Linux port.
jobs = re.split(r"^  ([\w-]+):\n", workflow.split("\njobs:\n", 1)[1], flags=re.MULTILINE)
job_runners = {
    job: re.findall(r"^    runs-on: (.+?)\s*$", body, re.MULTILINE)
    for job, body in zip(jobs[1::2], jobs[2::2])
}
expected_runners = {
    "checks": [lock["toolchains"]["windowsRunner"]],
    "linux-native": ["${{ matrix.runner }}"],
    "windows-release": [lock["toolchains"]["windowsRunner"]],
}
# Match the entire checked-in include list. Extra matrix rows, expressions
# or an architecture assigned to the wrong host must fail the audit.
linux = dict(zip(jobs[1::2], jobs[2::2])).get("linux-native", "")
matrix = linux.partition("      matrix:\n")[2].partition("    runs-on:")[0]
expected_matrix = [
    "        include:",
    "          - runner: " + lock["toolchains"]["linuxRunner"],
    "            arch: x86_64",
    "            deb_arch: amd64",
    "          - runner: " + lock["toolchains"]["linuxArmRunner"],
    "            arch: aarch64",
    "            deb_arch: arm64",
]

checks = {
    "lock schema is explicit": lock.get("schemaVersion") == 1,
    "Sun and Soup use immutable commits": all(
        full_sha(lock["sources"][name]["commit"]) for name in ("sun", "soup")
    ),
    "Soup overlay has locked per-file integrity":
        overlay_integrity and
        all(re.fullmatch(r"[0-9A-F]{64}", value) for value in
            lock["sources"]["soup"]["patchedOverlayFiles"].values()) and
        "SoupOverlayFiles" in plugin_build and "Get-NormalizedTextSha256" in plugin_build,
    "GitHub Actions use immutable commits": all(
        full_sha(action["commit"]) for action in lock["githubActions"].values()
    ),
    "embedded ViGEm runtime dependency is immutable and matches production":
        lock["runtimeDependencies"]["vigemBus"] == {
            "version": "1.22.0",
            "releasePage": "https://github.com/nefarius/ViGEmBus/releases/tag/v1.22.0",
            "installerUrl": "https://github.com/nefarius/ViGEmBus/releases/download/v1.22.0/ViGEmBus_1.22.0_x64_x86_arm64.exe",
            "installerPath": "src/HallJoyProject/third_party/ViGEmBus/ViGEmBus_1.22.0_x64_x86_arm64.exe",
            "installerSize": 6278576,
            "installerSha256": "89220A7865076B342892F98865F3499FB7C4CFD673159E89D352C360FD014C6A",
            "installationPolicy": "embedded-pinned-one-click",
        } and
        'kPinnedVigemVersion[] = L"1.22.0"' in guidance_policy and
        'L"https://github.com/nefarius/ViGEmBus/releases/tag/v1.22.0"' in guidance_policy and
        "89220A7865076B342892F98865F3499FB7C4CFD673159E89D352C360FD014C6A" in guidance_policy and
        "6278576u" in guidance_policy,
    "workflow uses fixed runner labels":
        workflow.count("runs-on:") == len(expected_runners) == len(jobs[1::2])
        and job_runners == expected_runners and linux.count("      matrix:") == 1
        and matrix.splitlines() == expected_matrix,
    "workflow uses every locked action SHA": all(
        f'{action["name"]}@{action["commit"]}' in workflow
        for action in lock["githubActions"].values()
    ),
    "official build consumes dependency lock":
        "dependency-lock.json" in build and "binaryInputs.vigemClient" in build and
        "runtimeDependencies.vigemBus" in build and
        "Copy-Item -LiteralPath $dependencyLockPath -Destination $releaseDir" in build,
    "pinned MIT notices ship with HallJoy.exe":
        all(lock["sources"][name]["commit"] in notices for name in ("sun", "soup")) and
        "Copyright (c) 2021-2026 Calamity, Inc." in notices and
        "Copyright (c) 2022-2025 Calamity, Inc." in notices and
        "BSD 3-Clause License" in notices and
        "Copyright (c) 2016-2020, Nefarius Software Solutions e.U." in notices and
        "Copy-Item -LiteralPath $thirdPartyNoticesPath -Destination $releaseDir" in build,
    "plugin bootstrap consumes locked source commits":
        "dependency-lock.json" in plugin_build and
        "sources.sun" in plugin_build and "sources.soup" in plugin_build,
    "official build requires portable compiler tests":
        "run_native_backend_checks.py" in build and "--require-compiler" in build,
    "ViGEm static library and embedded debug provenance match the lock":
        len(vigem_bytes) == vigem["size"] and
        hashlib.sha256(vigem_bytes).hexdigest().upper() == vigem["sha256"] == vigem_provenance["library_sha256"] and
        vigem["sourceCommit"] == vigem_provenance["source_commit"] and
        vigem["debugInformationFormat"] == vigem_provenance["debug_information_format"] == "OldStyle (/Z7)" and
        hashlib.sha256(vigem_props.read_bytes()).hexdigest().upper() == vigem_provenance["build_override_sha256"] and
        vigem_props_tree.findtext(".//{*}DebugInformationFormat") == "OldStyle",
    "production rejects all compiler/linker warnings":
        "if ($productionWarnings.Count -ne 0)" in build and
        "allowedProductionWarning" not in build and
        "Unexpected production compiler/linker warnings" in build,
}

failed = []
for name, passed in checks.items():
    print(("PASS" if passed else "FAIL") + ": " + name)
    if not passed:
        failed.append(name)

if failed:
    print("DEPENDENCY_LOCK_STATIC_AUDIT=FAIL", file=sys.stderr)
    sys.exit(1)
print("DEPENDENCY_LOCK_STATIC_AUDIT=PASS")
