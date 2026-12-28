"""Verify the MX 8.2 Pro TMR v321 feature handlers with synthetic memory.

Pass the unmodified download (raw DEFLATE) from the vendor updater. Nothing
is sent to an actual keyboard. No firmware or factory images are bundled.
The ADC, GPIO, USB scheduler and host permissions are not emulated.
"""
import argparse
import hashlib
from pathlib import Path
import struct
import zlib

from unicorn import Uc, UC_ARCH_ARM, UC_MODE_THUMB
from unicorn.arm_const import (
    UC_ARM_REG_SP, UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_R7,
    UC_ARM_REG_R9, UC_ARM_REG_R10, UC_ARM_REG_R11,
)


def review(path):
    if not __debug__:
        raise RuntimeError("Run with assertions enabled")
    payload = path.read_bytes()
    assert hashlib.sha256(payload).hexdigest() == "9720b7ccf0ee6e76f1dc415972f9da56b08bff36118c3d8531a9871a26eef44c"
    data = zlib.decompress(payload, -15)
    assert hashlib.sha256(data).hexdigest() == "32f7f752839c1d092ff7165ec53a27f98042aebe64c1fd36ee1410359c967c6c"
    base = 0x08000000
    stop = base + 0x60000
    command = 0x2000EDEC
    table = 0x200096A0
    monitor = 0x20009EDD
    report = 0x2000DD4C
    cpu = Uc(UC_ARCH_ARM, UC_MODE_THUMB)
    cpu.mem_map(base, 0x80000)
    cpu.mem_write(base, data)
    cpu.mem_map(0x20000000, 0x20000)
    cpu.mem_map(0x40020000, 0x1000)

    def run(offset, until=stop):
        cpu.reg_write(UC_ARM_REG_SP, 0x2001FE00)
        cpu.reg_write(UC_ARM_REG_LR, stop | 1)
        cpu.emu_start((base + offset) | 1, until, count=5000)
        assert cpu.reg_read(UC_ARM_REG_PC) == until

    def request(op, arg=0, sub=0, page=0):
        header = bytes([op, arg, sub, page, 0, 0, 0, (255-op-arg-sub-page) & 255])
        cpu.mem_write(command, b"\1\0" + header + bytes([255 if op == 0xE5 else 0]) * 56)
        run(0x15E24)
        assert cpu.mem_read(command, 1) == b"\0"
        return bytes(cpu.mem_read(command + 2, 64))

    for straps, board in [(0, 0), (1, 2494), (2, 3098)]:
        cpu.mem_write(0x40020810, bytes([straps]))
        assert request(0x8F)[:9] == struct.pack("<BIHH", 0x8F, board, 0, 0x321)

    # Real producer after the ADC calculation and before further key processing.
    # The normal USB sending branch writes the interrupt packet to the queue.
    cpu.mem_write(0x200074F8 + 0x28, b"\1")
    expected = bytearray(256)
    for enabled in (1, 0):
        request(0x1B, enabled)
        assert cpu.mem_read(monitor, 1) == bytes([enabled])
        for down in (True, False):
            for slot in range(102):
                col, row = divmod(slot, 6)
                value = 10 + (slot * 37) % 291 if down else 0
                cpu.mem_write(0x20000008, struct.pack("<H", value))
                cpu.mem_write(report, bytes(5))
                cpu.reg_write(UC_ARM_REG_R7, 0x20005200)
                cpu.reg_write(UC_ARM_REG_R9, row)
                cpu.reg_write(UC_ARM_REG_R10, 0x200095E4)
                cpu.reg_write(UC_ARM_REG_R11, col)
                run(0xF2E0, base + 0xF352)
                event = struct.pack("<BBHB", 5, 0x1B, value, slot)
                assert cpu.mem_read(report, 5) == (event if enabled else bytes(5))
                struct.pack_into("<H", expected, slot * 2, value)
            assert cpu.mem_read(table, 256) == expected
            assert b"".join(request(0xE5, 0xFE, 1, p) for p in range(4)) == expected
    print("MX82_V321 PASS identities=2 gpio_unselected=1 producer_cases=408 pages=16 stop=1")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("firmware", type=Path)
    review(parser.parse_args().firmware)
