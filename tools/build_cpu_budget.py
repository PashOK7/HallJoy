"""Windows compiler-tree budget; keep the publisher/restored application outside."""
from __future__ import annotations
import os
import atexit
import ctypes
from pathlib import Path
import subprocess
import sys
import uuid


_applied_pid = None
_retained_handle = None
_COMPILER_MUTEX_NAME = "Local\\HallJoy.CompilerTree90.v2"

def apply_current() -> None:
    global _applied_pid, _retained_handle
    if os.name != "nt" or _applied_pid == os.getpid():
        return
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.CloseHandle.argtypes = [ctypes.c_void_p]
    kernel.CreateMutexW.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_wchar_p]
    kernel.CreateMutexW.restype = ctypes.c_void_p
    kernel.WaitForSingleObject.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
    kernel.ReleaseMutex.argtypes = [ctypes.c_void_p]
    # Separate Codex/CI launches may already belong to incompatible outer jobs.
    # Serialize independent compiler trees; descendants reuse the SAME capped
    # job through the private inherited name and never reacquire this mutex.
    job_name = os.environ.get("HALLJOY_BUILD_CPU_JOB")
    guard = None
    if not job_name:
        guard = kernel.CreateMutexW(None, False, _COMPILER_MUTEX_NAME)
        if not guard:
            raise ctypes.WinError(ctypes.get_last_error())
        print("BUILD_CPU_BUDGET waiting for compiler slot", flush=True)
        waited = kernel.WaitForSingleObject(guard, 900000)
        if waited not in (0, 0x80):
            kernel.CloseHandle(guard)
            raise RuntimeError("Build compiler slot unavailable; no compiler started")
        job_name = "Local\\HallJoy.BuildCpuBudget90." + uuid.uuid4().hex
        os.environ["HALLJOY_BUILD_CPU_JOB"] = job_name
    helper = Path(__file__).with_suffix(".ps1")
    try:
        result = subprocess.run(["powershell", "-NoProfile", "-NonInteractive", "-ExecutionPolicy",
                        "Bypass", "-File", str(helper), "-AttachProcessId", str(os.getpid()),
                        "-JobName", job_name], capture_output=True, text=True)
        if result.returncode:
            raise RuntimeError("Cannot apply build CPU limit: " + result.stdout + result.stderr)
        _retained_handle = int(result.stdout.strip().split("handle=")[-1])
    except BaseException:
        if guard:
            kernel.ReleaseMutex(guard); kernel.CloseHandle(guard)
            os.environ.pop("HALLJOY_BUILD_CPU_JOB", None)
        raise
    def release():
        kernel.CloseHandle(_retained_handle)
        if guard:
            kernel.ReleaseMutex(guard); kernel.CloseHandle(guard)
    atexit.register(release)
    _applied_pid = os.getpid()
    print(result.stdout.strip().split(" handle=")[0], flush=True)


# One MSVC compiler process on a large translation unit can take 1-2 GB. cl /MP
# defaults to one process per logical CPU, which exhausts memory on many-core
# machines (C1060 "out of heap space", D8040). HallJoy.vcxproj reads this value.
_CL_GIB_PER_PROCESS = 1.5
_CL_RESERVED_GIB = 2.0
_CL_MAX_PROCESSES = 16


def available_physical_gib() -> float | None:
    if os.name != "nt":
        return None

    class MemoryStatus(ctypes.Structure):
        _fields_ = [("dwLength", ctypes.c_uint32), ("dwMemoryLoad", ctypes.c_uint32),
                    ("ullTotalPhys", ctypes.c_uint64), ("ullAvailPhys", ctypes.c_uint64),
                    ("ullTotalPageFile", ctypes.c_uint64), ("ullAvailPageFile", ctypes.c_uint64),
                    ("ullTotalVirtual", ctypes.c_uint64), ("ullAvailVirtual", ctypes.c_uint64),
                    ("ullAvailExtendedVirtual", ctypes.c_uint64)]

    status = MemoryStatus()
    status.dwLength = ctypes.sizeof(MemoryStatus)
    if not ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(status)):
        return None
    return status.ullAvailPhys / float(1 << 30)


def compiler_processes(available_gib: float | None, cpus: int) -> int:
    limit = max(1, min(cpus, _CL_MAX_PROCESSES))
    if available_gib is None:
        return limit
    by_memory = int((available_gib - _CL_RESERVED_GIB) // _CL_GIB_PER_PROCESS)
    return max(1, min(limit, by_memory))


def main() -> int:
    command = sys.argv[1:]
    if not command or command.pop(0) != "--run" or not command:
        raise SystemExit("usage: build_cpu_budget.py --run executable [arguments...]")
    # Join BEFORE starting the compiler: every child inherits the same job.
    # Failure is explicit; never silently launch an uncapped compiler.
    apply_current()
    env = dict(os.environ, MSBUILDDISABLENODEREUSE="1")
    if not env.get("HALLJOY_CL_PROCESSES"):  # an explicit value always wins
        available = available_physical_gib()
        processes = compiler_processes(available, os.cpu_count() or 1)
        env["HALLJOY_CL_PROCESSES"] = str(processes)
        shown = "unknown" if available is None else f"{available:.1f}"
        print(f"BUILD_MEMORY_BUDGET available_gib={shown} cl_processes={processes}", flush=True)
    return subprocess.run(command, env=env).returncode


if __name__ == "__main__":
    raise SystemExit(main())
