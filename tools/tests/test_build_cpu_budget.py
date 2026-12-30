"""Exercise the real Windows job, child inheritance, quoting and exit status."""
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import subprocess
import sys
import unittest
import uuid
from unittest.mock import patch

TOOLS=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(TOOLS))
import build_cpu_budget as budget

PROBE=r'''
import ctypes,json,sys,subprocess,os
from ctypes import wintypes as w
from build_cpu_budget import apply_current
apply_current() # Rejoining must not create a second quota.
k=ctypes.WinDLL('kernel32',use_last_error=True)
k.GetCurrentProcess.restype=w.HANDLE
k.GetPriorityClass.argtypes=[w.HANDLE];k.GetPriorityClass.restype=w.DWORD
k.OpenJobObjectW.argtypes=[w.DWORD,w.BOOL,w.LPCWSTR];k.OpenJobObjectW.restype=w.HANDLE
k.IsProcessInJob.argtypes=[w.HANDLE,w.HANDLE,ctypes.POINTER(w.BOOL)]
k.QueryInformationJobObject.argtypes=[w.HANDLE,ctypes.c_int,ctypes.c_void_p,w.DWORD,ctypes.c_void_p]
class Cpu(ctypes.Structure):_fields_=[('flags',w.DWORD),('rate',w.DWORD)]
job=k.OpenJobObjectW(4,False,os.environ['HALLJOY_BUILD_CPU_JOB'])
assert job,ctypes.get_last_error()
cpu=Cpu();assert k.QueryInformationJobObject(job,15,ctypes.byref(cpu),ctypes.sizeof(cpu),None)
member=w.BOOL();assert k.IsProcessInJob(k.GetCurrentProcess(),job,ctypes.byref(member))
assert member.value and cpu.flags==5 and cpu.rate==2500
class Extended(ctypes.Structure):
    _fields_=[('times',ctypes.c_int64*2),('flags',w.DWORD),('minimum',ctypes.c_size_t),
              ('maximum',ctypes.c_size_t),('active',w.DWORD),('affinity',ctypes.c_size_t),
              ('priority',w.DWORD),('scheduling',w.DWORD),('io',ctypes.c_uint64*6),
              ('process_memory',ctypes.c_size_t),('job_memory',ctypes.c_size_t),
              ('peaks',ctypes.c_size_t*2)]
limits=Extended()
assert k.QueryInformationJobObject(job,9,ctypes.byref(limits),ctypes.sizeof(limits),None)
assert limits.flags & 0x200 and limits.job_memory == 6 * 1024**3
assert all(os.environ[name] in ('1','2') for name in ('CARGO_BUILD_JOBS','RUST_TEST_THREADS','RAYON_NUM_THREADS'))
assert k.GetPriorityClass(k.GetCurrentProcess())==0x4000
if sys.argv[1]=='parent':
    child=subprocess.run([sys.executable,'-c',sys.argv[2],'child',*sys.argv[3:]],capture_output=True,text=True,check=True)
    print(child.stdout,end='')
else:print(json.dumps({'flags':cpu.flags,'rate':cpu.rate,'priority':0x4000,'arguments':sys.argv[2:]}))
'''


class BuildCpuBudgetTests(unittest.TestCase):
    def test_the_incremental_cache_is_off_only_without_hard_links(self):
        show=[sys.executable,'-c',"import os;raise SystemExit(7 if os.environ.get('CARGO_INCREMENTAL')=='0' else 0)"]
        clean={name:value for name,value in os.environ.items() if name!='CARGO_INCREMENTAL'}
        for link,chosen,code in ((OSError,None,7),(None,None,0),(OSError,'1',0)):
            env=clean if chosen is None else dict(clean,CARGO_INCREMENTAL=chosen)
            with patch.dict(os.environ,env,clear=True),patch.object(budget,'apply_current'), \
                 patch.object(budget.os,'link',side_effect=link),patch.object(sys,'argv',['budget','--run',*show]):
                self.assertEqual(budget.main(),code)

    @unittest.skipUnless(os.name=='nt','Windows kernel job test')
    def test_real_budget_descendants_arguments_and_exit_code(self):
        k=ctypes.WinDLL('kernel32',use_last_error=True)
        k.GetCurrentProcess.restype=wintypes.HANDLE
        k.GetPriorityClass.argtypes=[wintypes.HANDLE];k.GetPriorityClass.restype=wintypes.DWORD
        original=k.GetPriorityClass(k.GetCurrentProcess())
        args=['two words','quote"here','slash\\','']
        env=dict(os.environ,PYTHONPATH=str(TOOLS))
        result=subprocess.run([sys.executable,str(TOOLS/'build_cpu_budget.py'),'--run',
            sys.executable,'-c',PROBE,'parent',PROBE,*args],capture_output=True,text=True,env=env,timeout=30)
        self.assertEqual(result.returncode,0,result.stdout+result.stderr)
        lines = result.stdout.splitlines()
        payload = json.loads(next(line for line in lines if line.startswith('{')))
        if not env.get('HALLJOY_BUILD_CPU_JOB'):
            peaks = [line for line in lines if line.startswith('BUILD_MEMORY ')]
            self.assertEqual(len(peaks), 1)
            self.assertIn('limit_mib=6144 ', peaks[0])
            self.assertGreater(float(peaks[0].split('peak_commit_mib=')[1].split()[0]), 0)
        self.assertEqual(payload,dict(flags=5,rate=2500,priority=0x4000,arguments=args))
        self.assertEqual(k.GetPriorityClass(k.GetCurrentProcess()),original)
        result=subprocess.run([sys.executable,str(TOOLS/'build_cpu_budget.py'),'--run',
            sys.executable,'-c','raise SystemExit(17)'],capture_output=True,text=True,timeout=20)
        self.assertEqual(result.returncode,17,result.stdout+result.stderr)

    @unittest.skipUnless(os.name=='nt','Windows kernel job test')
    @unittest.skipIf(bool(os.environ.get('HALLJOY_BUILD_CPU_JOB')),
                     'Independent-tree probe runs before the runner acquires its compiler slot')
    def test_independent_compiler_trees_wait_for_one_budget(self):
        env=dict(os.environ,PYTHONPATH=str(TOOLS))
        env.pop('HALLJOY_BUILD_CPU_JOB',None)
        # Exercise the real mutex/job implementation with a private fixture
        # name. A real build is allowed to acquire the production slot between
        # holder and second; it must not turn this ten-second unit assertion
        # into a timeout. Production has no environment/CLI mutex override.
        name='Local\\HallJoy.CpuBudgetTest.'+uuid.uuid4().hex
        launch='import build_cpu_budget as b;b._COMPILER_MUTEX_NAME='+repr(name)+';b.main()'
        command=[sys.executable,'-c',launch,'--run',sys.executable,'-u','-c']
        holder=subprocess.Popen(command+["print('READY',flush=True);input()"],stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,env=env)
        second=None
        try:
            while True:
                line=holder.stdout.readline()
                self.assertTrue(line,'holder exited before budget ready')
                if line.strip()=='READY':break
            second=subprocess.Popen(command+["print('SECOND',flush=True)"],stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,text=True,env=env)
            self.assertIn('waiting for compiler slot',second.stdout.readline())
            with self.assertRaises(subprocess.TimeoutExpired):second.communicate(timeout=.3)
            holder.communicate('\n',timeout=10)
            output,_=second.communicate(timeout=10)
            self.assertEqual(second.returncode,0,output)
            self.assertIn('SECOND',output)
        finally:
            for process in (holder,second):
                if process and process.poll() is None:
                    process.kill();process.communicate()

    def test_failed_budget_never_starts_command(self):
        with patch.object(sys,'argv',['budget','--run','compiler']), \
             patch.object(budget,'apply_current',side_effect=OSError('budget unavailable')), \
             patch.object(budget.subprocess,'run') as run:
            with self.assertRaises(OSError):budget.main()
            run.assert_not_called()


if __name__=='__main__':unittest.main()
