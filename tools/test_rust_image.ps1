# Shared gate for the Windows development and distribution images.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Candidate)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$imageChecks = @(
    '--halljoy-rust-mapping-self-test', '--halljoy-require-full-catalog', '--halljoy-require-k4-onboard',
    '--halljoy-keychron-stock-self-test', '--halljoy-test-wooting-rust', '--halljoy-test-drunkdeer-rust',
    '--halljoy-test-razer-rust', '--halljoy-test-nuphy-rust', '--halljoy-test-madlions-rust',
    '--halljoy-spark-su75-self-test', '--halljoy-test-sayo-rust',
    '--halljoy-fun68-3091-self-test', '--halljoy-mg75s-self-test', '--halljoy-fun87-he-self-test',
    '--halljoy-hator65-wired-self-test', '--halljoy-jedel-kl166-self-test', '--halljoy-fun60-max-rf-self-test',
    '--halljoy-ace68iii-self-test', '--halljoy-mchose-gt75-self-test', '--halljoy-ace60-self-test',
    '--halljoy-furycube-m30he-self-test', '--halljoy-madlions-nano68-self-test',
    '--halljoy-apex-gen3-usb-self-test', '--halljoy-apex-mini-usb-self-test', '--halljoy-apex-mini-radio-self-test',
    '--halljoy-test-rust-matrix-frames', '--halljoy-aula-win68-self-test', '--halljoy-na87-native-self-test',
    '--halljoy-test-rust-travel-reports', '--halljoy-akko-tac75-self-test',
    '--halljoy-test-rust-stream-reports', '--halljoy-support-self-test',
    '--halljoy-mini60-self-test', '--halljoy-shark-self-test', '--halljoy-boom68-self-test',
    '--halljoy-test-keychron-onboard-frames', '--halljoy-k4-depth-session-self-test', '--halljoy-require-no-uap', '--halljoy-test-midi-rust',
    '--halljoy-test-rust-ui', '--halljoy-akko-5075-v3-self-test', '--halljoy-akko-5075-v5-self-test',
    '--halljoy-m1-v5-tmr-self-test', '--halljoy-he80-self-test',
    '--halljoy-magcore87-self-test', '--halljoy-redsquare-probe-self-test',
    '--halljoy-verify-embedded-vigem-installer'
)
# The MIDI CLI returns an error on an incomplete feature build. Check the
# actual imports too, so a missing command cannot silently pass as a no-op.
$image = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($candidate))
foreach ($symbol in 'midiOutGetNumDevs','midiOutOpen','midiOutShortMsg','midiOutClose') {
    if (-not $image.Contains($symbol)) { throw "Required WinMM entry point missing: $symbol" }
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
        if ($test.ExitCode -ne 0) {
            throw "Rust mapping check failed: $argument ($($test.ExitCode)) $($output.GetAwaiter().GetResult())"
        }
    } finally {
        $test.Dispose()
    }
}
Write-Output "RUST_IMAGE_TESTS=PASS cases=$($imageChecks.Count) MIDI=enabled"
& python (Join-Path $PSScriptRoot 'check_tester_delivery.py') --exe $candidate --jobs 3
if ($LASTEXITCODE -ne 0) { throw 'Tester admission end-to-end gate failed; running HallJoy was not touched.' }

& python (Join-Path $PSScriptRoot 'verify_embedded_licenses.py') $candidate --without-uap
if ($LASTEXITCODE -ne 0) { throw 'Embedded legal resources verification failed.' }

& python (Join-Path $PSScriptRoot 'check_overlay_rust.py') --exe $candidate
if ($LASTEXITCODE -ne 0) { throw 'Input Overlay verification failed.' }
