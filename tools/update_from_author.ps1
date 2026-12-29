# Merge the author's current main into the checked out branch. The branch is
# never rebased or pushed. If files conflict, everything is put back.
[CmdletBinding()]
param([switch]$CheckOnly)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$AuthorUrl = 'https://github.com/PashOK7/HallJoy.git'
$AuthorMain = 'refs/remotes/upstream/main'

function Invoke-Git([string[]]$Arguments, [string]$Problem) {
    $output = @(& git @Arguments)
    if ($LASTEXITCODE -ne 0) { throw $Problem }
    return $output
}

function Test-Unfinished {
    foreach ($name in @('rebase-merge', 'rebase-apply', 'MERGE_HEAD', 'CHERRY_PICK_HEAD', 'REVERT_HEAD')) {
        if (Test-Path -LiteralPath (& git rev-parse --git-path $name)) { return $true }
    }
    return $false
}

$conflicts = @()
Push-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
try {
    if (-not (Get-Command git -ErrorAction SilentlyContinue)) { throw 'Git is not installed.' }
    if (Test-Unfinished) { throw 'Another merge or rebase is not finished. Run "git status" first.' }
    $branch = & git symbolic-ref --quiet --short HEAD
    if ($LASTEXITCODE -ne 0) { throw 'No branch is checked out.' }
    if (Invoke-Git @('status', '--porcelain', '--untracked-files=no') 'Could not read the Git status.') {
        throw 'There are uncommitted changes. Commit them first.'
    }
    $url = & git config --get remote.upstream.url
    if (-not $url) { throw "The author's repository is not set. Run: git remote add upstream $AuthorUrl" }
    if (($url -replace '\.git$', '') -ne ($AuthorUrl -replace '\.git$', '')) {
        throw "The upstream remote is $url, expected $AuthorUrl"
    }

    $null = Invoke-Git @('fetch', '--no-tags', 'upstream', "+refs/heads/main:$AuthorMain") 'Could not download from GitHub.'
    $new = @(Invoke-Git @('log', '--format=  %h %s', "HEAD..$AuthorMain") 'Could not compare the branches.')
    if ($new.Count -eq 0) { Write-Output "$branch already contains everything from the author."; return }
    Write-Output "New commits from the author: $($new.Count)"
    $new | Select-Object -First 20 | Write-Output
    if ($CheckOnly) { return }

    & git merge --no-edit $AuthorMain
    if ($LASTEXITCODE -ne 0) {
        $conflicts = @(& git diff --name-only --diff-filter=U)
        if (Test-Unfinished) {
            $null = Invoke-Git @('merge', '--abort') 'Could not undo the merge. Run "git status".'
        }
        if ($conflicts.Count -eq 0) { throw 'Git could not merge. See its message above.' }
        throw "$($conflicts.Count) files conflict:"
    }
    Write-Output "Merged into $branch. Nothing was pushed."
    Write-Output 'Next: command\Test.cmd quick, then BUILD.cmd.'
    Write-Output "If both pass: git push origin $branch"
} catch {
    Write-Host "Not updated. $($_.Exception.Message)" -ForegroundColor Red
    if ($conflicts.Count -gt 0) {
        $conflicts | ForEach-Object { Write-Host "  $_" }
        Write-Host 'Your branch is unchanged. To resolve them, run: git merge upstream/main'
    }
    exit 1
} finally {
    Pop-Location
}
