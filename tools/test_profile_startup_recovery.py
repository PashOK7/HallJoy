"""Real startup and shutdown, isolated storage, no UI or keyboard/gamepad init."""
import argparse
import configparser
import ctypes
from ctypes import wintypes
import pathlib
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--exe', required=True)
    args = parser.parse_args()
    root = pathlib.Path(tempfile.mkdtemp(prefix='HallJoyRecovery-'))
    print(f'Evidence: {root}', flush=True)

    def run(folder, *extra):
        process = subprocess.run([str(pathlib.Path(args.exe).resolve()),
            '--halljoy-test-data-root', str(folder), '--halljoy-test-legacy-root', str(folder),
            '--halljoy-test-forbid-backend-init', '--halljoy-test-profile-startup-only', *extra],
            timeout=30, check=False)
        assert process.returncode == 0, (folder, process.returncode)

    def fixture(name, settings=None, bindings=None):
        folder = root / name
        folder.mkdir()
        for leaf, data in [('settings.ini', settings), ('bindings.ini', bindings)]:
            if data is not None:
                (folder / leaf).write_bytes(data)
        return folder

    def values(folder):
        raw = (folder / 'settings.ini').read_bytes()
        ini = configparser.ConfigParser(interpolation=None, strict=False)
        ini.read_string(raw.decode('utf-16' if raw.startswith(b'\xff\xfe') else 'utf-8-sig'))
        # Match HallJoy's Win32 reader: ConfigParser retains the surrounding
        # quotes emitted by WriteBatch, while GetPrivateProfileStringW removes them.
        read = ctypes.WinDLL('kernel32', use_last_error=True).GetPrivateProfileStringW
        read.argtypes = [wintypes.LPCWSTR, wintypes.LPCWSTR, wintypes.LPCWSTR,
                         wintypes.LPWSTR, wintypes.DWORD, wintypes.LPCWSTR]
        read.restype = wintypes.DWORD
        for section in ini.sections():
            for key in ini[section]:
                buffer = ctypes.create_unicode_buffer(32768)
                count = read(section, key, '{missing}', buffer, len(buffer),
                             str((folder / 'settings.ini').resolve()))
                assert count < len(buffer) - 1, (section, key, 'truncated value')
                assert buffer.value != '{missing}', (section, key, 'missing value')
                ini[section][key] = buffer.value
        return ini

    def backup(folder, leaf, expected):
        files = list((folder / '.internal' / 'ProfileRecovery').glob(f'*/{leaf}'))
        assert len(files) == 1 and files[0].read_bytes() == expected, files

    def stable(folder):
        before = {p.relative_to(folder): p.read_bytes() for p in folder.rglob('*.ini')}
        run(folder)
        after = {p.relative_to(folder): p.read_bytes() for p in folder.rglob('*.ini')}
        assert before == after, f'Repeated startup changed INIs: {folder}'

    # Pin a user selection for byte-identical recovery fixtures. First use
    # without a saved language may persist a system locale under [Window].
    unlocalized = b'[Main]\r\nPollingMs=3\r\n'
    settings = b'[Window]\r\nLanguage=en\r\n' + unlocalized
    bindings = b'[Pad1_Axes]\r\nLX_Plus=7\r\n'
    bad = b'[Pad1_Axes]\r\nLX_Plus=65543\r\n'
    fresh = fixture('fresh')
    run(fresh)
    healthy_bundle = (fresh / 'settings.ini').read_bytes()
    assert not (fresh / '.internal' / 'ProfileRecovery').exists()
    stable(fresh)

    first = fixture('legacy-first-language', unlocalized, bindings)
    run(first)
    actual = (first / 'settings.ini').read_bytes()
    assert actual.startswith(unlocalized)
    if actual != unlocalized:
        parsed = values(first)
        assert set(parsed.sections()) == {'Main', 'Window'}
        assert dict(parsed['Main']) == {'pollingms': '3'}
        assert parsed['Window']['Language']
    assert (first / 'bindings.ini').read_bytes() == bindings
    assert not (first / '.internal' / 'ProfileRecovery').exists()
    stable(first)

    legacy = fixture('valid-legacy', settings, bindings)
    run(legacy)
    assert (legacy / 'settings.ini').read_bytes() == settings
    assert (legacy / 'bindings.ini').read_bytes() == bindings
    stable(legacy)
    assert not (legacy / '.internal' / 'ProfileRecovery').exists()

    broken = fixture('invalid-bindings', settings, bad)
    run(broken)
    backup(broken, 'settings.ini', settings)
    backup(broken, 'bindings.ini', bad)
    assert 'PollingMs' not in values(broken)['Main']
    assert values(broken)['Pad1_Axes']['LX_Plus'] == '0'
    assert not (broken / 'settings.ini.pre-bundle.bak').exists()
    stable(broken)

    missing = fixture('missing-bindings', settings)
    run(missing)
    assert 'PollingMs' not in values(missing)['Main']
    stable(missing)

    corrupt = fixture('invalid-settings', b'broken', bindings)
    run(corrupt)
    backup(corrupt, 'settings.ini', b'broken')
    assert values(corrupt)['Pad1_Axes']['LX_Plus'] == '7'
    stable(corrupt)

    empty = fixture('empty-files', b'', b'')
    run(empty)
    backup(empty, 'settings.ini', b'')
    backup(empty, 'bindings.ini', b'')
    stable(empty)

    named = fixture('missing-named-profile', settings + b'ActiveGlobalProfile=Lost\r\n', bindings)
    (named / 'Layouts').mkdir()
    (named / 'Layouts' / 'custom.ini').write_bytes(b'leave this alone')
    run(named)
    assert values(named)['Main']['ActiveGlobalProfile'] == 'Default'
    assert values(named)['Pad1_Axes']['LX_Plus'] == '7'
    assert (named / 'Layouts' / 'custom.ini').read_bytes() == b'leave this alone'
    stable(named)

    restored = fixture('restore-complete-backup', b'broken', bad)
    (restored / 'settings.ini.pre-bundle.bak').write_bytes(healthy_bundle)
    run(restored)
    backup(restored, 'settings.ini', b'broken')
    assert values(restored)['HallJoyProfile']['BundleVersion'] == '1'
    stable(restored)

    readonly = fixture('backup-unavailable', settings, bad)
    (readonly / '.internal').mkdir()
    (readonly / '.internal' / 'ProfileRecovery').write_bytes(b'blocked')
    run(readonly)
    assert (readonly / 'settings.ini').read_bytes() == settings
    assert (readonly / 'bindings.ini').read_bytes() == bad

    modern = fixture('broken-modern-no-stale-legacy',
        b'[HallJoyPersistence]\r\nSchemaVersion=1\r\nKind=Settings\r\n'
        b'[HallJoyProfile]\r\nBundleVersion=1\r\n'
        b'[Main]\r\nPollingMs=3\r\n[Pad1_Axes]\r\nLX_Plus=65543\r\n', bindings)
    run(modern)
    assert values(modern)['Pad1_Axes']['LX_Plus'] == '0'
    stable(modern)

    named_ok = fixture('valid-named-profile', settings + b'ActiveGlobalProfile=Game\r\n', bindings)
    (named_ok / 'GlobalProfiles').mkdir()
    (named_ok / 'GlobalProfiles' / 'Game.settings.ini').write_bytes(settings)
    (named_ok / 'GlobalProfiles' / 'Game.bindings.ini').write_bytes(bindings)
    run(named_ok)
    assert not (named_ok / '.internal' / 'ProfileRecovery').exists()
    stable(named_ok)

    for stage in ('prepare', 'write', 'flush', 'validate', 'replace'):
        failed = fixture(f'atomic-{stage}', settings, bad)
        run(failed, f'--halljoy-test-persistence-failure-{stage}')
        assert (failed / 'settings.ini').read_bytes() == settings
        backup(failed, 'settings.ini', settings)
        # A successful retry must reuse, not multiply, the recovery snapshot.
        run(failed)
        backup(failed, 'settings.ini', settings)
        stable(failed)
    # A process interrupted before atomic replacement can leave an orphan
    # temporary file. Neither a partial write nor a complete uncommitted bundle
    # may supersede the last committed profile on the next startup.
    for label, pending in [('partial', b'[Main]\r\nPollingMs='),
                           ('complete', healthy_bundle)]:
        interrupted = fixture(f'orphan-{label}', settings, bindings)
        orphan = interrupted / 'settings.ini.halljoy-new-00000001-00000001-0000000000000001'
        orphan.write_bytes(pending)
        run(interrupted)
        assert (interrupted / 'settings.ini').read_bytes() == settings
        assert (interrupted / 'bindings.ini').read_bytes() == bindings
        assert values(interrupted)['Main']['PollingMs'] == '3'
        assert orphan.read_bytes() == pending
        assert not (interrupted / '.internal' / 'ProfileRecovery').exists()
        stable(interrupted)
    print('PROFILE_STARTUP_RECOVERY=PASS (19 scenarios + repeated startup)', flush=True)


if __name__ == '__main__':
    main()
