@echo off
chcp 65001 >nul
setlocal
cd /d "%~dp0"

powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0tools\build.ps1" %*
set "EXITCODE=%ERRORLEVEL%"

if not "%EXITCODE%"=="0" (
  echo.
  echo Build failed with exit code %EXITCODE%.
  if "%~1"=="" pause
  exit /b %EXITCODE%
)

rem -CheckOnly and other arguments only verify; a real build also refreshes
rem build\HallJoy.exe and build\HallJoy-setup.exe from the verified output.
if /I "%~1"=="-CheckOnly" exit /b 0
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0tools\publish_build_root.ps1"
set "EXITCODE=%ERRORLEVEL%"
if not "%EXITCODE%"=="0" (
  echo.
  echo Publishing build\HallJoy.exe and build\HallJoy-setup.exe failed with exit code %EXITCODE%.
  if "%~1"=="" pause
  exit /b %EXITCODE%
)

if not "%~1"=="" exit /b 0

echo.
echo Build complete.
echo Published: build\HallJoy.exe and build\HallJoy-setup.exe
echo Output: build\bin\Release\x64\HallJoy.exe
pause
exit /b 0
