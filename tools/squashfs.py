"""Write the SquashFS 4.0 image of an AppImage on any system, without mksquashfs.

Only what an AppImage needs: files and folders of root, compressed with zstd.
Format: https://www.kernel.org/doc/html/latest/filesystems/squashfs.html
"""
import struct

if __package__:
    from .zstandard_any import compress
else:
    from zstandard_any import compress

BLOCK = 128 * 1024
METADATA = 8192
FOLDER, FILE = 1, 2
NONE32, NONE64 = 0xFFFFFFFF, 0xFFFFFFFFFFFFFFFF


class Metadata:
    """A table in compressed pieces of 8 KiB. A position is (start of the piece, offset in it)."""

    def __init__(self):
        self.done, self.open = bytearray(), bytearray()

    def add(self, data):
        place = len(self.done), len(self.open)
        self.open += data
        while len(self.open) >= METADATA:
            self.flush()
        return place

    def flush(self):
        piece, self.open = bytes(self.open[:METADATA]), self.open[METADATA:]
        if piece:
            packed = compress(piece)
            raw = len(packed) >= len(piece)
            self.done += struct.pack("<H", len(piece) | 0x8000 if raw else len(packed)) + (piece if raw else packed)

    def finish(self):
        while self.open:
            self.flush()
        return bytes(self.done)


def listing(children):
    """Names of one folder. A group shares one piece of the inode table."""
    out, group = bytearray(), []

    def close():
        if group:
            (start, _), first = group[0][1], group[0][2]
            out.extend(struct.pack("<III", len(group) - 1, start, first))
            for name, (_, offset), number, kind in group:
                out.extend(struct.pack("<HhHH", offset, number - first, kind, len(name) - 1) + name)
            group.clear()

    for child in sorted(children):
        if group and (child[1][0] != group[0][1][0] or len(group) == 256):
            close()
        group.append(child)
    close()
    return bytes(out)


def image(files):
    """Return the image for {path: (data, mode)}."""
    root = {}
    for name, entry in files.items():
        *folders, leaf = name.split("/")
        folder = root
        for part in folders:
            folder = folder.setdefault(part, {})
        folder[leaf] = entry
    data, inodes, names = bytearray(bytes(96)), Metadata(), Metadata()
    count = 0

    def number_of(folder):
        return 1 + sum(number_of(child) if isinstance(child, dict) else 1 for child in folder.values())

    total = number_of(root)

    def add_file(content, mode):
        nonlocal count
        count += 1
        start, sizes = len(data), []
        for at in range(0, len(content), BLOCK):
            piece = content[at : at + BLOCK]
            packed = compress(piece)
            raw = len(packed) >= len(piece)
            data.extend(piece if raw else packed)
            sizes.append(len(piece) | 1 << 24 if raw else len(packed))
        inode = struct.pack("<HHHHIIIIII", FILE, mode & 0o7777, 0, 0, 0, count, start, NONE32, 0, len(content))
        return inodes.add(inode + struct.pack(f"<{len(sizes)}I", *sizes)), count, FILE

    def add_folder(folder, parent):
        nonlocal count
        count += 1
        number, children, links = count, [], 2
        for name, child in sorted(folder.items()):
            if isinstance(child, dict):
                links += 1
                children.append((name.encode(), *add_folder(child, number)))
            else:
                children.append((name.encode(), *add_file(*child)))
        text = listing(children)
        start, offset = names.add(text)
        # The stored size counts the two names "." and ".." as 3 bytes.
        inode = struct.pack("<HHHHIIIIHHI", FOLDER, 0o755, 0, 0, 0, number, start, links, len(text) + 3, offset, parent)
        return inodes.add(inode), number, FOLDER

    (root_start, root_offset), _, _ = add_folder(root, total + 1)
    inode_table = len(data)
    data += inodes.finish()
    name_table = len(data)
    data += names.finish()
    owners = Metadata()
    owners.add(struct.pack("<I", 0))
    owner_block = len(data)
    data += owners.finish()
    owner_table = len(data)
    data += struct.pack("<Q", owner_block)
    # Flags: no fragments (0x10) and no extended attributes (0x200). Compression 6 is zstd.
    data[:96] = struct.pack("<4sIIIIHHHHHHQQQQQQQQ", b"hsqs", total, 0, BLOCK, 0, 6, BLOCK.bit_length() - 1, 0x210, 1,
                            4, 0, root_start << 16 | root_offset, len(data), owner_table, NONE64, inode_table,
                            name_table, NONE64, NONE64)
    return bytes(data) + bytes(-len(data) % 4096)
