[CmdletBinding()]
param([Parameter(Mandatory=$true)][int]$AttachProcessId,
      [Parameter(Mandatory=$true)][string]$JobName)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

# A serialized compiler tree owns one named job; nested entries join the SAME
# budget, so limits do not multiply. Independent outer jobs wait in Python.
if (-not ('HallJoy.BuildCpuBudget' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
namespace HallJoy {
    public static class BuildCpuBudget {

        [StructLayout(LayoutKind.Sequential)]
        struct CpuInfo { public uint Flags, Rate; }
        [StructLayout(LayoutKind.Sequential)]
        struct BasicLimits {
            public long ProcessTime, JobTime;
            public uint Flags;
            public UIntPtr MinWorkingSet, MaxWorkingSet;
            public uint ActiveProcesses;
            public UIntPtr Affinity;
            public uint Priority, SchedulingClass;
        }
        // JOBOBJECT_EXTENDED_LIMIT_INFORMATION includes six 64-bit I/O counters.
        [StructLayout(LayoutKind.Sequential)]
        struct ExtendedLimits {
            public BasicLimits Basic;
            public ulong Reads, Writes, Other, ReadBytes, WriteBytes, OtherBytes;
            public UIntPtr ProcessMemory, JobMemory, PeakProcessMemory, PeakJobMemory;
        }
        public const uint CpuPercent = 25;
        public const uint MemoryGiB = 6;
        const uint LimitFlags = 0x20 | 0x200; // PRIORITY_CLASS | JOB_MEMORY (commit)
        [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern IntPtr CreateJobObjectW(IntPtr attributes, string name);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern bool SetInformationJobObject(IntPtr job, int type, ref CpuInfo info, uint size);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern bool SetInformationJobObject(IntPtr job, int type, ref ExtendedLimits info, uint size);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern bool QueryInformationJobObject(IntPtr job, int type, out CpuInfo info, uint size, IntPtr returned);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern bool QueryInformationJobObject(IntPtr job, int type, out ExtendedLimits info, uint size, IntPtr returned);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern IntPtr OpenProcess(uint access, bool inherit, int pid);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern bool IsProcessInJob(IntPtr process, IntPtr job, out bool result);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
        [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern bool DuplicateHandle(IntPtr sourceProcess, IntPtr source, IntPtr targetProcess, out IntPtr target, uint access, bool inherit, uint options);
        [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
        static void Check(bool ok) { if (!ok) throw new Win32Exception(Marshal.GetLastWin32Error()); }
        public static ulong Attach(int pid, string name) {
            IntPtr job=CreateJobObjectW(IntPtr.Zero,name);
            Check(job!=IntPtr.Zero);
            try {
                var cpu=new CpuInfo { Flags=5, Rate=CpuPercent*100 }; // ENABLE|HARD_CAP
                // Existing jobs already contain live compiler processes. Do not
                // reconfigure their limits; Windows can refuse this while active.
                var limits=new ExtendedLimits {
                    Basic=new BasicLimits { Flags=LimitFlags, Priority=0x4000 },
                    JobMemory=new UIntPtr((ulong)MemoryGiB << 30)
                };
                uint size=(uint)Marshal.SizeOf(typeof(ExtendedLimits));
                CpuInfo configured; ExtendedLimits configuredLimits;
                Check(QueryInformationJobObject(job,15,out configured,(uint)Marshal.SizeOf(typeof(CpuInfo)),IntPtr.Zero));
                Check(QueryInformationJobObject(job,9,out configuredLimits,size,IntPtr.Zero));
                if (configured.Flags==0 && configuredLimits.Basic.Flags==0) {
                    Check(SetInformationJobObject(job,15,ref cpu,(uint)Marshal.SizeOf(typeof(CpuInfo))));
                    Check(SetInformationJobObject(job,9,ref limits,size));
                }
                IntPtr process=OpenProcess(0x1341,false,pid); // query, set/quota, terminate
                Check(process!=IntPtr.Zero);
                try {
                    bool member;
                    Check(IsProcessInJob(process,job,out member));
                    if (!member && !AssignProcessToJobObject(job,process)) throw new Win32Exception(Marshal.GetLastWin32Error(), "AssignProcessToJobObject: incompatible parent job or process access");
                    Check(IsProcessInJob(process,job,out member));
                    if (!member) throw new InvalidOperationException("Build did not join CPU budget");
                    CpuInfo actual; ExtendedLimits actualLimits;
                    Check(QueryInformationJobObject(job,15,out actual,(uint)Marshal.SizeOf(typeof(CpuInfo)),IntPtr.Zero));
                    Check(QueryInformationJobObject(job,9,out actualLimits,size,IntPtr.Zero));
                    if(actual.Flags!=5 || actual.Rate!=cpu.Rate ||
                       actualLimits.Basic.Flags!=LimitFlags || actualLimits.Basic.Priority!=0x4000 ||
                       actualLimits.JobMemory!=limits.JobMemory)
                        throw new InvalidOperationException("Build CPU budget readback differs");
                    IntPtr retained;
                    Check(DuplicateHandle(GetCurrentProcess(),job,process,out retained,0,false,2));
                    return unchecked((ulong)retained.ToInt64());
                } finally { CloseHandle(process); }
            } finally { CloseHandle(job); }
            // The target retains a non-inherited handle until Python exits.
            // The calling shell and installed app publisher are not assigned.
        }
    }
}
'@
}
$guard = New-Object System.Threading.Mutex($false, 'Local\HallJoy.BuildCpuBudget90.Configuration.v1')
$locked = $false
try {
    try { $locked = $guard.WaitOne(15000) }
    catch [System.Threading.AbandonedMutexException] { $locked = $true }
    if (-not $locked) { throw 'Build CPU budget initialization timed out.' }
    $retainedHandle = [HallJoy.BuildCpuBudget]::Attach($AttachProcessId, $JobName)
    Write-Output "BUILD_CPU_BUDGET=$([HallJoy.BuildCpuBudget]::CpuPercent) memory_gib=$([HallJoy.BuildCpuBudget]::MemoryGiB) priority=BelowNormal pid=$AttachProcessId readback=1 handle=$retainedHandle"
} finally {
    if ($locked) { $guard.ReleaseMutex() }
    $guard.Dispose()
}
