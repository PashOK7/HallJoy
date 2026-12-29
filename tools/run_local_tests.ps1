# Run the checks of BUILD.cmd without replacing HallJoy.exe. A failure does not
# stop the run: one report lists all of them and is ready to paste.
[CmdletBinding()]
param([switch]$Quick)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$MaxLinesPerFailure = 40
$MaxErrorLines = 25
$root = Split-Path -Parent $PSScriptRoot
$logs = Join-Path $root 'build\test-logs'
$report = Join-Path $root 'build\test-report.txt'
$triple = 'x86_64-pc-windows-msvc'
$objects = Join-Path $root 'build\obj\HallJoyWindows'
$image = Join-Path $objects "$triple\release\HallJoy.exe"
$app = Join-Path $root 'src\HallJoyWindows\Cargo.toml'
$core = Join-Path $root 'src\HallJoyRust\Cargo.toml'
$budget = Join-Path $PSScriptRoot 'build_cpu_budget.py'
$results = New-Object System.Collections.Generic.List[object]
[Console]::OutputEncoding = New-Object Text.UTF8Encoding $false

function Get-Failure([string[]]$Lines) {
    # The first errors explain a failure better than the end of the log.
    $errors = @($Lines | Where-Object { $_ -cmatch '(^|\s|:)(error(\[\w+\])?|FAIL(ED)?|panicked)\b|=FAIL\b|FAIL:' } | Select-Object -First $MaxErrorLines)
    $end = @($Lines | Select-Object -Last ($MaxLinesPerFailure - $MaxErrorLines))
    $found = @()
    foreach ($line in $Lines) {
        if ($line -match '^\s*Evidence: (.+HJProfileTest-\w+)\s*$') {
            # These traces name the exact step that failed inside one test.
            $found = @(Get-ChildItem -LiteralPath $Matches[1] -Filter '*-ui-test.txt' -ErrorAction SilentlyContinue | ForEach-Object {
                $name = $_.Name
                Get-Content -LiteralPath $_.FullName | Where-Object { $_ -match '^\w+=0\b' } | ForEach-Object { "${name}: $_" }
            })
        }
    }
    if ($Lines.Count -le $MaxLinesPerFailure) { return @($Lines) + @($found) }
    return @($errors) + @('...') + @($end) + @($found)
}

function Invoke-Check([string]$Name, [string]$Program, [string[]]$Arguments) {
    Write-Host ('{0,-42}' -f $Name) -NoNewline
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $previous = $ErrorActionPreference
    try {
        # Programs report progress on stderr. Only the exit code decides.
        $ErrorActionPreference = 'Continue'
        $lines = @(& $Program @Arguments 2>&1 | ForEach-Object { [string]$_ })
        $code = $LASTEXITCODE
    } catch {
        $lines = @([string]$_)
        $code = 1
    } finally {
        $ErrorActionPreference = $previous
    }
    [IO.File]::WriteAllLines((Join-Path $logs (($Name -replace '\W+', '-') + '.log')), [string[]]$lines)
    $passed = $code -eq 0
    $seconds = [int]$clock.Elapsed.TotalSeconds
    $results.Add([pscustomobject]@{ Name = $Name; Passed = $passed; Seconds = $seconds; Lines = $lines })
    if ($passed) { Write-Host "PASS  $seconds s" -ForegroundColor Green }
    else { Write-Host "FAIL  $seconds s" -ForegroundColor Red }
    return $passed
}

function Skip-Check([string]$Name, [string]$Reason) {
    Write-Host ('{0,-42}SKIP  {1}' -f $Name, $Reason) -ForegroundColor Yellow
    $results.Add([pscustomobject]@{ Name = $Name; Passed = $null; Seconds = 0; Lines = @($Reason) })
}

function Invoke-Script([string]$Name, [string]$Script, [string[]]$Arguments) {
    return Invoke-Check $Name 'powershell.exe' (@('-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass',
        '-File', (Join-Path $PSScriptRoot $Script)) + $Arguments)
}

. (Join-Path $PSScriptRoot 'build_environment.ps1')
$environment = Initialize-HallJoyBuildEnvironment -PythonPath '' -RequireClang:(-not $Quick)
if (-not $Quick -and -not $env:CXX) {
    $env:CXX = Join-Path (Split-Path -Parent $environment.ClangPath) 'clang++.exe'
}
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw 'Cargo is required to run the tests.' }
New-Item -ItemType Directory -Path $logs -Force | Out-Null
$total = [Diagnostics.Stopwatch]::StartNew()
Push-Location -LiteralPath $root
try {
    $null = Invoke-Check 'Project layout' 'python' @('tools/check_project_layout.py')
    $null = Invoke-Check 'Documentation index' 'python' @('tools/project_context.py', '--check')
    $null = Invoke-Check 'Language packs' 'python' @('tools/language_packs.py')
    $null = Invoke-Check 'Network policy' 'python' @('-m', 'unittest', 'discover', '-s', 'tools/tests', '-p', 'test_network_policy.py')
    if (Get-Command cargo-audit -ErrorAction SilentlyContinue) {
        # Downloads the RustSec list. Unmaintained crates are only warnings.
        foreach ($lock in Get-ChildItem -Path 'src\*\Cargo.lock') {
            $null = Invoke-Check "Known vulnerabilities $($lock.Directory.Name)" 'cargo' @('audit', '--file', $lock.FullName)
        }
    } else {
        Skip-Check 'Known vulnerabilities' 'Run: cargo install cargo-audit --locked'
    }
    $native = if ($Quick) { '--static-only' } else { '--require-compiler' }
    $null = Invoke-Check 'Audits and native tests' 'python' @('tools/run_native_backend_checks.py', $native)
    $null = Invoke-Check 'Rust core tests' 'python' @($budget, '--run', 'cargo', 'test', '--locked', '--target', $triple,
        '--target-dir', $objects, '--manifest-path', $core, '--features', 'portable-hid-catalog', '--', '--test-threads=1')
    $null = Invoke-Check 'Rust application tests' 'python' @($budget, '--run', 'cargo', 'test', '--locked', '--target', $triple,
        '--target-dir', $objects, '--manifest-path', $app, '--bin', 'HallJoy', '--', '--test-threads=1')
    if (-not $Quick) {
        $built = Invoke-Check 'HallJoy.exe build' 'python' @($budget, '--run', 'cargo', 'build', '--locked', '--release',
            '--color', 'never', '--target', $triple, '--target-dir', $objects, '--manifest-path', $app, '--bin', 'HallJoy')
        if ($built) {
            $null = Invoke-Script 'Windows profile tests' 'run_profile_transaction_tests.ps1' @('-RustImage', $image)
            $null = Invoke-Script 'Finished program tests' 'test_rust_image.ps1' @('-Candidate', $image)
        } else {
            Skip-Check 'Windows profile tests' 'HallJoy.exe was not built'
            Skip-Check 'Finished program tests' 'HallJoy.exe was not built'
        }
    }
} finally {
    Pop-Location
}

$failed = @($results | Where-Object { $_.Passed -eq $false })
$commit = try { (& git -C $root log -1 --format=%h 2>$null) } catch { 'unknown' }
$text = New-Object System.Collections.Generic.List[string]
$mode = if ($Quick) { 'quick' } else { 'full' }
$text.Add("HALLJOY_TESTS=$(if ($failed.Count) { 'FAIL' } else { 'PASS' }) mode=$mode commit=$commit failed=$($failed.Count) seconds=$([int]$total.Elapsed.TotalSeconds)")
foreach ($result in $results) {
    $state = if ($null -eq $result.Passed) { 'SKIP' } elseif ($result.Passed) { 'PASS' } else { 'FAIL' }
    $text.Add("$state  $($result.Name)  $($result.Seconds) s")
}
foreach ($result in $failed) {
    $text.Add('')
    $text.Add("===== $($result.Name) =====")
    Get-Failure $result.Lines | ForEach-Object { $text.Add($_) }
}
[IO.File]::WriteAllLines($report, $text)
Write-Host ''
$text | ForEach-Object { Write-Host $_ }
Write-Host ''
Write-Host "Report: $report"
Write-Host "Full logs: $logs"
try {
    Set-Clipboard -Value ($text -join "`r`n")
    Write-Host 'The report is in the clipboard. Paste it with Ctrl+V.'
} catch {
    Write-Host 'Could not copy the report. Open the file above.'
}
if ($failed.Count) { exit 1 }
exit 0
