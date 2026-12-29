@echo off
setlocal
rem Starts the newest build. command\StartPortable.cmd starts the .local\portable copy.
if not exist "%~dp0build\HallJoy.exe" (
  echo build\HallJoy.exe is missing. Run BUILD.cmd first.
  pause
  exit /b 1
)
start "" /d "%~dp0build" "%~dp0build\HallJoy.exe"
