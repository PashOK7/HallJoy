"""One-command HallJoy release: workspace -> publication clone -> GitHub release.

Usage (from the workspace root, HallJoy-main):
  python tools/release.py 1.6.10 "v1.6.10: short title"            # prepare and verify, no push
  python tools/release.py 1.6.10 "v1.6.10: short title" --publish  # also push, tag and release

Before running: write docs/releases/RELEASE_NOTES_v<version>.md (public text, the GitHub
release body). Each check runs once:
  1. shared Rust VERSION and version.h, release index and an empty RELEASE_NOTES_NEXT.md;
  2. fresh clone of main; stop if main changed files the workspace does not have;
  3. transfer under docs/legal/PUBLICATION_POLICY.json (denied paths, local folders and
     local-only files stay out), keeping main's line-ending style for modified files;
  4. private-data scan of added lines and check_publication_inputs.py in the clone;
  5. native suite once (test cache is valid), build_release.ps1 once, package_release.ps1;
  6. --publish: commit, tag, push, GitHub release with reviewed assets, server-side SHA-256
     check, publication record committed with [skip ci]. CI on GitHub (Windows) is the
     clean-checkout run, so the suite is not repeated locally in the clone.
Nothing is pushed without --publish. Commits carry no attribution trailers.
"""
import argparse
import datetime
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

if __package__:
    from . import linux_artifacts
    from .package_common import publish as write_asset
else:
    import linux_artifacts
    from package_common import publish as write_asset

ROOT = Path(__file__).resolve().parents[1]
REPO = 'PashOK7/HallJoy'
REMOTE = f'https://github.com/{REPO}.git'
STATE = ROOT / '.local/release-state.json'  # last main commit the workspace is synced with
SKIP_TOP = {'.local', 'build', 'outputs', '.git', '.vs', '.cache', '.analysis'}
# Local-only files outside the redistribution policy (correspondence, local traces).
LOCAL_ONLY = {
    'src/HallJoyProject/tests/data/titan68_turbo_trace_valid.log',
    'docs/current/PWNAGE_SUPPORT_CORRESPONDENCE_2026-09-22.md',
}
ASSETS = ['HallJoy.exe', 'LICENSE', 'SHA256SUMS.txt', 'THIRD_PARTY_NOTICES.md']
PRIVATE = [
    re.compile(r'[A-Za-z]:[\\/](?:Users|Downloads|Desktop)[\\/]', re.I),
    re.compile(r'\b[A-Za-z]:\\(?:github|tools)\\', re.I),
    re.compile(r'[\w.+-]+@[\w-]+\.(?:com|ru|net|org)\b'),
]
LLVM = Path(r'C:\Program Files\LLVM\bin\clang++.exe')


def run(*args, cwd=ROOT, capture=False, env=None):
    print('+ ' + ' '.join(str(a) for a in args), flush=True)
    result = subprocess.run([str(a) for a in args], cwd=cwd, env=env, text=True,
                            capture_output=capture, encoding='utf8', errors='replace')
    if result.returncode != 0:
        if capture:
            print(result.stdout + result.stderr)
        raise SystemExit(f'FAILED ({result.returncode}): {args[0]} {args[1] if len(args) > 1 else ""}')
    return result.stdout if capture else ''


def git(clone, *args):
    return run('git', '-C', clone, *args, capture=True)


def eol(data):
    crlf, lf = data.count(b'\r\n'), data.count(b'\n')
    return 'crlf' if crlf and crlf == lf else 'lf' if not crlf else 'mixed'


def with_eol(data, style):
    data = data.replace(b'\r\n', b'\n')
    return data.replace(b'\n', b'\r\n') if style == 'crlf' else data


def full_version(version):
    """X.Y.Z -> X.Y.Z.0 ; X.Y.Z.N (hotfix) unchanged."""
    return version if version.count('.') == 3 else version + '.0'


def _replace_checked(path, previous, data):
    """Update an existing release file without truncating it on an IO failure."""
    if path.is_symlink() or path.read_bytes() != previous:
        raise SystemExit(f'Release input changed during preparation: {path.name}')
    if data == previous:
        return
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as out:
        pending = Path(out.name)
    try:
        pending.write_bytes(data)
        shutil.copymode(path, pending)
        if path.is_symlink() or path.read_bytes() != previous or pending.read_bytes() != data:
            raise SystemExit(f'Release input changed during preparation: {path.name}')
        pending.replace(path)
    finally:
        pending.unlink(missing_ok=True)


def bump_version(version):
    major, minor, patch, build = (int(x) for x in full_version(version).split('.'))
    if not all(0 <= n <= 65535 for n in (major, minor, patch, build)):
        raise ValueError('Version fields must fit the Windows file version')
    public = f'{major}.{minor}.{patch}'
    full = f'{public}.{build}'
    app = ROOT / 'src/HallJoyApp/VERSION'
    prior_app = app.read_bytes()
    path = ROOT / 'src/HallJoyProject/HallJoy/version.h'
    previous = path.read_bytes()
    text = previous.decode()
    match = re.search(r'^#define HALLJOY_VERSION_STRING_FULL "(\d+\.\d+\.\d+\.\d+)"', text, re.M)
    if not match or prior_app.decode().strip() != match[1]:
        raise SystemExit('Shared Rust application version differs from version.h')
    updated_app = with_eol((full + '\n').encode(), eol(prior_app))
    text = re.sub(r'(HALLJOY_VERSION_MAJOR )\d+', rf'\g<1>{major}', text)
    text = re.sub(r'(HALLJOY_VERSION_MINOR )\d+', rf'\g<1>{minor}', text)
    text = re.sub(r'(HALLJOY_VERSION_PATCH )\d+', rf'\g<1>{patch}', text)
    text = re.sub(r'(HALLJOY_VERSION_BUILD )\d+', rf'\g<1>{build}', text)
    text = re.sub(r'HALLJOY_VERSION_TUPLE \d+,\d+,\d+,\d+', f'HALLJOY_VERSION_TUPLE {major},{minor},{patch},{build}', text)
    text = re.sub(r'\d+\.\d+\.\d+(?=(?:\.\d+)?")', public, text)
    text = re.sub(r'(HALLJOY_VERSION_STRING_FULL )"[^"]*"', rf'\g<1>"{major}.{minor}.{patch}.{build}"', text)
    _replace_checked(path, previous, text.encode())
    try:
        _replace_checked(app, prior_app, updated_app)
    except (OSError, SystemExit):
        _replace_checked(path, text.encode(), previous)
        raise
    index = ROOT / 'docs/releases/README.md'
    index_before = index.read_bytes()
    text = index_before.decode('utf8')
    entry = f'- [{version}](RELEASE_NOTES_v{version}.md)\n'
    if entry not in text:
        first = re.search(r'^- \[', text, re.M)
        text = text[:first.start()] + entry + text[first.start():]
        _replace_checked(index, index_before, text.encode('utf8'))
    upcoming = ROOT / 'docs/releases/RELEASE_NOTES_NEXT.md'
    _replace_checked(upcoming, upcoming.read_bytes(), b'# Next release (unreleased)\n')


def fresh_clone(version):
    clone = ROOT / f'.local/release-{version}'
    if clone.exists():  # scratch from an earlier attempt of this version; never reused
        def writable(func, path, _):
            os.chmod(path, 0o700)
            func(path)
        shutil.rmtree(clone, onerror=writable)
    run('git', '-c', 'core.autocrlf=false', 'clone', '-q', REMOTE, clone)
    git(clone, 'config', 'core.autocrlf', 'false')
    head = git(clone, 'rev-parse', 'HEAD').strip()
    if STATE.exists():
        base = json.loads(STATE.read_text())['main']
        changed = [n for n in git(clone, 'diff', '--name-only', base, head).splitlines() if n]
        conflicts = [n for n in changed if not (ROOT / n).is_file() or (ROOT / n).read_bytes() != (clone / n).read_bytes()]
        if conflicts:
            raise SystemExit('main changed files since the last sync that differ in the workspace; merge them first:\n  '
                             + '\n  '.join(conflicts))
    return clone, head


def shared_app_moves(clone, tracked):
    """Only retire the reviewed pre-split Rust sources in a publication scratch tree."""
    plan = json.loads((ROOT / 'docs/development/shared_app_moves.json').read_text(encoding='utf8'))
    if plan['schema'] != 1:
        raise SystemExit('Unknown shared application move manifest')
    retired = []
    for move in plan['moves']:
        old, new = move['old'], move['new']
        if old not in tracked or (ROOT / old).exists():
            continue
        if (not re.fullmatch(r'src/HallJoy(?:Linux|Rust)/[a-z0-9_/]+\.rs', old)
                or not re.fullmatch(r'(?:src/HallJoy(?:App|Rust)|tools/reference_catalog)/[a-z0-9_/]+\.rs', new)
                or old == new or old in retired):
            raise SystemExit('Invalid application move')
        before, after = clone / old, clone / new
        if (not before.resolve().is_relative_to(clone.resolve()) or before.is_symlink()
                or not before.is_file() or hashlib.sha256(before.read_bytes()).hexdigest() != move['sha256']):
            raise SystemExit(f'Original source changed on main, review first: {old}')
        if (not after.resolve().is_relative_to(clone.resolve()) or after.is_symlink()
                or not after.is_file() or not (ROOT / new).is_file()
                or after.read_bytes() != (ROOT / new).read_bytes()):
            raise SystemExit(f'Missing or inconsistent shared application source: {new}')
        retired.append(old)
    return retired


def transfer(clone):
    if clone.resolve().parent != (ROOT / '.local').resolve() or not (clone / '.git').is_dir():
        raise SystemExit('Publication requires the dedicated local scratch checkout')
    policy = set(json.loads((ROOT / 'docs/legal/PUBLICATION_POLICY.json').read_text(encoding='utf8'))['denied_paths'])
    tracked = set(n for n in git(clone, 'ls-files', '-z').split('\0') if n)
    normalized = []
    for folder, dirs, files in os.walk(ROOT):
        rel = Path(folder).relative_to(ROOT)
        if rel.parts and rel.parts[0] in SKIP_TOP:
            dirs[:] = []
            continue
        dirs[:] = [d for d in dirs if d != '__pycache__' and (rel.parts or d not in SKIP_TOP)]
        if 'Cargo.toml' in files:
            dirs[:] = [d for d in dirs if d != 'target']
        for name in files:
            path = (rel / name).as_posix()
            if name.endswith('.pyc') or path in policy or path in LOCAL_ONLY:
                continue
            data = (ROOT / path).read_bytes()
            target = clone / path
            if path in tracked:
                old = target.read_bytes()
                style = eol(old)
                if style != 'mixed' and eol(data) != style and b'\0' not in data:
                    data = with_eol(data, style)          # keep main's style, no whole-file churn
                    (ROOT / path).write_bytes(data)       # workspace = what gets published
                    normalized.append(path)
                if old == data:
                    continue
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(data)
    git(clone, 'clean', '-fdXq')                          # ignored copies never reach the index
    retired = shared_app_moves(clone, tracked)
    if retired:
        git(clone, 'rm', '--', *retired)
    git(clone, 'add', '-A')
    staged = [n for n in git(clone, 'diff', '--cached', '--name-only').splitlines() if n]
    return staged, normalized


def scan_private(clone):
    diff = git(clone, 'diff', '--cached', '-U0')
    hits, current = [], None
    for line in diff.splitlines():
        if line.startswith('+++ '):
            current = line[6:]
        elif line.startswith('+') and any(p.search(line) for p in PRIVATE):
            # The pinned upstream MIT copyright line contains a public
            # address. Only admit that line in the exact reviewed index blob.
            if current == 'docs/legal/rust/egui-MIT.txt':
                notice = subprocess.check_output(['git', '-C', str(clone), 'show', ':' + current])
                if (hashlib.sha256(notice).hexdigest() ==
                        '95ca92f5f8ea5231f1580b3a2a799e8260af3114b900e1def5355a7f44bcf60c'
                        and line[1:].encode() == notice.splitlines()[0]):
                    continue
            hits.append(f'{current}: {line[:160]}')
    if hits:
        raise SystemExit('Private data in added lines (fix in the workspace, rerun):\n  ' + '\n  '.join(hits))


def same_as_clone(clone):
    names = [n for n in git(clone, 'ls-files', '-z').split('\0') if n]
    diff = [n for n in names if not (ROOT / n).is_file() or (ROOT / n).read_bytes() != (clone / n).read_bytes()]
    if diff:
        raise SystemExit('Workspace differs from the publication clone: ' + ', '.join(diff[:20]))


def build_and_package(version):
    env = dict(os.environ)
    if LLVM.is_file():
        env['CXX'] = str(LLVM)  # MSVC runtime: no MinGW libstdc++ mix-up from PATH (as CI)
    run('powershell', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File',
        'tools/build_release.ps1', '-RunNativeChecks', env=env)
    out = ROOT / f'build/packages/HallJoy-{version}-Windows-x64'
    if out.exists():
        shutil.rmtree(out)  # a failed earlier attempt; the package is rebuilt from this exact EXE
    run('powershell', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', 'tools/package_release.ps1')
    package = out / 'HallJoy'
    exe = hashlib.sha256((package / 'HallJoy.exe').read_bytes()).hexdigest()
    return package, exe


def publication_context(original, version, today, record_name, exe):
    """Replace the prepared route; do not overflow the bounded owner ledger."""
    text = original.decode('utf8')
    entry = f'{today} [{version}]({record_name}): published; EXE {exe[:8]}.\n'
    pattern = r'^\d{4}-\d{2}-\d{2} \[' + re.escape(version) + r' prep\].*(?:\n|$)'
    text, count = re.subn(pattern, lambda _: entry, text, count=1, flags=re.M)
    if not count:
        text += entry
    route = r'(Публикация по локальной записи: )\[[^\]]+\]\([^)]+\)'
    text = re.sub(route, lambda m: m[1] + f'[{version}]({record_name})', text, count=1)
    result = text.encode('utf8')
    if len(result) > 20480:
        raise SystemExit('Publication context exceeds20480bytes; compact the prepared route before publishing')
    return result


def linux_directory(version, requested):
    if requested is not None:
        return requested
    major, minor = map(int, version.split('.')[:2])
    return ROOT / 'build/packages' if (major, minor) >= (1, 8) else None


def release_files(package, linux):
    assets = [package / name for name in ASSETS]
    if not linux:
        return assets
    # Keep the Windows portable archive and its own checksum unchanged.
    # Publish one combined list alongside the individual downloadable assets.
    assets = [p for p in assets if p.name != 'SHA256SUMS.txt'] + list(linux)
    checksums = []
    for path in assets:
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        if path in linux and digest != linux[path]:
            raise SystemExit(f'Package changed during preparation: {path.name}')
        checksums.append(f'{digest}  {path.name}\n')
    output = package.parent / 'multiplatform/SHA256SUMS.txt'
    assets.append(write_asset(output, ''.join(checksums).encode('ascii')))
    return assets


def publish(clone, version, title, files, exe, transfer_counts):
    today = datetime.datetime.now(datetime.timezone(datetime.timedelta(hours=3))).date().isoformat()
    record = ROOT / f'docs/current/RELEASE_{version}_PUBLICATION_{today}.md'
    if record.exists():
        raise SystemExit('Publication record already exists; inspect the existing release before resuming')
    context = ROOT / 'docs/current/OWNER_CONTEXT.md'
    context_before = context.read_bytes()
    context_after = publication_context(context_before,version,today,record.name,exe)
    state_before = STATE.read_bytes() if STATE.exists() else None
    git(clone, 'commit', '-q', '-m', f'Release {version}: {title.split(": ", 1)[-1]}')
    commit = git(clone, 'rev-parse', '--short', 'HEAD').strip()
    git(clone, 'tag', '-a', f'v{version}', '-m', f'HallJoy {version}')
    run(sys.executable, 'tools/check_publication_inputs.py', '--root', clone)
    git(clone, 'push', '-q', 'origin', 'main')
    run(sys.executable, 'tools/check_publication_inputs.py', '--root', clone)
    git(clone, 'push', '-q', 'origin', f'v{version}')
    notes = ROOT / f'docs/releases/RELEASE_NOTES_v{version}.md'
    run('gh', 'release', 'create', f'v{version}', '--repo', REPO, '--title', title,
        '--notes-file', notes, '--latest', *files)
    remote = json.loads(run('gh', 'api', f'repos/{REPO}/releases/tags/v{version}', capture=True))
    digests = {a['name']: a.get('digest', '') for a in remote['assets']}
    for file in files:
        name = file.name
        local = 'sha256:' + hashlib.sha256(file.read_bytes()).hexdigest()
        if digests.get(name) != local:
            raise SystemExit(f'Uploaded {name} differs from the package ({digests.get(name)} != {local})')
    record_data = f'''# HallJoy {version} publication — {today}

Title: {title}. Published with `tools/release.py`.

- Release commit {commit}, tag `v{version}`, https://github.com/{REPO}/releases/tag/v{version} (latest).
- Transfer: {transfer_counts[0]} files written, {transfer_counts[1]} normalised to main's line endings;
  denied, local and local-only paths skipped. Private-data scan and check_publication_inputs: PASS.
- Native suite and build_release.ps1: PASS. Workspace = clone for every tracked file.
- EXE SHA-256 `{exe}`, version {full_version(version)}. Server-side SHA-256 of {", ".join(file.name for file in files)} equals the package.
- Clean-checkout tests: GitHub CI (Windows and Linux) on {commit}.
'''.encode('utf8')
    if record.exists() or context.read_bytes() != context_before:
        raise SystemExit('Publication documentation changed during upload')
    with record.open('xb') as output:
        output.write(record_data)
    context.write_bytes(context_after)
    context = ROOT / 'docs/current/OWNER_CONTEXT.md'
    for path in (record, context):
        rel = path.relative_to(ROOT)
        data = path.read_bytes()
        if (clone / rel).exists():
            data = with_eol(data, eol((clone / rel).read_bytes()))
            path.write_bytes(data)
        (clone / rel).write_bytes(data)
    git(clone, 'add', '-A')
    scan_private(clone)
    git(clone, 'commit', '-q', '-m', f'Record {version} publication [skip ci]')
    run(sys.executable, 'tools/check_publication_inputs.py', '--root', clone)
    git(clone, 'push', '-q', 'origin', 'main')
    head = git(clone, 'rev-parse', 'HEAD').strip()
    if (STATE.read_bytes() if STATE.exists() else None) != state_before:
        raise SystemExit('Publication state changed during upload')
    STATE.write_text(json.dumps({'main': head, 'version': version}))
    return commit


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('version')
    parser.add_argument('title')
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--publish', action='store_true')
    mode.add_argument('--prepare-linux', action='store_true',
                      help='Prepare the version for Linux builds and stop before cloning or publishing')
    parser.add_argument('--linux-packages', type=Path, help='Directory with both Linux release sets (default from 1.8 onwards: build/packages)')
    parser.add_argument('--expected-exe-sha256', help='Require this exact reviewed Windows binary before publishing')
    args = parser.parse_args()
    if not re.fullmatch(r'\d+\.\d+\.\d+(\.[1-9]\d*)?', args.version):
        raise SystemExit('version must look like 1.6.10 or, for a hotfix, 1.6.9.1')
    notes = ROOT / f'docs/releases/RELEASE_NOTES_v{args.version}.md'
    if not notes.is_file():
        raise SystemExit(f'Write {notes.relative_to(ROOT)} first (public patch notes).')
    bump_version(args.version)
    directory = linux_directory(args.version, args.linux_packages)
    if args.prepare_linux:
        print(f'Version {full_version(args.version)} ready for Linux. Build both architectures before publishing.')
        return 0
    if directory is not None:
        try:
            linux_artifacts.verify(directory)
        except (ValueError, OSError) as exc:
            raise SystemExit(f'Build both Linux release sets from these sources first: {exc}') from exc
    clone, head = fresh_clone(args.version)
    written, normalized = transfer(clone)
    scan_private(clone)
    run(sys.executable, 'tools/check_publication_inputs.py', '--root', clone)
    same_as_clone(clone)
    package, exe = build_and_package(args.version)
    if args.expected_exe_sha256 and exe != args.expected_exe_sha256.lower():
        raise SystemExit(f'Packaged EXE differs from the reviewed build ({exe}). Nothing pushed.')
    linux = {}
    if directory is not None:
        windows = ROOT / 'build/obj/HallJoyWindows/x86_64-pc-windows-msvc/release/HallJoy.d'
        linux = linux_artifacts.verify(directory, windows=windows)
    files = release_files(package, linux)
    same_as_clone(clone)  # the build must not have changed a published file
    print(f'READY {args.version}: {len(written)} files, EXE {exe}, clone {clone.relative_to(ROOT)}')
    if not args.publish:
        print('Not published (no --publish). Review `git -C <clone> diff --cached --stat`, then rerun with --publish.')
        return 0
    commit = publish(clone, args.version, args.title, files, exe, (len(written), len(normalized)))
    print(f'PUBLISHED {args.version}: commit {commit}, EXE {exe}')
    return 0


if __name__ == '__main__':
    sys.exit(main())
