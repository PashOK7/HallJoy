# Put the Linux and macOS packages of the current commit into build/. GitHub
# builds them after a push, see .github/workflows/packages.yml.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$root = Split-Path -Parent $PSScriptRoot
$download = Join-Path $root ('build\obj\packages-' + [guid]::NewGuid().ToString('N'))
Push-Location -LiteralPath $root
try {
    if (-not (Get-Command gh -ErrorAction SilentlyContinue)) {
        throw 'GitHub CLI is missing. Run: winget install GitHub.cli   then: gh auth login'
    }
    $url = & git config --get remote.origin.url
    if ($url -notmatch 'github\.com[/:]([^/]+/[^/]+?)(\.git)?$') { throw "The origin remote is not a GitHub repository: $url" }
    $repository = $Matches[1]
    $commit = & git rev-parse HEAD
    if (& git status --porcelain --untracked-files=no) {
        Write-Warning 'Uncommitted changes are not part of these packages.'
    }

    $json = & gh run list --repo $repository --workflow packages.yml --commit $commit --limit 1 --json databaseId
    if ($LASTEXITCODE -ne 0) { throw 'GitHub did not answer. Check "gh auth status" and that Actions are enabled in the fork.' }
    $runs = @(($json -join '') | ConvertFrom-Json | ForEach-Object { $_ })
    if ($runs.Count -eq 0) { throw 'GitHub has no packages for this commit. Push it first, then try again in a minute.' }
    $run = $runs[0].databaseId

    Write-Output "Waiting for GitHub: https://github.com/$repository/actions/runs/$run"
    & gh run watch $run --repo $repository --exit-status --interval 20
    $failed = $LASTEXITCODE -ne 0
    # One system can fail while the other one is ready.
    & gh run download $run --repo $repository --dir $download
    $files = @(if (Test-Path -LiteralPath $download) { Get-ChildItem -LiteralPath $download -Recurse -File })
    foreach ($file in $files) {
        Copy-Item -LiteralPath $file.FullName -Destination (Join-Path $root 'build') -Force
        # Show when the file arrived, not when GitHub built it.
        (Get-Item -LiteralPath (Join-Path $root "build\$($file.Name)")).LastWriteTime = Get-Date
        Write-Output "Updated: build\$($file.Name)"
    }
    if ($failed) { throw 'A GitHub build failed. Open the address above to see why.' }
    if ($files.Count -eq 0) { throw 'Could not download the packages.' }
} catch {
    Write-Host "Not every package was updated. $($_.Exception.Message)" -ForegroundColor Red
    exit 1
} finally {
    if (Test-Path -LiteralPath $download) { Remove-Item -LiteralPath $download -Recurse }
    Pop-Location
}
