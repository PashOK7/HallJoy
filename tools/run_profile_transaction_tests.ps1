[CmdletBinding()]
param([switch]$SkipBuild, [string]$RustImage)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
# Run only this isolated gate inside the shared job. The publisher must stay outside.
if (-not $env:HALLJOY_BUILD_CPU_JOB) {
    $gateArgs = @(if ($SkipBuild) { '-SkipBuild' })
    if ($RustImage) { $gateArgs += @('-RustImage', $RustImage) }
    & python (Join-Path $PSScriptRoot 'build_cpu_budget.py') --run powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File $PSCommandPath @gateArgs
    if ($LASTEXITCODE -ne 0) { throw "Budgeted test gate failed ($LASTEXITCODE): $PSCommandPath" }
    return
}
# Windows PowerShell jobs can inherit a PowerShell 7 module search path.
. (Join-Path $PSScriptRoot 'build_environment.ps1')
$root = Split-Path -Parent $PSScriptRoot
$project = Join-Path $root 'src\HallJoyProject\HallJoy\HallJoy.vcxproj'
$exe = Join-Path $root 'build\bin\AnalogSimulator\Release\x64\HallJoyV14Simulator.exe'
if (-not $SkipBuild) {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    $msbuild = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -find 'MSBuild\**\Bin\amd64\MSBuild.exe' | Select-Object -First 1
    if (-not $msbuild) { throw 'MSBuild x64 was not found.' }
    & python (Join-Path $root 'tools/build_cpu_budget.py') --run $msbuild $project /t:Build /p:Configuration=Release /p:Platform=x64 /p:HallJoyAnalogSimulator=true /p:HallJoyRustMapping=true /p:HallJoyRustUiDefault=true /p:HallJoyKeychronOnboardExperimental=true /p:HallJoyMidi=true /m:1 /v:minimal /nologo
    if ($LASTEXITCODE -ne 0) { throw 'Profile test simulator build failed.' }
}
$testRoot = Join-Path ([IO.Path]::GetTempPath()) ('HJProfileTest-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $testRoot | Out-Null
# Start-Process joins arguments; quote generated paths even when TEMP contains spaces.
$quotedRoot = '"' + $testRoot + '"'
$process = Start-Process -FilePath $exe -ArgumentList @('--halljoy-test-data-root', $quotedRoot,
    '--halljoy-test-legacy-root', $quotedRoot, '--halljoy-test-forbid-backend-init',
    '--halljoy-test-profile-transactions') -WindowStyle Hidden -PassThru
# Includes layout catalog enumeration and profile persistence on an isolated desktop.
if (-not $process.WaitForExit(180000)) {
    Stop-Process -Id $process.Id
    throw "Isolated profile test timed out. Evidence: $testRoot"
}
$result = Join-Path $testRoot 'profile-test-result.txt'
if (-not (Test-Path -LiteralPath $result)) { throw "Profile test produced no evidence: $testRoot" }
$evidence = Get-Content -LiteralPath $result -Raw
Write-Output $evidence
Write-Output "Evidence: $testRoot"
if ($process.ExitCode -ne 0 -or -not $evidence.Contains('PROFILE_TRANSACTION_WINDOWS_TEST=PASS')) {
    throw 'Production-linked profile tests failed.'
}
if (-not $evidence.Contains('midi_only_profile_roundtrip=PASS') -or
    -not $evidence.Contains('midi_settings_curve_thresholds_scroll_cache_preserves_routes=PASS')) {
    throw 'The profile simulator did not exercise the enabled MIDI UI.'
}
# Require the independent historical coverage ledger, including actual UI
# creation/cancel receipts, before accepting the broad transaction PASS.
& python (Join-Path $root 'tools/check_regression_contracts.py') --profile-evidence $result
if ($LASTEXITCODE -ne 0) { throw 'Required executed regression evidence is missing.' }


& python (Join-Path $root 'tools/audit_layout_catalog.py') (Join-Path $testRoot 'layout-catalog.tsv') > (Join-Path $testRoot 'layout-catalog-audit.json')
if ($LASTEXITCODE -ne 0) { throw 'Production layout catalog audit failed.' }
Write-Output 'LAYOUT_CATALOG=PASS all aliases round-trip, no cross-brand merges, no exact same-brand duplicates'
# The frozen C++ catalog above cannot describe Rust-native layouts. Keep
# the Supported gate mandatory, including when running this script directly.
if (-not $RustImage) {
    $triple = 'x86_64-pc-windows-msvc'
    $objects = Join-Path $root 'build\obj\HallJoyWindows'
    $RustImage = Join-Path $objects "$triple\release\HallJoy.exe"
    if (-not $SkipBuild) {
        & cargo build --locked --release --target $triple --target-dir $objects --manifest-path (Join-Path $root 'src\HallJoyWindows\Cargo.toml') --bin HallJoy
        if ($LASTEXITCODE -ne 0) { throw 'Rust layout test image build failed.' }
    }
}
& python (Join-Path $root 'tools/check_app_layouts.py') --exe $RustImage --evidence (Join-Path $testRoot 'rust-layouts')
if ($LASTEXITCODE -ne 0) { throw 'A Supported keyboard has no built-in layout.' }

& python (Join-Path $root 'tools/audit_yellow_layouts.py') (Join-Path $testRoot 'rust-layouts/layout-catalog.tsv') --output (Join-Path $testRoot 'yellow-layout-coverage.json')
if ($LASTEXITCODE -ne 0) { throw 'Experimental-model layout coverage audit failed.' }
# Recovery must start successfully and preserve original files in a verified backup.
$badRoot = Join-Path $testRoot 'rejected-startup'
New-Item -ItemType Directory -Path $badRoot | Out-Null
$badSettings = Join-Path $badRoot 'settings.ini'
$badBindings = Join-Path $badRoot 'bindings.ini'
[IO.File]::WriteAllText($badSettings, "[Main]`r`nPollingMs=3`r`n")
[IO.File]::WriteAllText($badBindings, "[Pad1_Axes]`r`nLX_Plus=65543`r`n")
$beforeSettings = (Get-FileHash -LiteralPath $badSettings).Hash
$beforeBindings = (Get-FileHash -LiteralPath $badBindings).Hash
$quotedBadRoot = '"' + $badRoot + '"'
$rejected = Start-Process -FilePath $exe -ArgumentList @('--halljoy-test-data-root', $quotedBadRoot,
    '--halljoy-test-legacy-root', $quotedBadRoot, '--halljoy-test-forbid-backend-init',
    '--halljoy-test-profile-startup-only') -WindowStyle Hidden -PassThru
if (-not $rejected.WaitForExit(30000)) {
    Stop-Process -Id $rejected.Id
    throw 'Rejected startup did not exit.'
}
if ($rejected.ExitCode -ne 0 -or (Get-FileHash -LiteralPath $badBindings).Hash -ne $beforeBindings) {
    throw 'Recovery failed to start or changed original legacy bindings.'
}
$recoverySettings = @(Get-ChildItem -LiteralPath (Join-Path $badRoot '.internal/ProfileRecovery') -Recurse -Filter settings.ini)
if ($recoverySettings.Count -ne 1 -or (Get-FileHash $recoverySettings[0].FullName).Hash -ne $beforeSettings) {
    throw 'Original settings were not preserved exactly.'
}
Write-Output 'RECOVERY_STARTUP_PRESERVES_FILES=PASS'
& python (Join-Path $root 'tools/test_profile_startup_recovery.py') --exe $exe
if ($LASTEXITCODE -ne 0) { throw 'Startup recovery regression tests failed.' }
