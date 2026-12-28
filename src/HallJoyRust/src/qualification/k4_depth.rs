//! HJO1 in-image tests. The only I/O is a deterministic response queue.
//! Reuse the production passive reader, session lease and profile encoder.
use super::{*,synthetic::{page,seal}};
use crate::qualification::ensure;
use std::{io,collections::VecDeque};

fn status()->Packet{
    let mut p=request(STATUS);
    p[8..12].copy_from_slice(b"HJO1");
    p[17]=2;
    p[18..20].copy_from_slice(&(onboard::MAX as u16).to_le_bytes());
    p
}

#[derive(Default)]
struct Script{
    queue:VecDeque<Packet>,
    commands:Vec<u8>,
    flushes:u32,
    time:u64,
    delay:u64,
    stop:bool,
    cancel_on_read:bool,
}
impl Transport for Script{
    fn now_ms(&self)->u64{self.time}
    fn cancelled(&self)->bool{self.stop}
    fn flush_read_queue(&mut self)->bool{self.flushes+=1;true}
    fn exchange(&mut self,req:&Packet)->Option<Packet>{
        if *req!=request(req[1]){return None;}
        self.commands.push(req[1]);
        self.queue.pop_front()
    }
    fn read(&mut self)->Option<Packet>{
        self.time+=self.delay;
        self.stop=self.cancel_on_read;
        self.queue.pop_front()
    }
}

pub(crate) fn passive()->io::Result<()>{
    use SessionError::*;
    let mut s=Session::default();
    let mut bus=Script::default();
    ensure(s.read_depths(&mut bus)==Err(Unverified)&&bus.flushes==0,"K4 missing session proof")?;
    let first=page(0,false,&[(0,1),(1,2),(4,65535),(36,32768),(75,1234)]);
    let tail=page(1,true,&[(113,6000)]);
    let mut busy=status();
    busy[16]=1;
    bus.queue.extend([busy,status(),first,tail,page(0,true,&[(113,6000)]),page(0,true,&[]),first]);
    ensure(s.prove_passive(&mut bus)==Err(Status)&&s.read_depths(&mut bus)==Err(Unverified),"K4 active mode admitted as passive")?;
    ensure(s.prove_capabilities(&mut bus)==Ok(true),"K4 passive proof")?;
    let mut frames=0;
    let exit=s.pump(&mut bus,|d|{
        let valid=match frames {
            0=>d[0]==1./65535.&&d[1]==2./65535.&&d[4]==1.&&d[36]==32768./65535.&&d[113]==6000./65535.,
            1=>d[..113].iter().all(|&v|v==0.)&&d[113]==6000./65535.,
            2=>d.iter().all(|&v|v==0.),
            _=>false,
        };
        frames+=1;
        ensure(valid,"K4 torn snapshot or release")
    })?;
    ensure(exit==Read&&frames==3&&s.read_depths(&mut bus)==Err(Unverified)&&bus.commands==[STATUS,STATUS,DEPTH,DEPTH,DEPTH,DEPTH]&&bus.flushes==6,"K4 disconnect did not revoke session")?;
    for expected in [Cancelled,FrameDeadline,InvalidFrame]{
        let mut last=tail;
        if expected==InvalidFrame{last[8]^=1;seal(&mut last);}
        let mut bus=Script{queue:[status(),first,last].into(),cancel_on_read:expected==Cancelled,delay:if expected==FrameDeadline{201}else{1},..Default::default()};
        ensure(s.prove_passive(&mut bus).is_ok()&&s.read_depths(&mut bus)==Err(expected)&&s.read_depths(&mut bus)==Err(Unverified),"K4 cancellation, timeout or changed sequence")?;
    }
    Ok(())
}

pub(crate) fn frames()->io::Result<()>{
    let mut compact=[0u8;130];
    compact[..12].copy_from_slice(&[1,1,100,0,7,0,0,0,10,0,0,0]);
    compact[12]=120;
    compact[125]=240;
    let crc=crc32(&compact[..126]);
    compact[126..].copy_from_slice(&crc.to_le_bytes());
    let mut dense=[0u8;256];
    dense[..8].copy_from_slice(b"HJK4\x01\x01\x00\x01");
    dense[8]=7;dense[12]=12;dense[20]=100;dense[22]=114;dense[23]=1;
    dense[250..252].copy_from_slice(&6000u16.to_le_bytes());
    let crc=crc32(&dense[..252]);
    dense[252..].copy_from_slice(&crc.to_le_bytes());
    let (mut seq,mut missing,mut seen,mut samples)=(0,0,0,[0;SLOTS]);
    let mut decode=|frame:&[u8]|{
        // SAFETY: the parser receives the exact slice length and exclusive
        // access to the four output buffers for the duration of this call.
        let ok=unsafe{halljoy_k4_onboard_frame_v1(frame.as_ptr(),frame.len(),7,&mut seq,&mut missing,&mut seen,&mut samples)};
        (ok==1,seq,missing,seen,samples[0],samples[113])
    };
    ensure(decode(&compact)==(true,10,0,1,32767,65535)&&decode(&compact)==(false,10,0,1,32767,65535),"K4 compact duplicate")?;
    ensure(decode(&dense)==(true,12,1,1,0,6000),"K4 dense sequence gap or release")?;
    dense[25]^=1;
    ensure(decode(&dense)==(false,12,1,1,0,6000),"K4 corrupt dense frame changed published sample")?;
    let mut sparse=Sparse::new();
    let pkt=page(0,true,&[(1,1234),(113,6000)]);
    ensure(sparse.append(&pkt)==Some(true)&&sparse.depth[0]==0&&sparse.depth[1]==1234&&sparse.depth[113]==6000&&sparse.append(&pkt).is_none(),"K4 sparse frame")?;
    Ok(())
}

#[derive(Default)]
struct Firmware{
    clock:u64,
    phase:u8,
    caps:u8,
    mode:bool,
    changed:Vec<u16>,
    uploaded:Vec<u8>,
    transfers:usize,
    snapshots:VecDeque<Packet>,
    beats:u32,
}
impl Transport for Firmware{
    fn now_ms(&self)->u64{self.clock}
    fn cancelled(&self)->bool{false}
    fn flush_read_queue(&mut self)->bool{true}
    fn read(&mut self)->Option<Packet>{ self.snapshots.pop_front() }
    fn exchange(&mut self,tx:&Packet)->Option<Packet>{
        let mut p=status();
        if tx[0]!=0xa9{return None;}
        p[1]=tx[1];
        p[17]=self.caps;
        let token=long(&tx[4..]);
        if self.phase!=0&&token!=1{return None;}
        match tx[1] {
            STATUS=>{}
            0x71 if self.phase==0&&tx[8..12]==*b"HJO1"=>self.phase=1,
            0x72 if self.mode=>{
                if tx[8]==0{self.uploaded.clear();}
                else if tx[8]!=1||self.uploaded.len()<4||long(&tx[12..])!=long(&self.uploaded[self.uploaded.len()-4..]){return None;}
            }
            0x73 if self.mode=>{
                let offset=usize::from(u16::from_le_bytes([tx[8],tx[9]]));
                let n=usize::from(tx[10]);
                if !(1..=21).contains(&n)||offset>self.uploaded.len()||offset+n>onboard::MAX{return None;}
                if self.uploaded.len()==offset{self.uploaded.resize(offset+n,0);}
                self.uploaded.get_mut(offset..offset+n)?.copy_from_slice(&tx[11..11+n]);
                self.transfers+=1;
            }
            0x74 if self.mode=>{
                let n=self.uploaded.len().checked_sub(4)?;
                if !onboard::SIZES.contains(&(n+4)) || crc32(&self.uploaded[..n])!=long(&self.uploaded[n..]){return None;}
                p[12..16].copy_from_slice(&self.uploaded[n..]);
                p[17]|=1;
            }
            0x75 if self.phase==1&&self.mode=>self.phase=2,
            0x76 if self.phase==2=>self.beats+=1,
            0x7e if self.phase==2=>return self.read(),
            0x77 if self.mode=>self.phase=0,
            _=>return None,
        }
        p[3]=self.phase;p[4]=u8::from(self.phase!=0||tx[1]==0x77);
        p[16]=u8::from(self.mode);
        Some(p)
    }
}
impl onboard::Channel for Firmware{
    fn reconnect(&mut self,revision:u16)->bool{
        if !matches!((revision,self.phase),(0x1213,1)|(0x1212,0)){return false;}
        self.mode=revision==0x1213;
        self.changed.push(revision);
        true
    }
}

pub(crate) fn onboard()->io::Result<()>{
    use onboard::{Committed,MAX,SIZES,wire::{Curve,Mapping,Profile}};
    let mut profile=Profile{mapping:Mapping{
        sides:[[255;8];8],triggers:[255;2],flags:0,sensitivity:0.1,buttons:[0;SLOTS],thresholds:[0;SLOTS]
    },curves:[Curve{x:[0.,0.,1.,1.],y:[0.,0.,1.,1.],weights:[50.,50.],linear:1,invert:0};SLOTS],overrides:[0;3072]};
    let mut wire=[0;MAX];
    profile.mapping.sides[0][0]=4;
    for (generation,size) in SIZES.into_iter().enumerate(){
        match generation{
            1=>profile.mapping.sides[0][1]=7,
            2=>{profile.mapping.buttons[8]=1;profile.mapping.thresholds[8]=150;}
            3=>{
                profile.overrides[..4].copy_from_slice(&[1,0,1,0]);
                profile.overrides[4..46].copy_from_slice(&profile.curves[0].bytes());
                profile.overrides[46..49].copy_from_slice(&[4,0,0]);
            }
            _=>{}
        }
        ensure(profile.encode(&mut wire)==Some(size)&&wire[3]==b'1'+generation as u8,"K4 HJP profile generation")?;
    }
    let mut s=onboard::Session::default();
    let mut bus=Firmware{caps:2|16|64,..Default::default()};
    let mut cache=Committed::default();
    ensure(s.open(&mut bus,&mut cache,&wire).is_some()&&s.active()&&s.firmware().binding_curves()&&bus.uploaded==wire,"K4 onboard lease and HJP4 upload")?;
    let writes=bus.transfers;
    ensure(s.update_committed(&mut bus,&mut cache,&wire)==Some(false)&&bus.transfers==writes,"K4 unchanged profile re-uploaded")?;
    profile.mapping.thresholds[8]=151;
    ensure(profile.encode(&mut wire)==Some(MAX)&&s.update_committed(&mut bus,&mut cache,&wire)==Some(true)&&bus.transfers>writes&&bus.transfers-writes<5&&bus.uploaded==wire,"K4 delta upload")?;
    let held=page(0,true,&[(4,12000),(7,65535)]);
    let mut release=page(0,true,&[]);
    release[8]+=1;
    seal(&mut release);
    let mut foreign=release;
    foreign[4]=2;
    seal(&mut foreign);
    bus.snapshots.extend([held,held,foreign,release]);
    bus.clock=80;
    ensure(s.depth(&mut bus).is_some_and(|d|d[4]==12000&&d[7]==65535)&&bus.beats==1&&s.depth(&mut bus).is_none()&&s.depth(&mut bus).is_none()&&s.depth(&mut bus)==Some([0;SLOTS]),"K4 heartbeat, duplicate or wrong session")?;
    ensure(s.stop(&mut bus,false)&&!s.active()&&!s.owns_lease()&&bus.changed==[0x1213,0x1212],"K4 clean exit and restore")
}
