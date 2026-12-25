//! LANGTU BOOM68-USB. Read-only slot and calibrated channel access.
//! See docs/current/BOOM68_USB_2026-11-14.md. In particular do not send
//! device-info (10), calibration or simulation requests on this firmware.
use super::{Output,Publisher,Transport};
use crate::{Depths,driveall};
use std::{io,time::Duration};

pub const USB:(u16,u16)=(0x0c45,0x80b5);
pub const PRODUCT:&str="BOOM68-USB";
pub const LAYOUT:&str="LANGTU BOOM68-USB ANSI";
pub const USAGE:u32=0xff68_0061;
const PHYSICAL:usize=67;
const FACTORY:[u16;128]=include!(concat!(env!("CARGO_MANIFEST_DIR"),"/catalog/boom68_slots.rs"));
const BASE:usize=0x9600;
const CODE:std::ops::Range<usize>=0xc000-BASE..0x1358c-BASE;
const STOCK:u64=0x1ea95d27cac2a12e;
const DEPTH:usize=0x600;
const AXIS:usize=0x1180;
const START:u64=1469598103934665603;
const MAX_WAIT:Duration=Duration::from_millis(500);

pub fn identity(id:(u16,u16), name:&str)->bool{id==USB && name.trim_end_matches(['\r','\n']).eq_ignore_ascii_case(PRODUCT)}
#[path="qualification/boom68.rs"]
mod fixture;
pub(crate) use fixture::qualify;
#[path="qualification/f75.rs"]
pub(crate) mod f75;
fn fingerprint(mut hash:u64,bytes:&[u8])->u64{
    for &b in bytes{hash=(hash^b as u64).wrapping_mul(1099511628211);}
    hash
}
fn invalid(message:&'static str)->io::Error{io::Error::new(io::ErrorKind::InvalidData,message)}
fn cancelled()->io::Error{io::ErrorKind::Interrupted.into()}

fn assigned(desc:&[u8],default:u16)->u16{
    match desc {
        [0,_,_,_]=>default,
        [2,mask,0,0] if mask.is_power_of_two()=>224+mask.trailing_zeros() as u16,
        [2,0,0xaf,0]=>0x409,
        [2,0,key @ (4..=0xa4|0xe0..=0xe7),0]=>*key as u16,
        _=>0
    }
}

struct Bus<'a,T>{
    wire:&'a mut T,input:usize,output:usize,chunk:usize,evidence:super::sonix::Summary,
}

impl<T:Transport> Bus<'_,T>{
    fn exchange(&mut self,cmd:u8,offset:usize,n:usize,body:&[u8])->io::Result<[u8;65]>{
        if self.wire.cancelled(){return Err(cancelled());}
        let offset=u16::try_from(offset).map_err(|_|invalid("BOOM68 address"))?.to_le_bytes();
        if n==0||n>self.chunk||(!body.is_empty()&&body.len()!=n){return Err(invalid("BOOM68 request"));}
        let mut request=[0xa5;64];
        request[..8].copy_from_slice(&[0xaa,cmd,n as u8,offset[0],offset[1],0,1,0]);
        request[8..8+body.len()].copy_from_slice(body);
        self.evidence.begin(self.wire.now());
        self.evidence.queries+=1;
        self.evidence.status+=u64::from(cmd==0x68);
        self.wire.write(&request[..self.output],Output::Interrupt)?;
        let deadline=self.wire.now()+MAX_WAIT;
        let mut report=[0;65];
        while self.wire.now()<deadline && !self.wire.cancelled(){
            let Some(size)=self.wire.read(&mut report[1..],deadline)?else{break;};
            if self.wire.cancelled(){return Err(cancelled());}
            if size!=self.input{return Err(invalid("BOOM68 incomplete reply"));}
            if report[1]==0x55 && report[2..6]==request[1..5]{
                self.evidence.replies+=1;
                return Ok(report);
            }
        }
        if self.wire.cancelled(){Err(cancelled())}else{Err(io::ErrorKind::TimedOut.into())}
    }
    fn blob<const N:usize>(&mut self,cmd:u8,offset:usize)->io::Result<[u8;N]>{
        let mut data=[0;N];
        for (i,dest) in data.chunks_mut(self.chunk).enumerate(){
            let page=self.exchange(cmd,offset+i*self.chunk,dest.len(),&[])?;
            dest.copy_from_slice(&page[9..9+dest.len()]);
        }
        Ok(data)
    }

    fn status_words(&mut self,slots:&[usize])->io::Result<[[u16;3];7]>{
        if slots.is_empty()||slots.len()>7{return Err(invalid("Sonix status count"));}
        let n=slots.len()*8;
        let mut data=[0;56];
        for (record,&s) in data.chunks_exact_mut(8).zip(slots){record[0]=s as u8;}
        let answer=self.exchange(0x68,0,n,&data[..n])?;
        if slots.iter().any(|s|*s!=0) && data[..n]==answer[9..9+n]{
            return Err(invalid("Sonix status echo"));
        }
        let mut words=[[0u16;3];7];
        if !driveall::halljoy_driveall_status_words(&answer,slots.len(),&mut words){
            return Err(invalid("Sonix bad status"));
        }
        if words[..slots.len()].iter().any(|v|v[2]>1000){return Err(invalid("Sonix status units"));}
        Ok(words)
    }
    fn reviewed(&mut self,expected:u64)->io::Result<Matrix>{
        let mut fp=START;
        for a in CODE.step_by(self.chunk){
            let n=(CODE.end-a).min(self.chunk);
            let page=self.exchange(0x12,a,n,&[])?;
            fp=fingerprint(fp,&page[9..9+n]);
        }
        // Read calibrated offsets only on the reviewed firmware.
        self.evidence.code[0]=fp;
        if fp!=expected{return Err(invalid("BOOM68 unrecognized depth table"));}
        let slots=self.blob::<128>(0x12,CODE.end)?;
        self.evidence.code[1]=fingerprint(START,&slots);
        let mut hardware=[u8::MAX;128];
        for (i,&slot) in slots.iter().enumerate(){
            let slot=slot as usize;
            if slot>=128||FACTORY[slot]==0{continue;}
            if hardware[slot]!=u8::MAX{return Err(invalid("BOOM68 ambiguous physical channel"));}
            hardware[slot]=i as u8;
        }
        if (0..128).any(|s|FACTORY[s]!=0&&hardware[s]==u8::MAX){
            return Err(invalid("BOOM68 missing physical channel"));
        }
        let axes=self.blob(0x16,AXIS)?;
        Ok(Matrix{hardware,slots,axes})
    }
}
struct Matrix{ hardware:[u8;128],slots:[u8;128],axes:[u8;128] }
struct Session<'a,T,F>{
    bus:Bus<'a,T>,
    outputs:Publisher<F>,
    keys:[u16;128],
    values:[f32;128],
}
impl<T:Transport,F:FnMut(&Depths)->io::Result<()>> Session<'_,T,F>{
    fn publish(&mut self)->io::Result<()>{
        if self.bus.wire.cancelled(){return Err(cancelled());}
        self.bus.evidence.batch(self.bus.wire);
        self.outputs.update(super::depth_frame(self.keys.iter().copied().zip(self.values.iter().copied())))
    }
    fn sample(&mut self,m:&Matrix,start:usize,count:usize)->io::Result<()>{
        let report=self.bus.exchange(0x16,DEPTH+2*start,2*count,&[])?;
        let mut depths=[0;28];
        if !driveall::halljoy_boom68_page(&report,count,&mut depths){return Err(invalid("BOOM68 depth frame"));}
        let mut any=false;
        for (i,&slot) in m.slots[start..start+count].iter().enumerate(){
            let s=slot as usize;
            if s>=128||FACTORY[s]==0{self.bus.evidence.ignored+=1;continue;}
            if depths[i]>1000{return Err(invalid("BOOM68 invalid travel"));}
            let stroke=if matches!(m.axes[s],4|5|7){340.0}else{330.0};
            let sample=(f32::from(depths[i])/stroke).min(1.0);
            self.bus.evidence.sample(s,depths[i],if stroke==340.0{34}else{33},None,self.values[s]!=sample);
            self.values[s]=sample;
            any=true;
        }
        if any{self.publish()?;}
        Ok(())
    }
    fn matrix(&mut self,mut m:Matrix,priority:&mut impl FnMut(&[u16],&mut [u8]))->io::Result<()>{
        let chunk=self.bus.chunk;
        let span=chunk/2;
        let mut background=0usize;
        let mut axis=0usize;
        let mut hot=[0u8;PHYSICAL];
        while !self.bus.wire.cancelled(){
            let mut classes=[0;128];
            priority(&self.keys,&mut classes);
            let mut n=0;
            for (slot,&class) in classes.iter().enumerate(){
                if class!=0&&m.hardware[slot]!=u8::MAX{
                    hot[n]=m.hardware[slot];n+=1;
                }
            }
            hot[..n].sort_unstable();
            let mut pos=0;
            while pos<n{
                let start=hot[pos] as usize;
                pos+=1;
                while pos<n && (hot[pos] as usize)<start+span{pos+=1;}
                self.sample(&m,start,hot[pos-1] as usize-start+1)?;
            }
            // Always advance background coverage. A binding must not starve
            // other keys and a switch change must refresh the stroke scale.
            if background<128{
                let n=span.min(128-background);
                self.sample(&m,background,n)?;
                background+=n;
            }else{
                let n=chunk.min(128-axis);
                let page=self.bus.exchange(0x16,AXIS+axis,n,&[])?;
                m.axes[axis..axis+n].copy_from_slice(&page[9..9+n]);
                axis+=n;
                if axis==128{axis=0;background=0;}
            }
        }
        Ok(())
    }
    fn status(&mut self,slots:&[usize])->io::Result<()>{
        let words=self.bus.status_words(slots)?;
        for (&s,v) in slots.iter().zip(words) {
            let sample=(v[2] as f32/330.0).min(1.0);
            self.bus.evidence.sample(s,v[2],33,Some(v[1]),self.values[s]!=sample);
            self.values[s]=sample;
        }
        self.publish()
    }
    fn trial(&mut self,priority:&mut impl FnMut(&[u16],&mut[u8]))->io::Result<()>{
        let positions:Vec<_>=(1..128).chain([0]).filter(|&i|FACTORY[i]!=0).collect();
        let batch=self.bus.chunk/8;
        self.status(&positions[..batch])?;
        let mut cursor=0;
        let mut group=Vec::with_capacity(PHYSICAL);
        while !self.bus.wire.cancelled(){
            let mut classes=[0;128];
            priority(&self.keys,&mut classes);
            group.clear();
            group.extend(positions.iter().copied().filter(|&s|classes[s]!=0));
            for slots in group.chunks(batch){self.status(slots)?;}
            group.clear();
            for _ in 0..positions.len(){
                let slot=positions[cursor];
                cursor=(cursor+1)%positions.len();
                if classes[slot]==0{group.push(slot);}
                if group.len()==batch{break;}
            }
            if !group.is_empty(){self.status(&group)?;}
        }
        Ok(())
    }
}

pub fn drive(
    io:&mut impl Transport, sizes:(usize,usize),
    priority:impl FnMut(&[u16],&mut[u8]), trial:impl FnOnce(),
    send:impl FnMut(&Depths)->io::Result<()>
)->io::Result<()>{
    run(io,sizes,STOCK,priority,trial,send)
}
fn run(
    io:&mut impl Transport,(input,output):(usize,usize),expected:u64,
    mut priority:impl FnMut(&[u16],&mut[u8]),trial:impl FnOnce(),
    send:impl FnMut(&Depths)->io::Result<()>
)->io::Result<()>{
    if !matches!(input,32|64)||!matches!(output,32|64){return Err(invalid("BOOM68 wrong collection"));}
    if io.cancelled(){return Ok(());}
    io.discard_pending()?;
    let evidence=super::sonix::Summary::new(USB,0xff68,(input,output),io.revision());
    let mut bus=Bus{wire:io,input,output,chunk:input.min(output)-8,evidence};
    let mut assigned_keys=FACTORY;
    if let Ok(data)=bus.blob::<512>(0x12,0){
        bus.evidence.metadata=true;
        for (i,record) in data.chunks_exact(4).enumerate(){
            if FACTORY[i]!=0{assigned_keys[i]=assigned(record,FACTORY[i]);}
        }
    }
    if bus.wire.cancelled(){return Ok(());}
    let map:Vec<_>=FACTORY.into_iter().zip(assigned_keys).filter(|&(factory,_)|factory!=0).collect();
    bus.evidence.mapped=PHYSICAL;
    let physical=bus.wire.stage_layout(LAYOUT,&map);
    let reviewed=bus.reviewed(expected);
    if bus.wire.cancelled(){return Ok(());}
    bus.evidence.route=if reviewed.is_ok(){3}else{1};
    let mut session=Session{bus,outputs:Publisher::new(send),keys:if physical{FACTORY}else{assigned_keys},values:[0.0;128]};
    let result=match reviewed{
        Ok(m)=>session.matrix(m,&mut priority),
        Err(_)=>{trial();session.trial(&mut priority)}
    };
    let cleanup=session.outputs.clear();
    session.bus.wire.sonix(&session.bus.evidence,false);
    if session.bus.wire.cancelled(){cleanup}else{result.and(cleanup)}
}
