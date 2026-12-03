[CmdletBinding()]
param([string]$PythonPath, [switch]$RunNativeChecks)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path -Parent $PSScriptRoot
. (Join-Path $PSScriptRoot 'build_environment.ps1')
# Incremental MSVC builds can use g++ for portable checks.
# Clang discovery is not a prerequisite for this path.
$buildEnvironment = Initialize-HallJoyBuildEnvironment -PythonPath $PythonPath
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw 'Cargo is required to build the native HID engine.' }
& python (Join-Path $root 'tools/check_regression_contracts.py')
if ($LASTEXITCODE -ne 0) { throw 'Required regression coverage is missing; running HallJoy was not touched.' }
$vigem = (Get-Content -LiteralPath (Join-Path $root 'tools/dependency-lock.json') -Raw | ConvertFrom-Json).binaryInputs.vigemClient
$vigemPath = Join-Path $root $vigem.path
if ((Get-Item -LiteralPath $vigemPath).Length -ne $vigem.size -or (Get-FileHash -LiteralPath $vigemPath -Algorithm SHA256).Hash -ne $vigem.sha256) {
    throw 'ViGEmClient binary differs from the reviewed dependency lock.'
}
& python (Join-Path $root 'tools\audit_keyboard_identities.py')
if ($LASTEXITCODE -ne 0) { throw 'Keyboard identity evidence audit failed.' }
$noticeCheck = Join-Path $root 'tools\support_notice_catalog.py'
& python $noticeCheck
if ($LASTEXITCODE -ne 0) { throw 'Support notice catalog is stale.' }
& python (Join-Path $root 'tools\unsupported_keyboard_catalog.py')
if ($LASTEXITCODE -ne 0) { throw 'Unsupported keyboard catalog is stale.' }
$checkClock = [Diagnostics.Stopwatch]::StartNew()
if ($RunNativeChecks) {
    # The native suite runs the same shared support diagnostics gate.
    & python (Join-Path $root 'tools/run_native_backend_checks.py') --require-compiler
    if ($LASTEXITCODE -ne 0) { throw 'Native backend checks failed; running HallJoy was not touched.' }
} else {
    & python (Join-Path $root 'tools/check_support_diagnostics.py')
    if ($LASTEXITCODE -ne 0) { throw 'Support diagnostics contract gate failed; running HallJoy was not touched.' }
}
Write-Output ('PRELINK_CHECKS wall_s={0:F2} full_native={1}' -f $checkClock.Elapsed.TotalSeconds, $RunNativeChecks.IsPresent)
$project = Join-Path $root 'src\HallJoyProject\HallJoy\HallJoy.vcxproj'
$candidateDir = Join-Path $root 'build\obj\ReleaseCandidate\x64'
$target = Join-Path $root 'build\bin\Release\x64\HallJoy.exe'
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$msbuild = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -find 'MSBuild\**\Bin\amd64\MSBuild.exe' | Select-Object -First 1
if (-not $msbuild) { throw 'MSBuild x64 was not found.' }
# Compilation and linked-image checks never touch the installed EXE.
& python (Join-Path $root 'tools/build_cpu_budget.py') --run $msbuild $project /m /p:Configuration=Release /p:Platform=x64 /p:HallJoyRustMapping=true /p:HallJoyMad68ProRNative=true /p:HallJoyKeychronOnboardExperimental=true /p:HallJoyAttackSharkR85Diagnostic=false /p:HallJoyAttackSharkProDiagnostic=false /p:HallJoyAjazzDiagnostic=false /p:HallJoyInputPathDiagnostic=false "/p:OutDir=$candidateDir\" /verbosity:minimal /nologo
if ($LASTEXITCODE -ne 0) { throw 'Release build failed; running HallJoy was not touched.' }
$candidate = Join-Path $candidateDir 'HallJoy.exe'
# The two gates use different images and an isolated profile data root.
# Wait for both before changing the installed EXE.
$postBuildClock = [Diagnostics.Stopwatch]::StartNew()
$profileGate = Start-Job -ScriptBlock {
    param($runner)
    $ErrorActionPreference = 'Stop'
    $phase = [Diagnostics.Stopwatch]::StartNew()
    & $runner
    Write-Output ('PROFILE_GATE wall_s={0:F2}' -f $phase.Elapsed.TotalSeconds)
} -ArgumentList (Join-Path $PSScriptRoot 'run_profile_transaction_tests.ps1')
try {
    # WinMM is still used for joystick and timer APIs. Verify MIDI-specific
    # entry points and feature text are absent from the ordinary candidate.
    $imageEncoding = [Text.Encoding]::GetEncoding(28591)
    $image = $imageEncoding.GetString([IO.File]::ReadAllBytes($candidate))
    foreach ($marker in @('midiOutGetNumDevs', 'midiOutOpen', 'midiOutShortMsg', 'midi.lifecycle_failed')) {
        if ($image.Contains($marker)) { throw "Unexpected MIDI output code in candidate: $marker" }
    }
    foreach ($marker in @('Add MIDI Device', 'MIDI settings', 'MIDI velocity curve')) {
        $encoded = $imageEncoding.GetString([Text.Encoding]::Unicode.GetBytes($marker))
        if ($image.Contains($encoded)) { throw "Unexpected MIDI UI in candidate: $marker" }
    }
    Write-Output 'GAMEPAD_ONLY_IMAGE=PASS MIDI imports and UI absent'
    foreach ($check in @('--halljoy-require-no-uap', '--halljoy-require-full-catalog',
    '--halljoy-rust-mapping-self-test', '--halljoy-test-keychron-far', '--halljoy-test-wooting-rust',
    '--halljoy-test-razer-rust', '--halljoy-test-drunkdeer-rust', '--halljoy-test-nuphy-rust', '--halljoy-test-madlions-rust', '--halljoy-require-k4-onboard', '--halljoy-support-self-test', '--halljoy-shark-self-test', '--halljoy-mini60-self-test', '--halljoy-redsquare-probe-self-test', '--halljoy-na87-native-self-test', '--halljoy-verify-embedded-vigem-installer')) {
        $process = Start-Process -FilePath $candidate -ArgumentList $check -WindowStyle Hidden -PassThru
        if (-not $process.WaitForExit(30000)) { Stop-Process -InputObject $process -Force; throw "Candidate check timed out: $check" }
        if ($process.ExitCode -ne 0) { throw "Candidate check failed: $check ($($process.ExitCode)); running HallJoy was not touched." }
    }
    & python (Join-Path $root 'tools/check_tester_delivery.py') --exe $candidate --jobs 3
    if ($LASTEXITCODE -ne 0) { throw 'Tester admission end-to-end gate failed; running HallJoy was not touched.' }
    & python (Join-Path $root 'tools/verify_embedded_licenses.py') $candidate --without-uap
    if ($LASTEXITCODE -ne 0) { throw 'Embedded legal resources verification failed.' }
    Write-Output ('CANDIDATE_GATE wall_s={0:F2}' -f $postBuildClock.Elapsed.TotalSeconds)
    Wait-Job -Job $profileGate | Out-Null
    Receive-Job -Job $profileGate
    if ($profileGate.State -ne 'Completed') {
        throw 'Production-linked profile/layout tests failed; running HallJoy was not touched.'
    }
} finally {
    if ($profileGate.State -in @('Running', 'NotStarted')) { Stop-Job -Job $profileGate }
    Remove-Job -Job $profileGate
}
Write-Output ('POST_BUILD_GATES wall_s={0:F2}' -f $postBuildClock.Elapsed.TotalSeconds)
& (Join-Path $PSScriptRoot 'publish_halljoy_build.ps1') -CandidatePath $candidate -TargetPath $target
