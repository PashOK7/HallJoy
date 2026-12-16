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

$candidateDir = Join-Path $root 'build\obj\RustMapping\Release\x64'
$candidate = Join-Path $candidateDir 'HallJoy.exe'
$target = Join-Path $root 'build\bin\Release\x64\HallJoy.exe'
$publish = Join-Path $PSScriptRoot 'publish_halljoy_build.ps1'

$mutex = [Threading.Mutex]::new($false, 'Local\HallJoy.RustMappingBuild')
$ownsMutex = $false
try {
    try { $ownsMutex = $mutex.WaitOne(0) }
    catch [Threading.AbandonedMutexException] { $ownsMutex = $true }
    if (-not $ownsMutex) { throw 'The Rust working build is already in progress.' }

    # Build and test a separate image while the installed application keeps running.
    & python (Join-Path $PSScriptRoot 'build_cpu_budget.py') --run $msbuild $project /m /p:Configuration=Release /p:Platform=x64 /p:HallJoyMad68ProRNative=true /p:HallJoyKeychronOnboardExperimental=true /p:HallJoyRustMapping=true /p:HallJoyRustUiDefault=true /p:HallJoyMidi=true "/p:OutDir=$candidateDir\" /verbosity:minimal /nologo
    if ($LASTEXITCODE -ne 0) { throw 'Rust mapping build failed before replacement.' }

    $candidateHash = (Get-FileHash -LiteralPath $candidate -Algorithm SHA256).Hash
    & (Join-Path $PSScriptRoot 'test_rust_image.ps1') -Candidate $candidate
    if ((Get-FileHash -LiteralPath $candidate -Algorithm SHA256).Hash -ne $candidateHash) {
        throw 'Rust candidate changed during image checks.'
    }
    & $publish -CandidatePath $candidate -TargetPath $target
    Write-Output "RUST_MAPPING_IMAGE=PASS exe=$target"
} finally {
    if ($ownsMutex) { $mutex.ReleaseMutex() }
    $mutex.Dispose()
}
