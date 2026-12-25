# Compatibility entry for developers who used the optional Rust mapping build.
# The shared application is now standard. -RunNativeChecks also runs the
# independent reference regressions, without linking the old GUI.
[CmdletBinding()]
param([string]$PythonPath, [switch]$RunNativeChecks)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path -Parent $PSScriptRoot

# The common entry owns the build mutex through its final installation check.
& (Join-Path $PSScriptRoot 'build_release.ps1') -PythonPath $PythonPath -RunNativeChecks:$RunNativeChecks

$candidate = Join-Path $root 'build\obj\ReleaseCandidate\x64\HallJoy.exe'
$target = Join-Path $root 'build\bin\Release\x64\HallJoy.exe'
$candidateHash = (Get-FileHash -LiteralPath $candidate -Algorithm SHA256).Hash
$installedHash = (Get-FileHash -LiteralPath $target -Algorithm SHA256).Hash
if ($installedHash -ne $candidateHash) {
    throw 'Installed HallJoy.exe differs from the checked desktop candidate.'
}
Write-Output "RUST_MAPPING_IMAGE=PASS sha256=$installedHash exe=$target"
