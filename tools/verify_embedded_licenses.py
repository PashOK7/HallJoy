"""Read-only Windows PE resource check; does not execute the candidate application."""
import argparse
import ctypes
from ctypes import wintypes as w
from pathlib import Path


def verify(exe, root, *, without_uap=False):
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
        if without_uap:
            if api.FindResourceW(module, 131, 10):
                raise RuntimeError('Unexpected embedded UAP DLL')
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
            if resource_id != 131:
                data.decode('utf-8')
            if data != (root / name).read_bytes():
                raise RuntimeError('Stale or different embedded ' + name)
        if not api.FindResourceW(module, 135, 5):
            raise RuntimeError('Missing license viewer dialog')
    finally:
        api.FreeLibrary(module)
    uap = 'UAP absent' if without_uap else 'embedded ABI1'
    print(f'LICENSE, notices, viewer and {uap}: PASS')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('exe', type=Path)
    parser.add_argument('--without-uap', action='store_true',
                        help='require the UAP DLL resource to be absent')
    args = parser.parse_args()
    verify(args.exe, Path(__file__).resolve().parents[1], without_uap=args.without_uap)
