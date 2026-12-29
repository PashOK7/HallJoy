[CmdletBinding()]
param([string]$PythonPath, [switch]$RunNativeChecks)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path -Parent $PSScriptRoot
. (Join-Path $PSScriptRoot 'build_environment.ps1')
$null = Initialize-HallJoyBuildEnvironment -PythonPath $PythonPath
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw 'Cargo is required to build the Windows application.' }
if ($env:HALLJOY_BUILD_CPU_JOB) { throw 'Run this entry outside the compiler job. It launches budgeted workers and may restore the user application.' }

function Get-HallJoyImageHash([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path)) { return 'absent' }
    $item = Get-Item -LiteralPath $Path
    if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Expected a normal executable file at $Path"
    }
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash
}

$budget = Join-Path $root 'tools/build_cpu_budget.py'
$triple = 'x86_64-pc-windows-msvc'
$objects = Join-Path $root 'build\obj\HallJoyWindows'
$binary = Join-Path $objects "$triple\release\HallJoy.exe"
$manifest = Join-Path $root 'src\HallJoyWindows\Cargo.toml'
$core = Join-Path $root 'src\HallJoyRust\Cargo.toml'
$candidateDir = Join-Path $root 'build\obj\ReleaseCandidate\x64'
$candidate = Join-Path $candidateDir 'HallJoy.exe'
$target = Join-Path $root 'build\bin\Release\x64\HallJoy.exe'
$mutex = [Threading.Mutex]::new($false, 'Local\HallJoy.RustMappingBuild')
$ownsMutex = $false
Push-Location -LiteralPath $root
try {
    try { $ownsMutex = $mutex.WaitOne(0) }
    catch [Threading.AbandonedMutexException] { $ownsMutex = $true }
    if (-not $ownsMutex) { throw 'A HallJoy build is already in progress.' }
    $installedBefore = Get-HallJoyImageHash $target
    $stageBefore = Get-HallJoyImageHash $candidate
    & python -B (Join-Path $root 'tools/language_packs.py')
    if ($LASTEXITCODE -ne 0) { throw 'Interface language check failed.' }
    & python (Join-Path $root 'tools/check_regression_contracts.py')
    if ($LASTEXITCODE -ne 0) { throw 'Required regression coverage is missing; running HallJoy was not touched.' }
    $dependencyLock = Get-Content -LiteralPath (Join-Path $root 'tools/dependency-lock.json') -Raw | ConvertFrom-Json
    $vigemInstallerSpec = $dependencyLock.runtimeDependencies.vigemBus
    $vigemInstaller = Join-Path $root ([string]$vigemInstallerSpec.installerPath).Replace('/', '\')
    $vigemInstallerExpectedSize = [long]$vigemInstallerSpec.installerSize
    $vigemInstallerExpectedSha256 = [string]$vigemInstallerSpec.installerSha256
    $vigemInstallerInfo = Get-Item -LiteralPath $vigemInstaller
    $vigemInstallerHash = (Get-FileHash -LiteralPath $vigemInstaller -Algorithm SHA256).Hash
    if ($vigemInstallerInfo.Length -ne $vigemInstallerExpectedSize -or
        $vigemInstallerHash -ne $vigemInstallerExpectedSha256) {
        throw "Embedded ViGEmBus installer preflight failed. Size=$($vigemInstallerInfo.Length), SHA-256=$vigemInstallerHash"
    }
    $vigemInstallerSignature = Get-AuthenticodeSignature -LiteralPath $vigemInstaller
    if ($vigemInstallerSignature.Status -ne 'Valid' -or
        -not $vigemInstallerSignature.SignerCertificate -or
        $vigemInstallerSignature.SignerCertificate.Subject -notmatch 'CN=Nefarius Software Solutions e\.U\.') {
        throw "Embedded ViGEmBus installer signature is not the pinned publisher signature. Status=$($vigemInstallerSignature.Status)"
    }
    Write-Host "Embedded ViGEmBus installer: exact hash and Nefarius signature verified." -ForegroundColor DarkGray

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

    if ($RunNativeChecks) {
        & python $budget --run cargo test --locked --target $triple --target-dir $objects --manifest-path $core --features portable-hid-catalog -- --test-threads=1
        if ($LASTEXITCODE -ne 0) { throw 'Rust protocol or mapping tests failed before replacement.' }
        & python $budget --run cargo test --locked --target $triple --target-dir $objects --manifest-path $manifest --bin HallJoy -- --test-threads=1
        if ($LASTEXITCODE -ne 0) { throw 'Rust application tests failed before replacement.' }
    }

    # The production image is the desktop bin in the locked Windows manifest.
    # Neither the reference MSBuild project nor a preview window is an input.
    try {
        # Windows PowerShell wraps Cargo progress on stderr as ErrorRecord.
        # Inspect the actual exit code and the diagnostics, including cached warnings.
        $ErrorActionPreference = 'Continue'
        $buildOutput = @(& python $budget --run cargo build --locked --release --color never --target $triple --target-dir $objects --manifest-path $manifest --bin HallJoy 2>&1)
        $buildExitCode = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = 'Stop'
    }
    $buildOutput | ForEach-Object { Write-Host ([string]$_) }
    if ($buildExitCode -ne 0) { throw "HallJoy build failed: $buildExitCode" }
    $productionWarnings = @($buildOutput | Where-Object { [string]$_ -match '(?:^\s*warning(?:\[[^]]+\])?:|:\s*warning (?:C|LNK)\d+:)' })
    if ($productionWarnings.Count -ne 0) {
        throw 'Unexpected production compiler/linker warnings were emitted.'
    }

    $depfile = [IO.Path]::ChangeExtension($binary, '.d')
    & python (Join-Path $PSScriptRoot 'check_shared_app.py') --windows $depfile
    if ($LASTEXITCODE -ne 0) { throw 'The Windows desktop is missing shared modules or contains reference code.' }
    $expectedVersion = (Get-Content -LiteralPath (Join-Path $root 'src\HallJoyApp\VERSION') -Raw).Trim()
    $versionInfo = (Get-Item -LiteralPath $binary).VersionInfo
    if ($versionInfo.FileVersion -ne $expectedVersion -or $versionInfo.ProductVersion -ne $expectedVersion) {
        throw 'PE file or product version does not match the shared application.'
    }
    $sourceHash = (Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash
    if ((Get-HallJoyImageHash $candidate) -ne $stageBefore) {
        throw 'Staged image changed during compilation.'
    }
    if ($stageBefore -ne $sourceHash) {
        $null = New-Item -ItemType Directory -Path $candidateDir -Force
        $pending = Join-Path $candidateDir ('.rust-' + [guid]::NewGuid().ToString('N') + '.pending')
        try {
            [IO.File]::Copy($binary, $pending, $false)
            if ((Get-FileHash -LiteralPath $pending -Algorithm SHA256).Hash -ne $sourceHash -or
                (Get-HallJoyImageHash $candidate) -ne $stageBefore) {
                throw 'Rust image changed during staging.'
            }
            if ($stageBefore -eq 'absent') { [IO.File]::Move($pending, $candidate) }
            else {
                $previous = $pending + '.previous'
                [IO.File]::Replace($pending, $candidate, $previous)
                if ((Get-FileHash -LiteralPath $previous).Hash -ne $stageBefore) {
                    throw "Concurrent update of the staging area. Saved the other image at $previous"
                }
                Remove-Item -LiteralPath $previous
            }
        } finally {
            if (Test-Path -LiteralPath $pending) { Remove-Item -LiteralPath $pending }
        }
    }
    $candidateHash = (Get-FileHash -LiteralPath $candidate -Algorithm SHA256).Hash
    if ($candidateHash -ne $sourceHash) { throw 'Staging changed the compiled image.' }
    $phase = [Diagnostics.Stopwatch]::StartNew()
    if ($RunNativeChecks) {
        # The reference simulator exercises historical profile transactions.
        # Check current Supported layouts against the exact image being shipped.
        & (Join-Path $PSScriptRoot 'run_profile_transaction_tests.ps1') -RustImage $candidate
    }
    & (Join-Path $PSScriptRoot 'test_rust_image.ps1') -Candidate $candidate
    Write-Output ('CANDIDATE_GATE wall_s={0:F2}' -f $phase.Elapsed.TotalSeconds)
    if ((Get-FileHash -LiteralPath $candidate -Algorithm SHA256).Hash -ne $candidateHash) {
        throw 'Candidate changed during release verification.'
    }
    & (Join-Path $PSScriptRoot 'publish_halljoy_build.ps1') -CandidatePath $candidate -TargetPath $target -ExpectedCandidateHash $candidateHash -ExpectedTargetHash $installedBefore
    # The copy to start: always the newest verified build, directly in build/.
    & (Join-Path $PSScriptRoot 'publish_halljoy_build.ps1') -CandidatePath $candidate -TargetPath (Join-Path $root 'build\HallJoy.exe') -ExpectedCandidateHash $candidateHash
    if ((Get-HallJoyImageHash $target) -ne $candidateHash) { throw 'Installed image differs from the verified Rust image.' }
    Write-Output "RUST_DESKTOP=PASS sha256=$candidateHash exe=$target"
} finally {
    if ($ownsMutex) { $mutex.ReleaseMutex() }
    $mutex.Dispose()
    Pop-Location
}
