[CmdletBinding()]
param([string]$PythonPath)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path -Parent $PSScriptRoot
. (Join-Path $PSScriptRoot 'build_environment.ps1')
$null = Initialize-HallJoyBuildEnvironment -PythonPath $PythonPath
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw 'Cargo is required for the Rust mapping build.' }

$project = Join-Path $root 'src\HallJoyProject\HallJoy\HallJoy.vcxproj'
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$msbuild = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -find 'MSBuild\**\Bin\amd64\MSBuild.exe' | Select-Object -First 1
if (-not $msbuild) { throw 'MSBuild x64 was not found.' }

$directory = Join-Path $root 'build\bin\RustMapping\Release\x64'
$exe = Join-Path $directory 'HallJoy.exe'
$close = Join-Path $PSScriptRoot 'close_project_halljoy.ps1'
$publish = Join-Path $PSScriptRoot 'publish_halljoy_build.ps1'
$backupDir = Join-Path $root '.local\backups\RustMapping'

function Restore-Window($previous) {
    if (-not $previous.WasRunning) { return }
    $current = & $close -TargetPath $exe -InspectOnly
    if ($current.WasRunning) { return }
    $process = Start-Process -FilePath $exe -WorkingDirectory $directory -WindowStyle $previous.WindowStyle -PassThru
    if ($process.WaitForExit(1000)) { throw "HallJoy exited during restart ($($process.ExitCode))." }
}

$mutex = [Threading.Mutex]::new($false, 'Local\HallJoy.RustMappingBuild')
$ownsMutex = $false
try {
    try { $ownsMutex = $mutex.WaitOne(0) }
    catch [Threading.AbandonedMutexException] { $ownsMutex = $true }
    if (-not $ownsMutex) { throw 'The Rust working build is already in progress.' }

    $previous = & $close -TargetPath $exe -InspectOnly
    $backup = $null
    $oldHash = $null
    if (Test-Path -LiteralPath $exe -PathType Leaf) {
        $null = New-Item -ItemType Directory -Path $backupDir -Force
        $backup = Join-Path $backupDir ('HallJoy-' + [guid]::NewGuid().ToString('N') + '.exe.bak')
        $oldHash = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
        Copy-Item -LiteralPath $exe -Destination $backup
        if ((Get-FileHash -LiteralPath $backup -Algorithm SHA256).Hash -ne $oldHash) {
            throw 'The working EXE backup differs from the original.'
        }
    }

    $buildStarted = $false
    try {
        $null = & $close -TargetPath $exe
        $buildStarted = $true
        & python (Join-Path $PSScriptRoot 'build_cpu_budget.py') --run $msbuild $project /m /p:Configuration=Release /p:Platform=x64 /p:HallJoyMad68ProRNative=true /p:HallJoyKeychronOnboardExperimental=true /p:HallJoyRustMapping=true /p:HallJoyRustUiDefault=true /p:HallJoyMidi=true /verbosity:minimal /nologo
        if ($LASTEXITCODE -ne 0) { throw 'Rust mapping build failed.' }

        $imageChecks = @(
            '--halljoy-rust-mapping-self-test', '--halljoy-require-full-catalog', '--halljoy-require-k4-onboard',
            '--halljoy-test-keychron-far', '--halljoy-test-wooting-rust', '--halljoy-test-drunkdeer-rust',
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
            '--halljoy-test-keychron-onboard-frames', '--halljoy-require-no-uap', '--halljoy-test-midi-rust',
            '--halljoy-test-rust-ui'
        )
        foreach ($argument in $imageChecks) {
            $start = [Diagnostics.ProcessStartInfo]::new($exe, $argument)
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
        & python (Join-Path $PSScriptRoot 'verify_embedded_licenses.py') $exe --without-uap
        if ($LASTEXITCODE -ne 0) { throw 'Embedded legal resources verification failed.' }

        & python (Join-Path $PSScriptRoot 'check_overlay_rust.py') --exe $exe
        if ($LASTEXITCODE -ne 0) { throw 'Input Overlay verification failed.' }
        Restore-Window $previous
        Write-Output "RUST_MAPPING_IMAGE=PASS exe=$exe"
    } catch {
        $failure = $_
        if ($buildStarted -and $backup) {
            if ((Get-FileHash -LiteralPath $backup -Algorithm SHA256).Hash -ne $oldHash) {
                throw "Restore failed because the working EXE backup changed. Original failure: $failure"
            }
            & $publish -CandidatePath $backup -TargetPath $exe
        } elseif ($buildStarted -and (Test-Path -LiteralPath $exe -PathType Leaf)) {
            $null = & $close -TargetPath $exe
            $null = New-Item -ItemType Directory -Path $backupDir -Force
            $failed = Join-Path $backupDir ('HallJoy-' + [guid]::NewGuid().ToString('N') + '.failed.exe.bak')
            Move-Item -LiteralPath $exe -Destination $failed
        }
        Restore-Window $previous
        throw $failure
    }
} finally {
    if ($ownsMutex) { $mutex.ReleaseMutex() }
    $mutex.Dispose()
}
