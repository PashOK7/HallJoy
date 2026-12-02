from pathlib import Path
from hashlib import sha256
import struct
import capstone
from unicorn import UC_HOOK_MEM_WRITE
from unicorn.arm_const import (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R4, UC_ARM_REG_R5,
                               UC_ARM_REG_R6, UC_ARM_REG_R7, UC_ARM_REG_SP)
from firmware_replay import run_until, thumb_machine
root=Path(__file__).resolve().parents[1]/'.local/research/hator65-1809-20261129'
images={
  2876: ('888872ead104eab5340b6fea9c275929a6dfc5b685971b7b3e3440a22b850b07',0),
  2919: ('872d9e167d5ad0e741cfff0d5ebe2f1511ddc3739c3429066f765ef70d2a93f6',0),
  2920: ('b36d93d3f669e203e677a611bbd7821c288e5a48c63bddda970c556cf6e9c4c4',0x20),
}
image_base=0x08005000
dis=capstone.Cs(capstone.CS_ARCH_ARM,capstone.CS_MODE_THUMB)
for board,(digest,shift) in images.items():
    blob=(root/f'{board}-firmwareFile.bin').read_bytes()
    assert sha256(blob).hexdigest()==digest
    usb=blob.index(bytes.fromhex('9a370918'))
    assert blob[usb+4:usb+6] in (b'\x19\x05',b'\x15\x05',b'\x18\x05')
    image=blob
    assert struct.unpack_from('<I',image,0x204)[0]==0x08005501
    boot=thumb_machine(image,image_base)
    run_until(boot,0x080053e8,{0x080054ac},budget=1000000)
    ram=boot.mem_read(0x20000000,0x20000)
    usb_device=bytes.fromhex('12010002000000409a370918')+blob[usb+4:usb+6]+bytes.fromhex('01020001')
    control=bytes.fromhex('06ffff0902a10109021580257f95407508b102c0')
    travel=bytes.fromhex('06ffff0901a10185050901150026ff007508951f8102c0')
    assert ram.count(usb_device)==1 and ram.count(control)==1 and ram.count(travel)==1
    print(f'HATOR65_USB=PASS board={board} device={usb_device.hex()} control={control.hex()} input={travel.hex()}')
    def ins(address):
        return next(dis.disasm(image[address-image_base:address-image_base+4],address))
    def literal(address):
        i=ins(address); assert i.mnemonic.startswith('ldr') and '[pc, #' in i.op_str
        off=int(i.op_str.split('#')[1][:-1],0)
        return struct.unpack_from('<I',image,((address+4)&~3)+off-image_base)[0]
    # Drive the actual Feature dispatcher with the Bit7 checksum. Its USB
    # buffer begins two bytes before the protocol opcode.
    dispatch=0x0801aacc-shift
    terminal=0x0801b710-shift
    proto=literal(dispatch)
    for opcode in (0x8f,0x80,0xe6):
        probe=thumb_machine(image,image_base)
        payload=bytes((0,0,opcode))+bytes(6)+bytes((255-opcode,))+bytes(58)
        probe.mem_write(proto,payload)
        probe.reg_write(UC_ARM_REG_R4,proto)
        probe.reg_write(UC_ARM_REG_R7,0)
        run_until(probe,dispatch,{terminal})
        reply=bytes(probe.mem_read(proto,16))
        if opcode==0x8f:
            assert reply[2]==opcode and reply[3:5]==struct.pack('<H',board)
            assert reply[9:11]==blob[usb+4:usb+6]
        else:
            assert reply==payload[:16]  # Unimplemented metadata opcodes.

    m=thumb_machine(image,image_base)
    writes=[]
    m.hook_add(UC_HOOK_MEM_WRITE,lambda _, access, addr, size, v, __: writes.append((addr,size)))
    reply=literal(0x8006362)
    table=literal(0x8006368)+0x10bc
    stack=0x2001f000
    for frame,(a,b) in enumerate(((112,59),(285,59),(285,0))):
        values=[0]*128
        for page in range(4):
            values[page*32+4]=a+page
            values[page*32+11]=b
        packed=struct.pack('<128H',*values)
        m.mem_write(table,packed)
        for page in range(4):
            m.mem_write(reply,bytes([0,0,0xe5,0xfe,1,page])+bytes(64))
            writes.clear()
            m.reg_write(UC_ARM_REG_SP,stack)
            run_until(m,0x8006360,{0x800566c})
            assert (m.reg_read(UC_ARM_REG_R0),m.reg_read(UC_ARM_REG_R1),m.reg_read(UC_ARM_REG_R2))==(reply+2,table+64*page,64)
            assert all(stack-64<=addr<stack for addr,_ in writes),writes
            assert m.mem_read(table,256)==packed
    start=0x801ab9a-shift
    dispatchReply=reply
    flag=literal(start)+0x975
    for enabled in (1,0):
        m.mem_write(dispatchReply+3,bytes([enabled]))
        m.reg_write(UC_ARM_REG_R0,0x1b)
        m.reg_write(UC_ARM_REG_R4,dispatchReply)
        writes.clear()
        run_until(m,start,{0x801aba6-shift})
        assert m.mem_read(flag,1)==bytes([enabled]) and writes==[(flag,1)],writes
    usbfmt=next(i for i in range(0x80191f0,0x8019270,2) if image[i-image_base:i-image_base+6]==bytes.fromhex('0520dff82cc0'))
    packet=literal(usbfmt+2)
    for slot,depth in ((13,0x0125),(19,0)):
        for reg,value in ((UC_ARM_REG_R7,0x1b),(UC_ARM_REG_R6,depth&255),(UC_ARM_REG_R5,depth>>8),(UC_ARM_REG_R4,slot)):
            m.reg_write(reg,value)
        run_until(m,usbfmt,{usbfmt+36})
        assert m.mem_read(packet,5)==struct.pack('<BBHB',5,0x1b,depth,slot)
    print(f'HATOR65_REPLAY=PASS board={board} usb=379A:1809 e5_pages=12 independent_channels=1 releases=1 flag={flag:#x} enable_disable_ram_only=1 frame_05_1b=1')
