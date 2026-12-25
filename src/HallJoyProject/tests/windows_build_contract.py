"""Resolve the production entry, compiler and exact-image checks as one chain."""
from pathlib import Path

TOOLS = Path(__file__).resolve().parents[3] / "tools"


def script(name: str) -> str:
    return (TOOLS / name).read_text(encoding="utf-8-sig")


def desktop_pipeline() -> str:
    full = script("build.ps1")
    dev = script("build_rust_mapping.ps1")
    release = script("build_release.ps1")
    image = script("test_rust_image.ps1")
    for entry in full, dev:
        assert "& (Join-Path $PSScriptRoot 'build_release.ps1')" in entry
        assert 'publish_halljoy_build.ps1' not in entry
        assert '--run $msbuild' not in entry
    assert "-PythonPath $buildEnvironment.PythonPath -RunNativeChecks" in full
    assert r"$manifest = Join-Path $root 'src\HallJoyWindows\Cargo.toml'" in release
    assert "test_rust_image.ps1') -Candidate $candidate" in release
    assert "publish_halljoy_build.ps1') -CandidatePath $candidate" in release
    assert release.index("--run cargo build --locked --release") < release.index(
        "test_rust_image.ps1") < release.index("publish_halljoy_build.ps1")
    assert "--manifest-path $manifest --bin HallJoy" in release
    assert "$candidateHash -ne $sourceHash" in release
    assert "-ExpectedCandidateHash $candidateHash -ExpectedTargetHash $installedBefore" in release
    assert "foreach ($argument in $imageChecks)" in image
    assert "if ($test.ExitCode -ne 0)" in image
    assert "$expectedReceipts.ContainsKey($argument)" in image
    return "\n".join((full, dev, release, image))
