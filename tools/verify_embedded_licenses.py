"""Read-only Windows PE resource check; does not execute the candidate application."""
import argparse
import ctypes
from ctypes import wintypes as w
from pathlib import Path
import zlib


def decode_notices(blob):
    """Check the Rust payload offline, including on an installer-only host."""
    limit = 4 * 1024 * 1024
    inflater = zlib.decompressobj()
    try:
        data = inflater.decompress(blob, limit + 1)
    except zlib.error as error:
        raise RuntimeError("Incorrect Rust notice archive") from error
    if not inflater.eof or inflater.unused_data or len(data) > limit:
        raise RuntimeError("Incorrect Rust notice archive")
    if (not data.startswith(b"# HallJoy Rust dependencies on Windows\n")
            or b"\n* egui v" not in data or b"\n## 1. " not in data or b"\x00" in data):
        raise RuntimeError("Missing Windows desktop dependency notices")
    data.decode("utf-8")
    return data


def verify(exe, root, *, without_uap=False, rust_desktop=False, rust_image=False):
    api = ctypes.WinDLL('kernel32', use_last_error=True)
    api.LoadLibraryExW.argtypes = [w.LPCWSTR, w.HANDLE, w.DWORD]
    api.LoadLibraryExW.restype = w.HMODULE
    api.FindResourceW.argtypes = [w.HMODULE, ctypes.c_void_p, ctypes.c_void_p]
    api.FindResourceW.restype = w.HANDLE
    api.LoadResource.argtypes = [w.HMODULE, w.HANDLE]
    api.LoadResource.restype = w.HANDLE
    api.LockResource.argtypes = [w.HANDLE]
    api.LockResource.restype = ctypes.c_void_p
    api.SizeofResource.argtypes = [w.HMODULE, w.HANDLE]
    api.SizeofResource.restype = w.DWORD
    api.FreeLibrary.argtypes = [w.HMODULE]
    module = api.LoadLibraryExW(str(exe.resolve()), None, 0x22)  # DATAFILE | IMAGE_RESOURCE
    if not module:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        resources = [(133, 'LICENSE'), (134, 'THIRD_PARTY_NOTICES.md')]
        if rust_desktop or rust_image:
            without_uap = True
            resources.append((135, 'Windows Rust notices'))
        if without_uap:
            for number in (130, 131):
                if api.FindResourceW(module, number, 10):
                    raise RuntimeError(f'Unexpected embedded UAP resource {number}')
                error = ctypes.get_last_error()
                if error != 1814:  # ERROR_RESOURCE_NAME_NOT_FOUND
                    raise ctypes.WinError(error)
        else:
            resources.append((131, 'build/runtime/universal_analog_abiv1.dll'))
        for resource_id, name in resources:
            resource = api.FindResourceW(module, resource_id, 10)
            if not resource:
                raise RuntimeError('Missing embedded ' + name)
            size = api.SizeofResource(module, resource)
            pointer = api.LockResource(api.LoadResource(module, resource))
            if not pointer or not size:
                raise RuntimeError('Unreadable embedded ' + name)
            data = ctypes.string_at(pointer, size)
            if resource_id == 135:
                data = decode_notices(data)
                if not rust_desktop:
                    continue
                if __package__:
                    from . import rust_notices
                else:
                    import rust_notices
                deps = rust_notices.collect("Windows")
                expected = rust_notices.render("Windows", deps)
                if data != expected:
                    raise RuntimeError('Windows notices differ from the locked runtime graph')
                print(f'RUST_NOTICES_CHECK=PASS platform=Windows crates={len(deps)}')
                continue
            if resource_id != 131:
                data.decode('utf-8')
            if data != (root / name).read_bytes():
                raise RuntimeError('Stale or different embedded ' + name)
        # The common Rust window creates the viewer without a Win32 dialog
        # resource. Its separate exact-image test opens and scroll-checks both
        # documents. Keep this parser strictly read-only for external images.
        if rust_desktop or rust_image or not api.FindResourceW(module, 135, 5):
            # LLVM can fold the option comparison and hash widget IDs at
            # compile time. Check the viewer's observable labels and both
            # outcomes of its scrollability probe. The caller separately
            # exercises the exact image with --halljoy-test-rust-licenses.
            image = exe.read_bytes()
            if not without_uap or not all(token in image for token in (
                b'HallJoy licenses',
                b'HALLJOY_LEGAL_VIEWER=PASS',
                b'License viewer does not expose a scrollable document',
            )):
                raise RuntimeError('Missing license viewer')
    finally:
        api.FreeLibrary(module)
    uap = 'UAP absent' if without_uap else 'embedded ABI1'
    print(f'LICENSE, notices, viewer and {uap}: PASS')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('exe', type=Path)
    parser.add_argument('--without-uap', action='store_true',
                        help='require the UAP DLL resource to be absent')
    parser.add_argument('--rust-desktop', action='store_true',
                        help='also verify the native desktop dependency appendix')
    parser.add_argument('--rust-image', action='store_true',
                        help='require an intact desktop appendix without invoking Cargo')
    parser.add_argument('--project-version', help='match the packaged executable to HallJoyApp/VERSION')
    args = parser.parse_args()
    if args.project_version is not None:
        from package_common import project_version
        if args.project_version != project_version():
            parser.error('Executable version does not match this checkout. Build the current source first.')
    verify(args.exe, Path(__file__).resolve().parents[1], without_uap=args.without_uap,
           rust_desktop=args.rust_desktop, rust_image=args.rust_image)
