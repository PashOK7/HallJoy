@echo off
setlocal
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0..\tools\update_portable.ps1" %*
set "result=%errorlevel%"
pause
exit /b %result%
