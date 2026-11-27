"""Replay bounded slices of the FuryCube M30 HE v1.11 stock USB firmware.

Run with Python Unicorn and llvm-objdump using the official updater as input.
The updater is read as data. This program opens no HID device.
"""

import argparse
import hashlib
import json
import re
import struct
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

from unicorn import Uc, UC_ARCH_RISCV, UC_HOOK_CODE, UC_MODE_RISCV32
from unicorn import riscv_const as regs


UPDATER_SHA = '3e0d910f0b788b79773d49109b7592a0a783e808ab8588fa6b25ed68dae22f1b'
BASE = 0x5000
GP = 0x20000A70
ACTIVE = 0x200033DC
RELEASE_CACHE = 0x20001828
SCAN_DEPTH = 0x20001894
REPORT_DEPTH = 0x20001924
REPORT = GP + 0x364
REQUEST = GP + 0x164
FLASH_SETTINGS = 0x20100
STOP = 0x4000


def disassemble(image, objdump):
    # Wrap the raw RISC-V code as an ELF section at file-offset PCs.
    code = image[:0xADD8]
    names = b'\0.text\0.shstrtab\0'
    elf = struct.pack('<16sHHIIIIIHHHHHH', b'\x7fELF\x01\x01\x01' + bytes(9),
                      1, 243, 1, 0, 0, 52, 1, 52, 0, 0, 40, 3, 2)
    code_offset = len(elf) + 3 * 40
    section = struct.pack('<10I', 1, 1, 6, 0, code_offset, len(code), 0, 0, 2, 0)
    strings = struct.pack('<10I', 7, 3, 0, 0, code_offset + len(code), len(names), 0, 0, 1, 0)
    with TemporaryDirectory(prefix='halljoy-m30he-') as temp:
        path = Path(temp) / 'firmware.elf'
        with path.open('xb') as out:
            out.write(elf + bytes(40) + section + strings + code + names)
        args = [objdump, '-d', '--mattr=+c,+m,+zbb,+zba,+zbs,+xwchc', str(path)]
        return subprocess.run(args, check=True, capture_output=True, text=True, timeout=30).stdout


def reg(name):
    return getattr(regs, 'UC_RISCV_REG_' + name.upper())


class Replay:
    def __init__(self, image, listing, page_model=False):
        self.machine = Uc(UC_ARCH_RISCV, UC_MODE_RISCV32)
        self.machine.mem_map(0, 0x30000)
        self.machine.mem_write(BASE, image)
        self.machine.mem_map(0x20000000, 0x8000)
        self.page_model = page_model
        if page_model:
            self.machine.mem_map(0x08020000, 0x1000)
            self.machine.mem_write(0x08020100, image[0x1B100:0x1B200])
        self.machine.reg_write(reg('gp'), GP)
        self.machine.reg_write(reg('sp'), 0x20007800)
        self.instructions = {}
        for line in listing.splitlines():
            match = re.fullmatch(r'\s*([0-9a-f]+):\s+([0-9a-f]+)\s+(\S+)\s+(.+)', line)
            if not match:
                continue
            offset, encoding, op, args = match.groups()
            offset = int(offset, 16)
            raw = bytes.fromhex(encoding)[::-1]
            if image[offset:offset + len(raw)] == raw:
                self.instructions[BASE + offset] = (len(raw), op, args)
        self.writes = []
        self.page_operations = []

    def read(self, address, width=1):
        return int.from_bytes(self.machine.mem_read(address, width), 'little')

    def store(self, address, value, width=1):
        self.machine.mem_write(address, value.to_bytes(width, 'little'))

    def command(self, opcode, offset=0, payload=b'', count=None):
        header = bytes((len(payload) if count is None else count, offset & 255, offset >> 8, 0))
        checksum = (sum(header) + sum(payload)) & 255
        request = bytes((0x55, opcode, 0, checksum)) + header + payload
        self.store(GP - 0x7DE, 1)
        self.store(GP - 0x7CA, 1)
        self.machine.mem_write(REQUEST, request.ljust(64, b'\0'))
        self.run(0x1278)
        return bytes(self.machine.mem_read(REQUEST, 64))

    def run(self, offset):
        self.machine.reg_write(reg('ra'), STOP)

        def step(machine, pc, size, _):
            if pc == BASE + 0x1B0E:
                # The elapsed-time helper is due in every service iteration.
                machine.reg_write(reg('a0'), 1)
                machine.reg_write(reg('pc'), machine.reg_read(reg('ra')))
            elif pc - BASE in (0x4CC6, 0x4CFE, 0x91C4, 0x92CC):
                # The firmware uses private WCH CSRs for calibration/flash.
                machine.reg_write(reg('pc'), pc + size)
            elif self.page_model and pc - BASE in (0x434E, 0x436C, 0x437A, 0x43AC):
                offset = pc - BASE
                if offset in (0x437A, 0x43AC):
                    address = machine.reg_read(reg('a0'))
                    if address != 0x08020100:
                        raise RuntimeError(f'Unexpected flash page {address:#x}')
                    if offset == 0x437A:
                        page = b'\xff' * 256
                        self.page_operations.append('erase_settings_page')
                    else:
                        page = bytes(machine.mem_read(machine.reg_read(reg('a1')), 256))
                        self.page_operations.append('program_settings_page')
                    machine.mem_write(address, page)
                    machine.mem_write(FLASH_SETTINGS, page)
                machine.reg_write(reg('pc'), machine.reg_read(reg('ra')))
            elif pc == BASE + 0x91C2 and not self.page_model:
                # Substitute flash programming and erase with a byte copy.
                src, dst, count = (machine.reg_read(reg(r)) for r in ('a0', 'a1', 'a2'))
                dst -= 0x08000000
                if count != 1 or dst not in range(FLASH_SETTINGS + 7, FLASH_SETTINGS + 200, 64):
                    raise RuntimeError(f'Unmodeled flash operation at {dst:#x}, size {count}')
                value = self.read(src)
                self.writes.append((dst, value))
                self.store(dst, value)
                machine.reg_write(reg('pc'), machine.reg_read(reg('ra')))
            elif pc in self.instructions:
                length, op, args = self.instructions[pc]
                if length == 2 and op in ('lbu', 'lhu', 'sb', 'sh'):
                    match = re.fullmatch(r'(\w+), (-?0x[0-9a-f]+|\d+)\((\w+)\)', args)
                    if not match:
                        raise RuntimeError(f'Unmodeled WCH compressed operand at {pc:#x}')
                    dst, displacement, base = match.groups()
                    address = machine.reg_read(reg(base)) + int(displacement, 0)
                    width = 2 if op in ('lhu', 'sh') else 1
                    if op.startswith('l'):
                        machine.reg_write(reg(dst), self.read(address, width))
                    else:
                        self.store(address, machine.reg_read(reg(dst)) & ((1 << (8 * width)) - 1), width)
                    machine.reg_write(reg('pc'), pc + length)

        hook = self.machine.hook_add(UC_HOOK_CODE, step)
        try:
            self.machine.emu_start(BASE + offset, STOP, count=3000)
        finally:
            self.machine.hook_del(hook)
        if self.machine.reg_read(reg('pc')) != STOP:
            raise RuntimeError(f'Replay did not return for offset {offset:#x}')


def inspect(image, listing):
    handlers = struct.unpack_from('<243I', image, 0xA9C0)
    opcodes = [opcode for opcode, handler in enumerate(handlers) if handler != 0x66AE]
    if len(opcodes) != 28 or any(not BASE <= handlers[n] < BASE + 0xADD8 for n in opcodes):
        raise RuntimeError('Unexpected normal-control command routes')
    replay = Replay(image, listing)
    # Use the exact normal dispatcher to enable and restore each profile.
    # Record bytes changed in the active record and adjacent RAM separately.
    profiles = []
    for profile in range(3):
        replay.store(GP - 0x7B4, profile)
        settings = replay.machine.mem_read(FLASH_SETTINGS + profile * 64, 32)
        replay.machine.mem_write(ACTIVE, bytes(settings))
        offset = profile * 64 + 7
        adjacent = ACTIVE + offset
        if profile:
            replay.store(adjacent, 0xA5)
        for flag in (12, 4):
            replay.command(6, offset, bytes((flag,)))
            result = [profile, f'{adjacent:#010x}', replay.read(ACTIVE + 7),
                      replay.read(adjacent), replay.read(FLASH_SETTINGS + offset)]
            if result[2:] != [flag, flag, flag] or replay.writes[-1] != (FLASH_SETTINGS + offset, flag):
                raise RuntimeError(f'Unexpected profile write result {result}, flag {flag}')
            profiles.append(result)

    replay = Replay(image, listing, page_model=True)
    info = replay.command(3)
    if info[:30] != bytes.fromhex('aa030095160000001101') + b'Nov 24 2025,11:42:21':
        raise RuntimeError('The control reply no longer matches the reviewed fingerprint')
    initial = bytes(replay.machine.mem_read(FLASH_SETTINGS, 256))
    for offset, count in ((0, 4), (224, 8)):
        trigger = replay.command(0xA0, offset, count=count)
        if trigger[0:2] != b'\xaa\xa0' or trigger[4] != count or trigger[8] & 31:
            raise RuntimeError('Unexpected default profile trigger record')
    replay.machine.mem_write(ACTIVE, initial[:32])
    replay.command(6, 7, b'\x0c')
    enabled = bytes(replay.machine.mem_read(FLASH_SETTINGS, 256))
    if enabled != initial[:7] + b'\x0c' + initial[8:] or replay.read(ACTIVE + 7) != 12:
        raise RuntimeError('Profile zero activation changed more than the debug bit')
    # Model a profile change between activation and cleanup. Offset 7 is still
    # in bounds when the writer stages it before reloading the live profile.
    replay.store(GP - 0x7B4, 1)
    replay.machine.mem_write(ACTIVE, initial[64:96])
    sentinel = b'\x9b' * 128
    replay.machine.mem_write(ACTIVE + 32, sentinel)
    replay.command(6, 7, b'\x04')
    if (bytes(replay.machine.mem_read(FLASH_SETTINGS, 256)) != initial or
        bytes(replay.machine.mem_read(ACTIVE, 32)) != initial[64:96] or
        bytes(replay.machine.mem_read(ACTIVE + 32, len(sentinel))) != sentinel or
        replay.page_operations != ['erase_settings_page', 'program_settings_page'] * 2):
        raise RuntimeError('Profile zero cleanup failed after a profile switch')
    page_operations = replay.page_operations

    replay = Replay(image, listing)
    replay.store(ACTIVE + 7, 4)
    replay.store(GP + 0x71C, 0x123, 4)
    replay.command(0xA8)
    calibration_on = [replay.read(ACTIVE + 7), replay.read(GP - 0x75F), replay.read(GP - 0x760)]
    replay.command(0xA9)
    calibration_off = [replay.read(ACTIVE + 7), replay.read(GP - 0x75F), replay.read(GP - 0x760)]
    if calibration_on != [12, 1, 2] or calibration_off != [12, 0, 0] or replay.writes:
        raise RuntimeError(f'Unexpected calibration lifecycle {calibration_on}, {calibration_off}')
    if replay.read(0x200013CC, 4) != 0x123 * 8:
        raise RuntimeError('Calibration did not change the modeled reference buffer')

    replay = Replay(image, listing)
    replay.store(GP - 0x758, 25)

    def set_depth(key, depth):
        replay.store(SCAN_DEPTH + key * 2, depth, 2)
        replay.store(REPORT_DEPTH + key * 2, depth, 2)

    set_depth(9, 127)
    set_depth(14, 210)
    replay.run(0x4C08)
    if replay.read(GP - 0x7A5):
        raise RuntimeError('Analog report queued while the debug flag is clear')
    replay.store(ACTIVE + 7, 12)

    def consume(expected_hid, expected_depth):
        replay.run(0x4C08)
        packet = replay.machine.mem_read(REPORT, 64)
        result = [packet[0], packet[3], int.from_bytes(packet[6:8], 'big'), replay.read(GP - 0x7A5)]
        if result != [0xA0, expected_hid, expected_depth, 1]:
            raise RuntimeError(f'Unexpected queued sample {result}')
        # Model endpoint acceptance. The firmware scheduler clears this flag
        # at 0x29c4 after its endpoint call accepts the queued packet.
        replay.store(GP - 0x7A5, 0)
        return result[1:3]

    samples = [consume(0x1A, 127), consume(0x04, 210)]
    set_depth(9, 0)
    samples.append(consume(0x1A, 0))
    if replay.read(RELEASE_CACHE + 14 * 2, 2) != 210:
        raise RuntimeError('Releasing W changed the cached depth of A')
    set_depth(14, 0)
    samples.append(consume(0x04, 0))
    set_depth(9, 9)
    replay.run(0x4C08)
    if replay.read(GP - 0x7A5):
        raise RuntimeError('Shallow 0.09 mm value changed the zero state')
    set_depth(9, 10)
    samples.append(consume(0x1A, 10))
    set_depth(9, 370)
    samples.append(consume(0x1A, 375))
    return {'normal_dispatch_routes': len(opcodes), 'default_dispatch_routes': 243 - len(opcodes),
            'profile_ram_address_active_adjacent_flash': profiles,
            'profile_zero_page_operations_after_switch': page_operations,
            'calibration_on_off': [calibration_on, calibration_off], 'queued_hid_depth': samples}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('updater', type=Path)
    parser.add_argument('--objdump', default='llvm-objdump')
    args = parser.parse_args()
    updater = args.updater.read_bytes()
    if hashlib.sha256(updater).hexdigest() != UPDATER_SHA:
        parser.error('expected the pinned FuryCube M30 HE v1.11 updater')
    image = updater[0x241BF8:0x241BF8 + 155824]
    result = inspect(image, disassemble(image, args.objdump))
    print(json.dumps(result))


if __name__ == '__main__':
    main()
