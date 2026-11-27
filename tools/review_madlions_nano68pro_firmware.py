"""Replay Nano68 Pro 373B:106D stock v1.08 with modeled flash and USB readiness."""

import argparse
import hashlib
import json
import re
import struct
from pathlib import Path

from unicorn import UC_HOOK_CODE, UcError

from review_furycube_m30he_firmware import BASE, STOP, Replay, disassemble, reg


SHA256 = '47c047bb05a3d087f9d293e7e01618517abec5def17e6974de78c2f66f3e0cba'
GP = 0x20000990
SETTINGS = 0x20100
FLASH_PAGE = 0x08020100
ACTIVE = 0x20002DB8
REQUEST = GP + 0x158
PENDING = GP - 0x79A
REPORT = GP + 0x384
DEPTH = 0x20001D18
REPORT_DEPTH = 0x20001E38


class NanoReplay(Replay):
    def __init__(self, image, listing):
        super().__init__(image, listing, page_model=True)
        self.machine.reg_write(reg('gp'), GP)
        self.machine.reg_write(reg('mstatus'), 0x6000)
        self.machine.mem_write(ACTIVE, bytes(self.machine.mem_read(SETTINGS, 64)))

    def run(self, offset):
        self.machine.reg_write(reg('ra'), STOP)

        def step(machine, pc, size, _):
            address = pc - BASE
            if address == 0x1B38:
                machine.reg_write(reg('a0'), 1)
            elif address in (0x3F04, 0x3F22, 0x3F30, 0x3F62):
                if address in (0x3F30, 0x3F62):
                    page = machine.reg_read(reg('a0'))
                    assert page == FLASH_PAGE, hex(page)
                    data = (b'\xff' * 256 if address == 0x3F30
                            else bytes(machine.mem_read(machine.reg_read(reg('a1')), 256)))
                    machine.mem_write(page, data)
                    machine.mem_write(SETTINGS, data)
                    self.page_operations.append('erase' if address == 0x3F30 else 'program')
            elif address in (0x966C, 0x9694, 0x9774, 0x5368, 0x53AA):
                machine.reg_write(reg('pc'), pc + size)
                return
            elif pc in self.instructions:
                length, op, args = self.instructions[pc]
                if length != 2 or op not in ('lbu', 'lhu', 'sb', 'sh'):
                    return
                operand, displacement, base = re.fullmatch(
                    r'(\w+), (-?0x[0-9a-f]+|\d+)\((\w+)\)', args).groups()
                pointer = machine.reg_read(reg(base)) + int(displacement, 0)
                width = 2 if op in ('lhu', 'sh') else 1
                if op.startswith('l'):
                    machine.reg_write(reg(operand), self.read(pointer, width))
                else:
                    self.store(pointer, machine.reg_read(reg(operand)) & ((1 << (8 * width)) - 1), width)
                machine.reg_write(reg('pc'), pc + length)
                return
            else:
                return
            machine.reg_write(reg('pc'), machine.reg_read(reg('ra')))

        hook = self.machine.hook_add(UC_HOOK_CODE, step)
        try:
            self.machine.emu_start(BASE + offset, STOP, count=12000)
        except UcError as error:
            raise RuntimeError(f'{offset:#x}: stopped at {self.machine.reg_read(reg("pc"))-BASE:#x}') from error
        finally:
            self.machine.hook_del(hook)
        assert self.machine.reg_read(reg('pc')) == STOP, hex(self.machine.reg_read(reg('pc')))

    def command(self, opcode, offset=0, payload=b'', count=None):
        head = bytes((len(payload) if count is None else count, offset & 255, offset >> 8, 0))
        request = bytes((0x55, opcode, 0, (sum(head) + sum(payload)) & 255)) + head + payload
        self.store(GP - 0x7CE, 1)
        self.store(GP - 0x7BA, 1)
        self.machine.mem_write(REQUEST, request.ljust(64, b'\0'))
        self.run(0x123E)
        return bytes(self.machine.mem_read(REQUEST, 64))


def inspect(image, listing):
    handlers = struct.unpack_from('<243I', image, 0xABEC)
    assert handlers[5:7] == (0x6602, 0x65FC)
    assert handlers[0xAA] == 0x66D6
    replay = NanoReplay(image, listing)
    info = replay.command(3)
    assert info[:30] == b'\xaa\x03\x00\x81\x16\x00\x00\x00\x08\x01Nov  8 2024,17:33:10', info.hex()
    expected = bytes(replay.machine.mem_read(SETTINGS, 256))
    original = expected[7]
    assert not original & 8
    assert replay.command(5, 0, count=56)[8:] == expected[:56]
    replay.command(6, 7, bytes((original | 8,)))
    assert bytes(replay.machine.mem_read(SETTINGS, 256)) == expected[:7] + bytes((original | 8,)) + expected[8:]
    assert bytes(replay.machine.mem_read(ACTIVE, 64)) == expected[:7] + bytes((original | 8,)) + expected[8:64]
    replay.command(6, 7, bytes((original,)))
    assert bytes(replay.machine.mem_read(SETTINGS, 256)) == expected
    assert bytes(replay.machine.mem_read(ACTIVE, 64)) == expected[:64]
    assert replay.page_operations == ['erase', 'program', 'erase', 'program']

    flash_operations = list(replay.page_operations)
    replay.command(0xA8)
    assert replay.read(ACTIVE + 7) == (original | 8)
    assert replay.read(GP - 0x744) == 1 and replay.read(GP - 0x745) == 3
    replay.command(0xA9)
    assert replay.read(GP - 0x744) == 0 and replay.read(ACTIVE + 7) == (original | 8)
    assert replay.page_operations == flash_operations

    replay = NanoReplay(image, listing)
    replay.store(ACTIVE + 7, original | 8)
    factory = [image[0xD050+3*i:0xD053+3*i] for i in range(72)]
    physical = [key.hex() for key in factory if any(key)]
    assert len(set(physical)) == 68
    # Default Arbiter switch index in the active trigger cache.
    for slot in range(72):
        replay.store(0x20002300 + slot * 8, 6)
    def sample(slot, depth):
        replay.store(DEPTH + slot * 2, depth, 2)
        replay.store(REPORT_DEPTH + slot * 2, depth, 2)
        replay.run(0x52B4)
        if not replay.read(PENDING):
            return None
        data = bytes(replay.machine.mem_read(REPORT, 64))
        assert data[:4] == b'\xa0' + factory[slot], data.hex()
        replay.store(PENDING, 0)
        return [data[1:4].hex(), int.from_bytes(data[6:8], 'big'), int.from_bytes(data[14:16], 'big')]

    replay.store(ACTIVE + 7, original)
    assert sample(64, 105) is None
    replay.store(ACTIVE + 7, original | 8)
    assert sample(64, 4) is None
    results = [sample(64, 105), sample(9, 201), sample(64, 0), sample(9, 0),
               sample(50, 172), sample(50, 0), sample(7, 333), sample(7, 0)]
    assert [x[1:] for x in results] == [[x, 350] for x in (105, 201, 0, 0, 172, 0, 333, 0)]
    return dict(info=info.hex(), flash_operations=flash_operations, factory_descriptors=physical,
                calibration_flags=[1, 3, 0], samples=results,
                dispatch_routes=sum(x != 0x66D6 for x in handlers))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('image', type=Path)
    args = parser.parse_args()
    image = args.image.read_bytes()
    if hashlib.sha256(image).hexdigest() != SHA256:
        parser.error('expected the official Nano68 Pro 373B:106D v1.08 image')
    print(json.dumps(inspect(image, disassemble(image, 'llvm-objdump'))))


if __name__ == '__main__':
    main()
