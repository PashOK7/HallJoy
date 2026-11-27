"""Replay exact MG75S HE RFv2.00 current-cache getter and normal-input boundaries.

Vendor binaries remain private; no device I/O or firmware writes.
"""
from pathlib import Path
import sys,struct,json,hashlib
from firmware_replay import thumb_machine,run_until
from unicorn.arm_const import UC_ARM_REG_SP,UC_ARM_REG_LR,UC_ARM_REG_R0,UC_ARM_REG_R1,UC_ARM_REG_R2,UC_ARM_REG_R4,UC_ARM_REG_R5
ROOT=Path(__file__).resolve().parents[1]/'.local/research/mg75s-log-message28-20261117'
image=(ROOT/'1674-firmwareRFFile.bin').read_bytes()
assert hashlib.sha256(image).hexdigest()=='1a4ab7c21d7269ed5a9bdf81f3b25280e1ce91371d7ae0b88b2a719f0e81c525'
u=thumb_machine(image,0x01000000,0x20000,0x10000)
COMMAND=0x24210;CACHE=0x22f8c;FLAG=0x2143b;STOP=0x01000100
# Independent manufacturer protocol constant, not inferred from the host fixture.
import re
producer=Path(__file__).resolve().parents[1]/'.local/research/monsgeek-20260922/26f7a06d.js'
producer_bytes=producer.read_bytes()
assert hashlib.sha256(producer_bytes).hexdigest()=='0812bc667ab566b19fadd528b0b4d45da2a1072f76682c6664a9384844a404c6'
assert int(re.search(r'FEA_CMD_GET_RF_VERSION=(\d+);',producer_bytes.decode('utf-8'))[1])==128

def run(entry,stops=None):
 u.reg_write(UC_ARM_REG_SP,0x2f000);u.reg_write(UC_ARM_REG_LR,STOP|1)
 return run_until(u,entry,stops or {STOP},budget=10000)

def getter(page,sub=7):
 u.mem_write(COMMAND,bytes([0xe5,sub,1,page,0,0,0,255])+bytes([255])*56)
 before=bytes(u.mem_read(0x20000,0x10000))
 run(0x0101e6c4)
 after=bytes(u.mem_read(0x20000,0x10000))
 # Stack is explicitly scratch, outside the state region.
 assert all(a==b or COMMAND<=0x20000+i<COMMAND+64 or 0x2e000<=0x20000+i<0x2f000 for i,(a,b) in enumerate(zip(before,after)))
 return bytes(u.mem_read(COMMAND,64))

def snapshot():
 data=b''.join(getter(page) for page in (107,108,109))
 return data[13:13+126]

# Execute the actual RF-version handler; dispatcher0x010237C6 selects0x80.
u.mem_write(COMMAND,bytes([128])+bytes(63));run(0x01022f70)
assert bytes(u.mem_read(COMMAND,3))==bytes([128,0,2])
# Host completion fence: command80 ignores payload8..63, and the exact
# handler returns that padding unchanged. Poison is reply scratch, not settings.
nonce_cases=0
for nonce in (0,1,0x1020304050607080,0xffffffffffffffff):
 request=bytearray([128,0,0,0,0,0,0,127]+[255]*56)
 request[8:16]=struct.pack('<Q',nonce)
 u.mem_write(COMMAND,bytes(request));before=bytes(u.mem_read(0x20000,0x10000))
 run(0x01022f70);after=bytes(u.mem_read(0x20000,0x10000))
 reply=bytes(u.mem_read(COMMAND,64))
 assert reply[:3]==bytes([128,0,2]) and reply[8:]==request[8:]
 assert all(a==b or COMMAND<=0x20000+i<COMMAND+64 or 0x20488<=0x20000+i<0x20490
            for i,(a,b) in enumerate(zip(before,after)))
 nonce_cases+=1
# 8F does not produce a USBversion in payload7/8: do not decode its stale tail.
u.mem_write(COMMAND,bytes([143])+bytes([0xa7])*63);run(0x01022f3c)
assert bytes(u.mem_read(COMMAND+7,2))==bytes([0xa7,0xa7])
# Legacy YC metadata differs from RY5088. 85 ignores argument1 and returns
# current profile;89 takes profile in1, page in2 and selects a read-only flash
# transfer at0x01040120+profile*512+page*64. No flash-write handler is executed.
for profile in range(8):
 u.mem_write(0x240f0,bytes([profile]));u.mem_write(COMMAND,bytes([133,255])+bytes(62));run(0x01022eca)
 assert bytes(u.mem_read(COMMAND,2))==bytes([133,profile])
 for page in range(8):
  u.mem_write(COMMAND,bytes([137,profile,page])+bytes(61));run(0x01022ce6)
  assert struct.unpack('<I',u.mem_read(0x2047c,4))[0]==0x01040120+profile*512+page*64
  assert struct.unpack('<I',u.mem_read(0x20488,4))[0]==64
u.mem_write(CACHE,bytes(i%50 for i in range(126)))
assert snapshot()==bytes(i%50 for i in range(126))
# FE is not a legacy current-depth subcommand; it leaves the request unchanged.
assert getter(0,254)[:4]==bytes([0xe5,254,1,0])
producer_cases=0
for branch in (0,1):
 for slot in range(126):
  row,col=divmod(slot,6)
  for depth in (0,1,9,10,19,20,21,30,31,32,40,49,0):
   u.mem_write(FLAG,b'\0');u.mem_write(0x203ec,bytes([depth]));u.mem_write(0x203ed,bytes([row]))
   u.reg_write(UC_ARM_REG_R4,row if branch==0 else col);u.reg_write(UC_ARM_REG_R5,col)
   if branch==0:entry=0x101d0b8;stop=0x101d104
   else:
    u.reg_write(UC_ARM_REG_R0,row);u.reg_write(UC_ARM_REG_R1,depth);u.reg_write(UC_ARM_REG_R2,6)
    entry=0x101dbba;stop=0x101dc0a
   run(entry,{stop});assert u.mem_read(CACHE+slot,1)==bytes([depth]);assert u.mem_read(FLAG,1)==b'\0'
   producer_cases+=1
# Independent values, stable hold and release from the real producer into getter.
expected=bytes((i*13)%50 for i in range(126));u.mem_write(CACHE,expected)
for _ in range(3):assert snapshot()==expected
for slot in (0,14,15,31,50,51,63,64,95,114,115,125):
 u.mem_write(CACHE+slot,b'\0');expected=expected[:slot]+b'\0'+expected[slot+1:]
 assert snapshot()==expected
# Exact monitor-off branch enters ordinary processing; monitor-on skips it.
for flag,wanted in ((0,0x101d616),(1,0x101d6e0)):
 u.mem_write(FLAG,bytes([flag]));u.mem_write(FLAG+2,b'\0');u.mem_write(FLAG+4,b'\0')
 assert run(0x101d5fe,{0x101d616,0x101d6e0,0x101d716})==wanted
result={'status':'PASS','image_sha256':hashlib.sha256(image).hexdigest(),'getter':'0x0101e6c4','command_ram':hex(COMMAND),'current_cache':hex(CACHE),'getter_subcommand':7,'pages':[107,108,109],'prefix_bytes':13,'channels':126,'converted_depth_producer_cases':producer_cases,'monitor_off_normal_processing':True,'monitor_on_skips_normal_processing':True,'read_only_state':True,'limits':'Exact getter/converted-depth store fragments; synthetic RAM and converted depths; ADC and normalization producer, live USB/RF timing and exact tester board/version not established.'}
# Calibrated source conversion, after the ADC/filter stage. No digital inputs.
for base,val in ((0x225b4,400),(0x223bc,1000),(0x221c4,400)):
 u.mem_write(base,struct.pack('<126H',*([val]*126)))
u.mem_write(FLAG,b'\0');u.mem_write(0x240f0,bytes(128));wave=[]
for raw in list(range(400,1001,5))+list(range(1000,399,-5)):
 u.mem_write(0x203e8,struct.pack('<i',raw));u.reg_write(UC_ARM_REG_R4,0);u.reg_write(UC_ARM_REG_R5,0)
 run(0x0101ccc8,{0x0101d104});wave.append(u.mem_read(CACHE,1)[0])
assert wave[0]==0 and wave[-1]==0 and max(wave)==40 and len(set(wave))==41
result.update(nonce_fence_cases=nonce_cases,legacy_metadata_cases=72,identity_usb_tail_untouched=True,conversion_cases=len(wave),conversion_levels=41,calibrated_full_scale=40,rf_version_command=128,rf_version_handler='0x01022F70',rf_version=512)
result['limits']='Exact getter, source conversion and cache stores; synthetic calibrated ADC after hardware/filter stage; no real USB/RF timing, boot/calibration acquisition or exact tester board/version proof.'
import argparse
parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--output',type=Path);args=parser.parse_args()
if args.output:
 with args.output.open('x',encoding='utf-8') as output:json.dump(result,output,indent=2)
print(json.dumps(result,indent=2))
