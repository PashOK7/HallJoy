[CmdletBinding()]
param([string]$PythonPath)
# After BUILD.cmd: refresh build\HallJoy.exe and build\HallJoy-setup.exe from the
# verified build\bin\Release\x64\HallJoy.exe, so the build root always holds the
# current application and installer. Each file is replaced atomically; on any
# failure the previous file stays in place.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path -Parent $PSScriptRoot
$buildRoot = Join-Path $root 'build'
$source = Join-Path $root 'build\bin\Release\x64\HallJoy.exe'

function Publish-File([string]$From, [string]$To) {
    $temporary = $To + '.new'
    Copy-Item -LiteralPath $From -Destination $temporary -Force
    try {
        Move-Item -LiteralPath $temporary -Destination $To -Force
    } catch {
        Remove-Item -LiteralPath $temporary -Force -ErrorAction SilentlyContinue
        throw "Cannot replace $To. Close it if it is running, then run BUILD.cmd again. $($_.Exception.Message)"
    }
    $hash = (Get-FileHash -LiteralPath $To -Algorithm SHA256).Hash.ToLowerInvariant()
    Write-Output ("Published {0}  sha256={1}" -f $To, $hash)
}

if (-not (Test-Path -LiteralPath $source -PathType Leaf)) {
    throw "Build output is missing: $source"
}

# 1. The application: same bytes as the verified build output.
Publish-File $source (Join-Path $buildRoot 'HallJoy.exe')

# 2. The installer, packaged from that exact EXE into a new package folder.
$package = Join-Path $buildRoot ('packages\windows-' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '-' +
    [guid]::NewGuid().ToString('N').Substring(0, 8))
$installerArgs = @{ OutputDirectory = $package }
if ($PythonPath) { $installerArgs.PythonPath = $PythonPath }
try {
    & (Join-Path $PSScriptRoot 'build_windows_installer.ps1') @installerArgs
} catch {
    throw "Installer packaging failed; build\HallJoy.exe is updated, build\HallJoy-setup.exe is unchanged. $($_.Exception.Message)"
}
$setup = @(Get-ChildItem -LiteralPath $package -Filter '*-Windows-x64-setup.exe' -File)
if ($setup.Count -ne 1) {
    throw "Expected one *-Windows-x64-setup.exe in $package, found $($setup.Count)."
}
Publish-File $setup[0].FullName (Join-Path $buildRoot 'HallJoy-setup.exe')
