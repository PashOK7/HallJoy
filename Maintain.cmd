@echo off
setlocal
if exist "%~dp0..\..\..\agent\Data-Env.cmd" call "%~dp0..\..\..\agent\Data-Env.cmd"
if not defined PYTHON_EXE set "PYTHON_EXE=%~dp0..\..\..\agent\tools\python-3.12.14\python.exe"
if not exist "%PYTHON_EXE%" (
  echo Preserved Python is missing. Open chatgpt\agent\PORTABLE.md.
  exit /b 2
)
set "action=%~1"
if not defined action set "action=clear-preview"
"%PYTHON_EXE%" -I -B "%~dp0..\..\04-tools\admin\project-maintenance\maintenance.py" %action% --project "05-upstream/HallJoy" %2 %3 %4 %5 %6 %7 %8 %9
exit /b %errorlevel%
