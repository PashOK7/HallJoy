"""Write an RPM on any system, without rpmbuild.

The text and the dependencies come from the spec in package_rpm.py, the only list of them.
Format: https://rpm-software-management.github.io/rpm/manual/format_v4.html
"""
import gzip
import hashlib
import re
import stat
import struct

if __package__:
    from . import package_rpm
else:
    import package_rpm

INT16, INT32, STRING, BINARY, STRINGS, TRANSLATED = 3, 4, 6, 7, 8, 9
ALIGN = {INT16: 2, INT32: 4}
FLAGS = {"<": 2, ">": 4, "=": 8}
RPMLIB = 1 << 24
# Verify every property of an installed file.
VERIFY_ALL = 0xFFFFFFFF
DOCUMENTATION = 2
ARCH_NUMBER = {"x86_64": 1, "aarch64": 19}
ARCH_NAME = {"x86_64": "x86-64", "aarch64": "aarch-64"}


def header(region, tags):
    """Tags with a region around them, as rpm signs and checks them."""
    index, store = [], bytearray()
    for tag, (kind, value) in sorted(tags.items()):
        store += bytes(-len(store) % ALIGN.get(kind, 1))
        at = len(store)
        if kind in (INT16, INT32):
            store += struct.pack(f">{len(value)}{'H' if kind == INT16 else 'I'}", *value)
            count = len(value)
        elif kind == BINARY:
            store += value
            count = len(value)
        else:
            value = [value] if isinstance(value, str) else value
            store += b"".join(text.encode() + b"\0" for text in value)
            count = len(value)
        index.append(struct.pack(">IIII", tag, kind, at, count))
    size = (len(index) + 1) * 16
    index.insert(0, struct.pack(">IIII", region, BINARY, len(store), 16))
    store += struct.pack(">IIiI", region, BINARY, -size, 16)
    return b"\x8e\xad\xe8\x01" + bytes(4) + struct.pack(">II", len(index), len(store)) + b"".join(index) + store


def cpio(entries):
    out = bytearray()
    for number, (name, mode, data) in enumerate([*entries, ("TRAILER!!!", 0, b"")], 1):
        text = name.encode() + b"\0"
        if name == "TRAILER!!!":
            number = 0
        links = 2 if stat.S_ISDIR(mode) else 1
        fields = (number, mode, 0, 0, links, 0, len(data), 0, 0, 0, 0, len(text), 0)
        out += b"070701" + b"".join(b"%08x" % field for field in fields) + text
        out += bytes(-len(out) % 4) + data
        out += bytes(-len(out) % 4)
    return bytes(out)


def dependencies(definition, field):
    """[(name, flags, version)] of one field of the spec."""
    found = []
    for line in re.findall(rf"^{field}: (.+)$", definition, re.M):
        for item in line.split(","):
            name, *condition = item.split()
            flags = sum(FLAGS[sign] for sign in condition[0]) if condition else 0
            found.append((name, flags, condition[1] if condition else ""))
    return sorted(found)


def archive(arch, version, glibc, files):
    definition = package_rpm.spec(arch, version, glibc, files)
    value = lambda field: re.search(rf"^{field}: (.+)$", definition, re.M)[1]
    description = re.search(r"^%description\n(.*?)\n\n", definition, re.M | re.S)[1]
    folders = re.findall(r"^%dir /(\S+)$", definition, re.M)
    entries = sorted([(name, stat.S_IFDIR | 0o755, b"") for name in folders]
                     + [(name, stat.S_IFREG | mode, data) for name, (data, mode) in files.items()])
    plain = cpio([("./" + name, mode, data) for name, mode, data in entries])
    payload = gzip.compress(plain, 9, mtime=0)
    requires = sorted(dependencies(definition, "Requires") + [
        (f"rpmlib({name})", RPMLIB | FLAGS["<"] | FLAGS["="], since) for name, since in (
            ("CompressedFileNames", "3.0.4-1"), ("FileDigests", "4.6.0-1"), ("PayloadFilesHavePrefix", "4.0-1"))])
    recommends = dependencies(definition, "Recommends")
    provides = [(name, FLAGS["="], f"{version}-1") for name in ("halljoy", f"halljoy({ARCH_NAME[arch]})")]
    parents = sorted({"/" + name.rsplit("/", 1)[0] + "/" for name, _, _ in entries})
    amount = len(entries)
    each = lambda number: (INT32, [number] * amount)
    # The numbers are the tags of rpmtag.h.
    tags = {
        100: (STRINGS, ["C"]), 1000: (STRING, "halljoy"), 1001: (STRING, version), 1002: (STRING, "1"),
        1004: (TRANSLATED, value("Summary")), 1005: (TRANSLATED, description),
        1006: (INT32, [1]), 1007: (STRING, "halljoy"),
        1009: (INT32, [sum(len(data) for _, _, data in entries)]),
        1014: (STRING, value("License")), 1016: (TRANSLATED, "Unspecified"), 1020: (STRING, value("URL")),
        1021: (STRING, "linux"), 1022: (STRING, arch),
        1028: (INT32, [len(data) for _, _, data in entries]),
        1030: (INT16, [mode for _, mode, _ in entries]), 1033: (INT16, [0] * amount), 1034: each(1),
        1035: (STRINGS, ["" if stat.S_ISDIR(mode) else hashlib.sha256(data).hexdigest() for _, mode, data in entries]),
        1036: (STRINGS, [""] * amount), 1037: (INT32, [DOCUMENTATION if stat.S_ISREG(mode) and name.startswith("usr/share/doc/") else 0
                       for name, mode, _ in entries]),
        1039: (STRINGS, ["root"] * amount), 1040: (STRINGS, ["root"] * amount),
        1044: (STRING, f"halljoy-{version}-1.src.rpm"), 1045: each(VERIFY_ALL),
        1047: (STRINGS, [name for name, _, _ in provides]),
        1048: (INT32, [flags for _, flags, _ in requires]), 1049: (STRINGS, [name for name, _, _ in requires]),
        1050: (STRINGS, [since for _, _, since in requires]), 1064: (STRING, "4.18.0"),
        1095: each(1), 1096: (INT32, list(range(1, amount + 1))), 1097: (STRINGS, [""] * amount),
        1112: (INT32, [flags for _, flags, _ in provides]), 1113: (STRINGS, [since for _, _, since in provides]),
        1116: (INT32, [parents.index("/" + name.rsplit("/", 1)[0] + "/") for name, _, _ in entries]),
        1117: (STRINGS, [name.rsplit("/", 1)[1] for name, _, _ in entries]), 1118: (STRINGS, parents),
        1124: (STRING, "cpio"), 1125: (STRING, "gzip"), 1126: (STRING, "9"), 1132: (STRING, f"{arch}-linux"),
        5011: (INT32, [8]),
        5046: (STRINGS, [name for name, _, _ in recommends]), 5047: (STRINGS, [since for _, _, since in recommends]),
        5048: (INT32, [flags for _, flags, _ in recommends]), 5062: (STRING, "utf-8"),
        5092: (STRINGS, [hashlib.sha256(payload).hexdigest()]), 5093: (INT32, [8]),
        5097: (STRINGS, [hashlib.sha256(plain).hexdigest()]),
    }
    main = header(63, tags)
    signature = header(62, {
        # Checksums only. The package has no OpenPGP signature.
        269: (STRING, hashlib.sha1(main).hexdigest()), 273: (STRING, hashlib.sha256(main).hexdigest()),
        1000: (INT32, [len(main) + len(payload)]), 1004: (BINARY, hashlib.md5(main + payload).digest()),
    })
    lead = struct.pack(">4sBBHH66sHH16x", b"\xed\xab\xee\xdb", 3, 0, 0, ARCH_NUMBER[arch],
                       f"halljoy-{version}-1".encode(), 1, 5)
    return lead + signature + bytes(-len(signature) % 8) + main + payload

