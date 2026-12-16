#!/usr/bin/env python3
"""Verify analog-host parent generation ownership and bounded rollback."""

from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
HALL = ROOT / "HallJoy"


def require(condition: bool, message: str) -> None:
    if not condition:
        raise SystemExit(f"FAIL: {message}")
    print(f"PASS: {message}")


def function_body(source: str, signature: str) -> str:
    start = source.find(signature)
    require(start >= 0, f"found function: {signature}")
    brace = source.find("{", start)
    depth = 0
    for index in range(brace, len(source)):
        if source[index] == "{":
            depth += 1
        elif source[index] == "}":
            depth -= 1
            if depth == 0:
                return source[brace:index + 1]
    raise SystemExit(f"FAIL: unterminated function: {signature}")


def main() -> int:
    host = (HALL / "analog_host_client.cpp").read_text(encoding="utf-8-sig")
    host_h = (HALL / "analog_host_client.h").read_text(encoding="utf-8-sig")
    backend = (HALL / "backend.cpp").read_text(encoding="utf-8-sig")
    backend_h = (HALL / "backend.h").read_text(encoding="utf-8-sig")
    app = (HALL / "app.cpp").read_text(encoding="utf-8-sig")
    runner = (ROOT.parents[1] / "tools" / "run_analog_simulator.ps1").read_text(encoding="utf-8")

    ensure = function_body(host, "bool EnsureClientResources()")
    stop = function_body(host, "WootingAnalogResult AnalogHostClient_Uninitialise()")
    wait_group = function_body(host, "bool WaitForClientWorkers(")
    cleanup = function_body(host, "void CloseClientResourcesLocked() noexcept")
    supervisor_impl = function_body(host, "DWORD SupervisorThreadProcImpl()")
    standby = function_body(host, "bool WaitForPossibleUapSource()")
    candidates = function_body(host, "bool HasPossibleUapSource()")
    supervisor_cpp = function_body(host, "DWORD SupervisorThreadProcCpp() noexcept")
    supervisor_entry = function_body(host, "DWORD WINAPI SupervisorThreadProc(LPVOID) noexcept")
    bridge_cpp = function_body(host, "DWORD SnapshotBridgeThreadProcCpp() noexcept")
    bridge_entry = function_body(host, "DWORD WINAPI SnapshotBridgeThreadProc(LPVOID) noexcept")
    child_impl = function_body(host, "int RunHostImpl(")
    child_cpp = function_body(host, "int RunHostCpp(")
    child_entry = function_body(host, "int RunHost(const HostLaunchContext& launch)")
    backend_stop = function_body(backend, "bool Backend_Shutdown()")

    require('#include "worker_lifecycle.h"' in host and
            "WorkerLifecycle lifecycle" in host and "restartBlocked" in host,
            "parent client owns one generation and restart poison")
    require("BeginStart()" in ensure and "ConfirmRunning(start.generation)" in ensure,
            "successful parent start publishes one generation")
    require("RequestStop(start.generation)" in ensure and
            "WaitForClientWorkers(bridge, nullptr, 3000" in ensure,
            "partial start cooperatively reaps the already-created bridge")
    require("ConfirmJoined(start.generation)" in ensure and
            "partial_start.rollback" in ensure,
            "confirmed partial-start rollback releases ownership")
    require("partial_start.poisoned" in ensure and
            "MarkPoisoned(start.generation" in ensure,
            "incomplete partial-start rollback retains a poisoned generation")
    require("WaitForMultipleObjects(count, workers, TRUE" in wait_group,
            "parent workers share one bounded group wait")
    require("WaitForClientWorkers(snapshotBridge, supervisor, 6000" in stop and
            "WaitForClientWorkers(snapshotBridge, supervisor, 4000" in stop,
            "shutdown has bounded graceful and child-job containment phases")
    require("TerminateJobObject" in stop and "stop.timeout" in stop and
            "restartBlocked.store(true" in stop,
            "incomplete parent join terminates the child job and poisons restart")
    require(stop.find("CloseClientResourcesLocked()") > stop.find("if (!cleanThreadShutdown)"),
            "resources close only after confirmed parent-worker completion")
    require("CloseHandle(g_client.snapshotBridgeThread)" in cleanup and
            "CloseHandle(g_client.supervisorThread)" in cleanup and
            "UnmapViewOfFile(g_client.shared)" in cleanup,
            "one owner-side cleanup releases thread and IPC resources")
    require("g_client.started" not in host,
            "lossy started boolean no longer controls generation replacement")
    require('#include "worker_exception_barrier.h"' in host and
            "RunWorkerEntryBarrier" in supervisor_cpp and "SupervisorThreadProcImpl" in supervisor_cpp,
            "supervisor has an allocation-free C++ exception boundary")
    require("__try" in supervisor_entry and "__except" in supervisor_entry and
            "PublishParentWorkerFault" in supervisor_entry,
            "supervisor OS entry has a fail-safe SEH boundary")
    require("RunWorkerEntryBarrier" in bridge_cpp and "SnapshotBridgeThreadProcImpl" in bridge_cpp and
            "__try" in bridge_entry and "__except" in bridge_entry,
            "snapshot bridge has matching C++ and SEH boundaries")
    require("RunWorkerEntryBarrier" in child_cpp and "RunHostImpl" in child_cpp and
            "__try" in child_entry and "__except" in child_entry,
            "isolated child host publishes both C++ and SEH faults")
    require("diagnosticCppFaultAfterPolls" in child_impl and
            "simulated child-host C++ fault" in child_impl,
            "child C++ fault injection is deterministic and simulator-controlled")
    require("AssignProcessToJobObject" in supervisor_impl and
            "child.job_assign_failed" in supervisor_impl and
            "restartBlocked.store(true" in supervisor_impl,
            "job assignment failure blocks an uncontained child restart")
    require("child.reap_timeout" in supervisor_impl and
            "process_handle_retained=1 restart_blocked=1" in supervisor_impl and
            "child.reaped_after_timeout" in supervisor_impl,
            "unconfirmed child exit retains ownership and forbids overlap")
    require("AnalogHostClient_RequestDeviceRefresh" in host_h and
            "deviceRefreshGeneration" in host and
            "deviceRefreshGenerationAtLaunch" in supervisor_impl and
            "child.device_refresh" in supervisor_impl and
            "TerminateProcess(pi.hProcess" in supervisor_impl,
            "real device changes request one supervisor-owned child replacement")
    require("AnalogHostClient_RequestDeviceRefresh()" in backend and
            "Backend_NotifyDeviceChange()" in backend,
            "WM_DEVICECHANGE forwards UAP refresh without UI-thread enumeration")
    require("!halljoy::native_hid::ReadPresentInterfaces(buffer)) return true" in candidates and
            candidates.find("!NativeAnalogRouting_IsClaimed(p)") < candidates.find("MayUseUapCollection(p)"),
            "standby keeps unknown inventory available and skips metadata opens on native claims")
    require("Status_Standby" in standby and "FALSE, INFINITE" in standby and
            "NativeAnalogBackends_ReprobeBeforeUapRestart" in standby and
            "HasPossibleUapSource()) return true" in standby and
            0 <= supervisor_impl.find("WaitForPossibleUapSource()") <
            supervisor_impl.find("PrepareProviderPlaneForChild"),
            "standby waits without polling and tries native discovery before fallback launch")
    registry = (HALL / "native_analog_backend_registry.cpp").read_text(encoding="utf-8-sig")
    discovery = (ROOT.parent / "HallJoyRust/src/hid_discovery.rs").read_text(encoding="utf-8-sig")
    start = function_body(discovery, "fn halljoy_discovery_start_v1(")
    worker = function_body(registry, "unsigned ScanNativeDevices(")
    gate = worker.find("std::unique_lock gate(g_discoveryGate, std::try_to_lock)")
    locked = worker.find("if (!gate.owns_lock() || halljoy_discovery_stopping_v1(cancel)) return 0u;")
    require("halljoy_discovery_start_v1(ScanNativeDevices)" in function_body(registry, "bool StartDiscovery()") and
            "Worker::new(move |cancel|" in start and "scan(cancel, first.into())" in start and
            0 <= gate < locked < worker.find("ReadPresentInterfaces(paths)") <
            worker.find("ReprobeNativeRoutes(present)") < worker.find("last = std::move(present)") and
            "NativeAnalogBackends_RequestDiscovery()" in backend and
            supervisor_impl.index("NativeAnalogBackends_LockDiscoveryForFallback()") <
            supervisor_impl.index("NativeAnalogRouting_CreateUapChild") and
            supervisor_impl.rfind("CloseHandle(pi.hProcess)") <
            supervisor_impl.rfind("nativeDiscoveryLease.unlock()"),
            "independent native discovery waits for the UAP child to release HID")
    require("NativeAnalogRouting_CreateUapChild(uapExclusions" in supervisor_impl and
            "RemoveClaimedInterfaces(uapTopology, uapExclusions)" in supervisor_impl and
            "RemoveClaimedInterfaces(observed, uapExclusions)" in supervisor_impl,
            "both topologies use the current child's inherited path exclusions")
    reprobe = supervisor_impl.find("NativeAnalogBackends_ReprobeBeforeUapRestart(presentHidPaths)")
    require(reprobe > supervisor_impl.rfind("CloseHandle(pi.hProcess)") and
            reprobe > supervisor_impl.rfind("InvalidateSnapshot(g_client.shared",
                                            0, reprobe) >= 0 and
            "if (processExitCode == kHostExitDeviceRefresh)" in supervisor_impl[:reprobe] and
            "if (ReadHidTopology(presentHidPaths, false))" in supervisor_impl[:reprobe],
            "passive HID reprobe uses fresh unfiltered topology after child exit and snapshot invalidation")
    require("child.invalid_process_info" in supervisor_impl and
            "if (!pi.hProcess || !pi.hThread)" in supervisor_impl,
            "impossible incomplete CreateProcess postconditions fail defensively")
    require(supervisor_impl.rfind("CloseHandle(pi.hProcess)") >
            supervisor_impl.find("child.reaped_after_timeout"),
            "valid child process handle closes only after confirmed completion")
    require("[[nodiscard]] bool Backend_Shutdown();" in backend_h and
            "analog_host_joined=%d" in backend_stop,
            "backend shutdown reports analog-host completion")
    require("EngineRuntimeReleaseBackendLeases" in app and
            "EngineRuntimeOwner_Stop()" in app and
            "component=engine-runtime-owner" in app,
            "aggregate owner selects process containment after analog-host poison")
    require("InjectAnalogHostBridgeStopTimeout" in runner and
            "InjectAnalogHostSupervisorStartFailure" in runner and
            "partial-start rollback scenario" in runner,
            "simulator covers parent timeout and partial-start rollback")
    require("InjectAnalogHostSupervisorCppFault" in runner and
            "InjectAnalogHostChildCppFault" in runner and
            "InjectAnalogHostChildReapTimeout" in runner,
            "simulator runner covers parent fault, child fault and reap timeout")
    require("--halljoy-test-analog-host-child-stop-hang" in host and
            "InjectAnalogHostChildStopHang" in runner and
            "child.stop_timeout" in supervisor_impl,
            "simulator covers a UAP child that never begins plugin unload")
    require("--halljoy-test-analog-host-bridge-stop-timeout" in host and
            "--halljoy-test-analog-host-supervisor-start-failure" in host,
            "runtime fault injection is simulator-only")

    print("ANALOG_HOST_GENERATION_STATIC_AUDIT=PASS")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
