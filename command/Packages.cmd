@echo off
setlocal
rem Downloads the Linux and macOS packages that GitHub built after a push.
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0..\tools\download_packages.ps1" %*
set "result=%errorlevel%"
pause
exit /b %result%
