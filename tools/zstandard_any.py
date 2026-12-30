"""zstd from Python 3.14, from the `zstandard` library, or from the `zstd` program."""
import shutil
import subprocess

LEVEL = 19

try:
    from compression import zstd as _zstd
except ImportError:
    _zstd = None
    try:
        import zstandard as _library
    except ImportError:
        _library = None


def _program(data, *options):
    tool = shutil.which("zstd")
    if not tool:
        raise ValueError("zstd is missing. Run: python -m pip install zstandard")
    result = subprocess.run([tool, "--quiet", "--stdout", *options], input=data, check=False,
                            capture_output=True, timeout=180)
    if result.returncode:
        raise ValueError(f"zstd failed: {result.stderr.decode(errors='replace')[-1500:]}")
    return result.stdout


def compress(data):
    if _zstd:
        return _zstd.compress(data, level=LEVEL)
    if _library:
        return _library.ZstdCompressor(level=LEVEL).compress(data)
    return _program(data, f"-{LEVEL}")


def decompress(data):
    if _zstd:
        return _zstd.decompress(data)
    if _library:
        return _library.ZstdDecompressor().decompressobj().decompress(data)
    return _program(data, "--decompress")
