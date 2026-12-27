@echo off
chcp 65001 >nul
setlocal
rem Test.cmd runs every check. "Test.cmd quick" leaves out the slow ones.
set "options="
if /i "%~1"=="quick" set "options=-Quick"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0..\tools\run_local_tests.ps1" %options%
set "result=%errorlevel%"
pause
exit /b %result%
