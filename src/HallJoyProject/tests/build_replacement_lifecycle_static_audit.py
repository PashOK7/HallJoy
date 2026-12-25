from pathlib import Path
root = Path(__file__).resolve().parents[3]
project = (root / 'src/HallJoyProject/HallJoy/HallJoy.vcxproj').read_text(encoding='utf-8-sig')
runner = (root / 'tools/run_profile_transaction_tests.ps1').read_text(encoding='utf-8-sig')
build = (root / 'tools/build_release.ps1').read_text(encoding='utf-8-sig')
install = (root / 'tools/publish_halljoy_build.ps1').read_text(encoding='utf-8-sig')
close = (root / 'tools/close_project_halljoy.ps1').read_text(encoding='utf-8-sig')
guard = (root / 'src/HallJoyProject/HallJoy/instance_guard.cpp').read_text(encoding='utf-8-sig')
assert 'close_project_halljoy' not in project and 'close_project_halljoy' not in runner
assert 'ReleaseCandidate' in build
assert build.index('build_cpu_budget.py') < build.index('test_rust_image.ps1') < build.index('publish_halljoy_build.ps1')
from windows_build_contract import desktop_pipeline
pipeline = desktop_pipeline()
assert 'python $budget --run cargo build --locked --release' in build
assert r"src\HallJoyWindows\Cargo.toml" in build
assert '--run $msbuild' not in build and '& cargo' not in build
assert install.index('$ExpectedCandidateHash -and') < install.index('-InspectOnly')
assert install.index('$ExpectedTargetHash -and') < install.index('-InspectOnly')
assert '& $msbuild' not in build # Compilation cannot bypass the shared CPU budget.
assert install.index('Candidate matches installed EXE') < install.index('-InspectOnly')
assert '[IO.File]::Replace($pending, $target, $backup)' in install
assert 'finally {' in install and '$state.WasRunning' in install
assert '[HallJoyBuild.ProcessIdentity]::ImagePath' in close and '[Parameter(Mandatory = $true)][string]$TargetPath' in close
identity = (root / 'tools/halljoy_process_identity.ps1').read_text(encoding='utf-8-sig')
assert 'OpenProcess(0x1000' in identity and 'QueryFullProcessImageName' in identity
assert 'replacement stopped' in close and '$restored.WaitForExit' in install
full = (root / 'tools/build.ps1').read_text(encoding='utf-8-sig')
assert full.index('if ($CheckOnly)') < full.index('build_cpu_budget.py')
image = (root / 'tools/test_rust_image.ps1').read_text(encoding='utf-8-sig')
assert 'build_release.ps1' in full and '--halljoy-require-no-uap' in image and 'NATIVE_IMAGE=PASS' in image
assert '--halljoy-test-midi-rust' in image and 'foreach ($argument in $imageChecks)' in image
assert 'Invoke-HallJoyUapIsolation' not in full and 'build_fixed_plugin.ps1' not in full
assert '#if defined(HALLJOY_ANALOG_SIMULATOR)' in guard
assert 'forbiddenBackend && fileOnly && !root.empty()' in guard and '.FileOnly.%016llx' in guard
print('BUILD_REPLACEMENT_LIFECYCLE=PASS staged exact_target conditional_restart isolated_file_tests')
