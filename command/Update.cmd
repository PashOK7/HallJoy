@echo off
setlocal
rem Merges the author's new version into the current branch. Never pushes.
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0..\tools\update_from_author.ps1" %*
set "result=%errorlevel%"
pause
exit /b %result%
