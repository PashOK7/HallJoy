# Shared gate for the Windows development and distribution images.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Candidate)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
# Run only this isolated gate inside the shared job. The publisher must stay outside.
if (-not $env:HALLJOY_BUILD_CPU_JOB) {
    $gateArgs = @('-Candidate', $Candidate)
    & python (Join-Path $PSScriptRoot 'build_cpu_budget.py') --run powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File $PSCommandPath @gateArgs
    if ($LASTEXITCODE -ne 0) { throw "Budgeted test gate failed ($LASTEXITCODE): $PSCommandPath" }
    return
}
$imageChecks = @(
    '--halljoy-rust-mapping-self-test', '--halljoy-require-full-catalog', '--halljoy-require-k4-onboard',
    '--halljoy-keychron-stock-self-test', '--halljoy-test-keychron-far', '--halljoy-test-wooting-rust', '--halljoy-test-drunkdeer-rust',
    '--halljoy-test-razer-rust', '--halljoy-test-nuphy-rust', '--halljoy-test-madlions-rust',
    '--halljoy-spark-su75-self-test', '--halljoy-test-sayo-rust',
    '--halljoy-fun68-3091-self-test', '--halljoy-mg75s-self-test', '--halljoy-fun87-he-self-test',
    '--halljoy-fun60-pro-rf-self-test',
    '--halljoy-hator65-wired-self-test', '--halljoy-jedel-kl166-self-test', '--halljoy-fun60-max-rf-self-test',
    '--halljoy-ace68iii-self-test', '--halljoy-mchose-gt75-self-test', '--halljoy-ace60-self-test',
    '--halljoy-furycube-m30he-self-test', '--halljoy-madlions-nano68-self-test',
    '--halljoy-apex-gen3-usb-self-test', '--halljoy-apex-mini-usb-self-test', '--halljoy-apex-mini-radio-self-test',
    '--halljoy-test-rust-matrix-frames', '--halljoy-aula-win68-self-test', '--halljoy-na87-native-self-test',
    '--halljoy-test-rust-travel-reports', '--halljoy-akko-tac75-self-test', '--halljoy-akko-tac75-ry-self-test',
    '--halljoy-test-rust-stream-reports', '--halljoy-support-self-test',
    '--halljoy-mini60-self-test', '--halljoy-shark-self-test', '--halljoy-boom68-self-test',
    '--halljoy-test-keychron-onboard-frames', '--halljoy-k4-depth-session-self-test', '--halljoy-require-no-uap', '--halljoy-test-midi-rust',
    '--halljoy-test-rust-resize', '--halljoy-test-rust-page-cache',
    '--halljoy-test-rust-ui', '--halljoy-akko-5075-v3-self-test', '--halljoy-akko-5075-v5-self-test',
    '--halljoy-akko-5075-v5-tmr-self-test', '--halljoy-m1-v5-tmr-self-test', '--halljoy-he80-self-test',
    '--halljoy-magcore87-self-test', '--halljoy-redsquare-probe-self-test',
    '--halljoy-verify-embedded-vigem-installer', '--halljoy-test-rust-licenses',
    '--halljoy-test-typing-guard', '--halljoy-test-crash-report', '--halljoy-test-profile-transactions'
)
# The MIDI CLI returns an error on an incomplete feature build. Check the
# actual imports too, so a missing command cannot silently pass as a no-op.
$bytes = [IO.File]::ReadAllBytes($candidate)
$image = [Text.Encoding]::ASCII.GetString($bytes)
$productionWideStrings = [Text.Encoding]::Unicode.GetString($bytes)
foreach ($forbiddenDiagnosticMarker in @(
    'HallJoyStabilityTrace.log',
    'HallJoyStabilityTrace.previous.log',
    'HallJoyDiagnostic.log',
    'matrix.health',
    'matrix.activity',
    'matrix.session_summary',
    'matrix.coverage',
    'ten_key_gate=1',
    'HallJoyProviderV2Qualification.txt'
)) {
    if ($image.Contains($forbiddenDiagnosticMarker) -or $productionWideStrings.Contains($forbiddenDiagnosticMarker)) {
        throw "Production image contains isolated Aula diagnostic telemetry: $forbiddenDiagnosticMarker"
    }
}
foreach ($requiredMarker in @(
    'HallJoyCrash.txt',
    'ViGEmBus_1.22.0_x64_x86_arm64.exe',
    'Install ViGEmBus 1.22.0 (recommended)',
    'No download is required.',
    '--halljoy-typing-guard'
)) {
    if (-not ($image.Contains($requiredMarker) -or $productionWideStrings.Contains($requiredMarker))) {
        throw "Required production string missing: $requiredMarker"
    }
}
$bytes = $null
$productionWideStrings = $null
foreach ($symbol in 'midiOutGetNumDevs','midiOutOpen','midiOutShortMsg','midiOutClose') {
    if (-not $image.Contains($symbol)) { throw "Required WinMM entry point missing: $symbol" }
}
$image = $null
# Require positive evidence from the invoked image. Unknown options or stale
# no-op test stubs must not satisfy the gate by returning zero.
$expectedReceipts = @{
    '--halljoy-require-full-catalog' = 'HALLJOY_CATALOG=PASS'
    '--halljoy-require-no-uap' = 'NATIVE_IMAGE=PASS'
    '--halljoy-test-rust-resize' = 'HALLJOY_RESIZE=PASS dpi=96,120,144,192 frames=28'
    '--halljoy-test-rust-page-cache' = 'HALLJOY_PAGE_CACHE=PASS atlas=1 geometry=1 lifetime=1'
    '--halljoy-test-rust-ui' = @('HALLJOY_UI=PASS', 'HALLJOY_PAGE_TRANSITION=PASS hz=60,240')
    '--halljoy-test-midi-rust' = 'HALLJOY_MIDI=PASS'
    '--halljoy-verify-embedded-vigem-installer' = 'EMBEDDED_VIGEM=PASS'
    '--halljoy-test-rust-licenses' = 'HALLJOY_LEGAL_VIEWER=PASS'
    '--halljoy-test-crash-report' = 'CRASH_REPORT=PASS isolated=1'
    '--halljoy-test-typing-guard' = 'TYPING_GUARD=PASS cases=8 hardware_opened=0'
    '--halljoy-test-profile-transactions' = @('PROFILE_ATOMIC=PASS failure_stages=5', 'PROFILE_BINDING_CURVES=PASS', 'PROFILE_SWITCH=PASS rollback=1 layout=1 midi_only=1')
}
foreach ($argument in $imageChecks) {
    $start = [Diagnostics.ProcessStartInfo]::new($candidate, $argument)
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $test = [Diagnostics.Process]::Start($start)
    try {
        $output = $test.StandardOutput.ReadToEndAsync()
        if (-not $test.WaitForExit(30000)) {
            $test.Kill()
            if (-not $test.WaitForExit(5000)) { throw "Rust mapping check did not stop: $argument" }
            throw "Rust mapping check timed out: $argument"
        }
        $report = $output.GetAwaiter().GetResult()
        if ($test.ExitCode -ne 0) {
            throw "Rust mapping check failed: $argument ($($test.ExitCode)) $report"
        }
        if ($report -notmatch '(?m)\b[A-Z][A-Z0-9_]*=PASS\b') {
            throw "Check returned no passing receipt: $argument $report"
        }
        if ($expectedReceipts.ContainsKey($argument)) {
            foreach ($receipt in $expectedReceipts[$argument]) {
                if (-not $report.Contains($receipt)) { throw "Missing $receipt for $argument" }
            }
        }
    } finally {
        $test.Dispose()
    }
}
Write-Output "RUST_IMAGE_TESTS=PASS cases=$($imageChecks.Count) MIDI=enabled"
& python (Join-Path $PSScriptRoot 'check_tester_delivery.py') --exe $candidate --jobs 1
if ($LASTEXITCODE -ne 0) { throw 'Tester admission end-to-end gate failed; running HallJoy was not touched.' }

& python (Join-Path $PSScriptRoot 'verify_embedded_licenses.py') $candidate --without-uap --rust-desktop
if ($LASTEXITCODE -ne 0) { throw 'Embedded legal resources verification failed.' }

& python (Join-Path $PSScriptRoot 'check_overlay_rust.py') --exe $candidate
if ($LASTEXITCODE -ne 0) { throw 'Input Overlay verification failed.' }

& python (Join-Path $PSScriptRoot 'check_app_layouts.py') --exe $candidate
if ($LASTEXITCODE -ne 0) { throw 'Application layout verification failed.' }

& python (Join-Path $PSScriptRoot 'test_profile_startup_recovery.py') --exe $candidate
if ($LASTEXITCODE -ne 0) { throw 'Profile startup and recovery verification failed.' }
