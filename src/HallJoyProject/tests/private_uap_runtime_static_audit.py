from pathlib import Path
import sys

repo = Path(__file__).resolve().parents[3]
hall = repo / "src" / "HallJoyProject" / "HallJoy"


def read(name: str) -> str:
    return (hall / name).read_text(encoding="utf-8-sig")


embedded = read("embedded_analog_stack.cpp")
host = read("analog_host_client.cpp")
main = read("main.cpp")
deps = read("app_deps.cpp")
backend_h = read("backend.h")
project = read("HallJoy.vcxproj")
runner = (repo / "tools" / "run_analog_simulator.ps1").read_text(encoding="utf-8-sig")
private_guidance_body = deps.split("void ShowPrivateRuntimeGuidance", 1)[1].split(
    "enum class VigemUserAction", 1)[0]

checks = {
    "runtime uses versioned per-user storage":
        "CSIDL_LOCAL_APPDATA" in embedded and "\\\\HallJoy\\\\Runtime\\\\v" in embedded,
    "executable directory is never a runtime destination":
        "BuildPathNearExe" not in embedded and "BesideExecutable" not in embedded,
    "resource extraction is atomic and flushed":
        "MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH" in embedded and
        "FlushFileBuffers" in embedded,
    "extracted runtime is compared to exact embedded bytes":
        embedded.count("ResourceEqualsFile") >= 3 and "exact_resource_match=1" in embedded,
    "verified absolute path is passed to child host":
        "EmbeddedAnalogStack_GetRuntimeInfo()" in host and
        "QuoteArgument(g_client.privatePluginPath)" in host and
        "launch.privatePluginPath = argv[i + 10]" in host and
        "LoadHostApi(api, launch.privatePluginPath)" in host,
    "application cannot start or prepare the retired plugin":
        'Include="native_only_analog_host.cpp"' in project and
        'Include="analog_host_client.cpp"' not in project and
        'Include="embedded_analog_stack.cpp"' not in project and
        "EmbeddedAnalogStack_Prepare" not in main,
    "historical supervisor prepared the plugin only before a needed child launch":
        host.index("if (g_client.deviceRefreshEvent && !WaitForPossibleUapSource())") <
        host.index("if (!PreparePrivatePluginForLaunch())") <
        host.index("const bool created = NativeAnalogRouting_CreateUapChild") and
        "EmbeddedAnalogStack_Prepare(GetModuleHandleW(nullptr))" in host and
        "std::lock_guard lock(g_runtimeMutex)" in embedded,
    "rejected runtime is retried only after the child has been reaped":
        host.index("if (finalProcessWait != WAIT_OBJECT_0)") <
        host.index("if (processExitCode == kHostExitPluginLoadFailed)") and
        "if (processExitCode == kHostExitPluginLoadFailed)\n                g_client.privatePluginPath.clear();" in host,
    "child rechecks the exact embedded image and holds it through load":
        "EmbeddedAnalogStack_OpenVerifiedPrivatePlugin(" in host and
        "HANDLE verifiedPluginLease = nullptr;" in host and
        host.index("EmbeddedAnalogStack_OpenVerifiedPrivatePlugin(") <
        host.index("LoadHostApi(api, launch.privatePluginPath)") and
        "CloseHandle(verifiedPluginLease);" in host and
        "ResourceEqualsFileLocked" in embedded and
        "FILE_FLAG_OPEN_REPARSE_POINT" in embedded,
    "child path uses tested Windows argument quoting":
        "windows_command_line::QuoteArgument" in host and "windows_command_line.h" in project,
    "backend issues describe private runtime rather than system SDK":
        "BackendInitIssue_PrivateUapUnavailable" in backend_h and
        "BackendInitIssue_WootingSdkMissing" not in backend_h,
    "recovery explicitly rejects irrelevant system SDK installation":
        "Installing a system-wide Wooting Analog SDK or global UAP cannot repair this path" in deps,
    "recovery contains no system SDK or global UAP installer":
        "WootingKb/wooting-analog-sdk" not in deps and
        "WootingAnalogPlugins" not in deps and
        "AnalogSense/universal-analog-plugin" not in deps,
    "private runtime recovery never invokes a system installer":
        "EmbeddedVigemInstaller_Run" not in private_guidance_body and
        "if (!plan.showPinnedVigemRelease)" in deps and
        "return InstallPinnedVigem(hInst, hwnd)" in deps,
    "legacy runtime scenario still verifies per-user storage":
        "ForceUserUapRuntime" in runner and "location=user" in runner,
}

failed = []
for name, passed in checks.items():
    print(("PASS" if passed else "FAIL") + ": " + name)
    if not passed:
        failed.append(name)

if failed:
    print("PRIVATE_UAP_RUNTIME_STATIC_AUDIT=FAIL", file=sys.stderr)
    sys.exit(1)
print("PRIVATE_UAP_RUNTIME_STATIC_AUDIT=PASS")
