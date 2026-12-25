use super::{Receipt,Trace,ensure,replay::Replay};
use crate::vendor_hid::{self,steelseries::{self,Model},Output};
use std::io;

#[derive(Copy,Clone,PartialEq,Eq,Debug)]
enum Mini{
    Ansi,Region,Unknown,Partial,Others,Timeout,Late,
    Receiver,Nordic,Stm,Busy,Offline,Transport,LayoutLost,Unsynced,
    Mismatch,Uncalibrated,Invalid,
}

fn mini_wire(mode:Mini,radio:bool)->Replay{
    use Mini::*;
    Replay::new(move|w,q,m|{
        ensure(m==Output::Interrupt&&q.len()==64,"Mini framing")?;
        let mut p=vec![0;64];
        if mode==Transport{return Err(io::ErrorKind::PermissionDenied.into());}
        match q[0]{
            0x90|0xd0=>{
                p[..7].copy_from_slice(b"3.24.1\0");
                if (mode==Receiver&&q[0]==0x90)||(mode==Nordic&&q[0]==0xd0){p[5]=b'3';}
                if mode==Offline&&q[0]==0xd0{p[..2].copy_from_slice(&[0x40,0x0f]);}
            }
            0xb4|0xf4=>{
                ensure(q[0]==if radio{0xf4}else{0xb4},"Mini layout route")?;
                match mode{
                    Region=>p[5]=3,
                    Unknown=>p[0]=0xff,
                    Others=>p[2]=1,
                    Timeout|Late|Unsynced=>return Ok(()),
                    LayoutLost=>return Err(io::ErrorKind::NotConnected.into()),
                    _=>{}
                }
            }
            5|0x45=>{
                ensure(q[0]==if radio{0x45}else{5},"Mini controller")?;
                let count=q[2] as usize;
                let offset=q[3] as usize;
                match q[1]{
                    0x90=>{
                        p[..7].copy_from_slice(b"3.24.1\0");
                        if mode==Stm{p[0]=b'2';}
                    }
                    0xb1=>{
                        if offset==0&&mode==Late{w.replies.push_back(vec![0;64]);}
                        if mode==Unsynced{return Ok(());}
                        p[..4].copy_from_slice(&[0xb1,q[2],q[3],0]);
                        if mode==Mismatch{p[2]^=1;}
                        for (i,pair) in p[4..].chunks_exact_mut(4).take(count).enumerate(){
                            if mode==Uncalibrated||(mode==Partial&&i+offset==3){continue;}
                            pair[..2].copy_from_slice(&1000u16.to_le_bytes());
                            pair[2..].copy_from_slice(&2000u16.to_le_bytes());
                        }
                    }
                    0xa2=>{
                        let frame=w.writes.iter().filter(|(p,_)|p[1]==0xa2&&p[3]==0).count();
                        if frame>3{w.replies.push_back(vec![]);return Ok(());}
                        for (i,sample) in p.chunks_exact_mut(2).take(count).enumerate(){
                            let raw:u16=match(offset+i,frame){
                                (29,1) if mode==Invalid=>4096,
                                (29,1)=>1500,
                                (31,1|2)=>2000,
                                (27|40|41|55|65,_) if mode==Others=>0xffff,
                                _=>1000,
                            };
                            sample.copy_from_slice(&raw.to_le_bytes());
                        }
                        if mode==Busy && frame==2{p[..2].copy_from_slice(&[0x40,0x0a]);}
                    }
                    _=>return Err(io::ErrorKind::Unsupported.into()),
                }
            }
            _=>return Err(io::ErrorKind::Unsupported.into())
        }
        w.replies.push_back(p);
        Ok(())
    })
}

fn model(pid:u16,feature:usize)->io::Result<Model>{
    let m=Model::from_usb((0x1038,pid)).ok_or_else(||io::Error::other("missing Apex identity"))?;
    ensure(steelseries::COLLECTION==0xffc0_0001&&steelseries::PAYLOAD==64&&m.feature_payload()==feature,"Apex descriptor")?;
    Ok(m)
}
fn refused_shapes(r:&mut Receipt,pid:u16)->io::Result<()>{
    r.refused(Model::from_usb((0x1ca6,pid)).is_none()&&Model::from_usb((0x1038,0xffff)).is_none(),"foreign Apex ID")?;
    r.refused(steelseries::COLLECTION!=0xffc0_0002,"wrong Apex usage")
}
pub(super) fn mini(radio:bool)->io::Result<Receipt>{
    use Mini::*;
    let pid=if radio{0x1624}else{0x1626};
    let m=model(pid,641)?;
    let mut r=Receipt::default();
    let mut positives=vec![Ansi,Region,Unknown,Partial];
    let mut negatives=vec![Nordic,Stm,Mismatch,Uncalibrated,Invalid];
    if radio{negatives.extend([Receiver,Offline,Busy,Timeout]);}
    else{positives.extend([Others,Timeout,Late]);negatives.extend([Transport,LayoutLost,Unsynced]);}
    for case in positives{
        let mut w=mini_wire(case,radio);
        w.accept_map=true;
        let mut tr=Trace::default();
        let mut pairs=vec![];
        m.drive(&mut w,|v|{pairs.push([v[4],v[7]]);tr.frame(v)})?;
        ensure(pairs==[[0.5,1.0],[0.,1.0],[0.,0.]],"incomplete Apex Mini frame")?;
        if matches!(case,Ansi|Region|Partial){
            let Some((layout,pairs))=w.staged else{return Err(io::Error::other("missing Apex Mini layout"));};
            ensure(layout=="SteelSeries Apex Pro Mini Wireless ANSI"&&pairs.len()==61,"Apex Mini factory map")?;
            r.record("physical_channels",pairs.len());
        }else{
            ensure(w.staged.is_none(),"unverified Apex layout selected")?;
        }
        r.sample(&tr)?;
    }
    refused_shapes(&mut r,pid)?;
    for case in negatives{
        let mut w=mini_wire(case,radio);
        let mut tr=Trace::default();
        let err=m.drive(&mut w,|v|tr.frame(v));
        r.refused(err.is_err()&&if case==Busy{tr.released&&tr.final_neutral}else{tr.frames==0},"bad Apex Mini session")?;
    }
    r.record(if radio{"layout_auto"}else{"layout_fallback"},1);
    r.record("proof_to_subscribe",1);
    Ok(r)
}

#[derive(Copy,Clone,PartialEq)]
enum Gen3{Region,Assignments,Refresh,Version,Geometry,Calibration,Fault}

fn gen3_wire(mode:Gen3)->Replay{
    use Gen3::*;
    let index=std::cell::Cell::new(0usize);
    Replay::new(move|w,q,m|{
        ensure(m==Output::Interrupt&&q.len()==64,"Gen 3 framing")?;
        let mut p=vec![0u8;64];p[0]=q[0];
        match q[0]{
            0x90=>p[2..9].copy_from_slice(if mode==Version{b"1.19.8\0"}else{b"1.19.7\0"}),
            0xf2=>p[2]=if mode==Geometry{4}else{0},
            0xf5 if mode==Region=>return Ok(()),
            0xf5=>p[2]=3,
            0xf3 if q[1]==0x51=>{
                p[2..5].copy_from_slice(&[0x51,0,q[3]]);
                for (record,sent) in p[5..].chunks_exact_mut(5).zip(q[4..].chunks_exact(5)).take(q[3] as usize){
                    record[0]=sent[0];
                    record[1..3].copy_from_slice(&2000u16.to_le_bytes());
                    record[3..5].copy_from_slice(&1000u16.to_le_bytes());
                    if mode==Calibration&&sent[0]==4{record[1..3].fill(0);}
                }
            }
            0xf3 if q[1]==0x50=>{
                if q[3]==53{index.set(index.get()+1);}
                let frame=index.get();
                let refreshed=mode==Refresh&&w.staged.as_ref().is_some_and(|(_,map)|map.contains(&(4,7)));
                if refreshed||frame>if mode==Refresh{550}else{16}{w.replies.push_back(vec![]);return Ok(());}
                p[2..4].copy_from_slice(&[0x50,q[2]]);
                for (record,sent) in p[4..].chunks_exact_mut(3).zip(q[3..].chunks_exact(3)).take(q[2] as usize){
                    let raw:u16=match (frame,sent[0]){
                        (_,7) if mode==Fault=>3971,
                        (1,4)=>1500,
                        (1|2,7)=>2000,
                        _=>1000
                    };
                    record[0]=sent[0];
                    record[1..3].copy_from_slice(&raw.to_le_bytes());
                }
            }
            0xb6=>{
                let n=w.writes.iter().filter(|(p,_)|p[0]==0xb6).count();
                if mode==Assignments{return Ok(());}
                p[3]=q[2];
                for (record,sent) in p[4..].chunks_exact_mut(6).zip(q[3..].chunks_exact(6)).take(q[2] as usize){
                    let assigned=if sent[0]==4{7}else{sent[0]};
                    record[..3].copy_from_slice(&[sent[0],0x51,assigned]);
                }
                if mode==Refresh&&n==2{p[3]^=1;}
            }
            _=>return Err(io::ErrorKind::Unsupported.into()),
        }
        w.replies.push_back(p);
        Ok(())
    })
}

pub(super) fn gen3()->io::Result<Receipt>{
    let m=model(0x1642,644)?;
    let mut r=Receipt::default();
    for case in [Gen3::Region,Gen3::Assignments,Gen3::Refresh]{
        let mut wire=gen3_wire(case);
        wire.accept_map=true;
        let mut tr=Trace::default();
        let mut pairs=vec![];
        m.drive(&mut wire,|v|{pairs.push([v[4],v[7]]);tr.frame(v)})?;
        ensure(pairs.starts_with(&[[0.5,1.0],[0.0,1.0],[0.0,0.0]]),"Apex Gen3 travel")?;
        ensure(wire.staged.as_ref().is_some_and(|(name,map)|*name=="SteelSeries Apex Pro TKL Gen 3 ANSI"
            &&map.contains(&(4,if case==Gen3::Assignments{4}else{7}))),"Gen3 optional assignment recovery")?;
        r.sample(&tr)?;
    }
    refused_shapes(&mut r,0x1642)?;
    let mut devices=std::collections::BTreeMap::new();
    for port in [3,2]{vendor_hid::unique_candidate(&mut devices,0x1642,port);}
    r.refused(devices.get(&0x1642)==Some(&None),"duplicate port")?;
    for case in [Gen3::Version,Gen3::Geometry,Gen3::Calibration,Gen3::Fault]{
        let mut w=gen3_wire(case);
        let mut tr=Trace::default();
        r.refused(m.drive(&mut w,|v|tr.frame(v)).is_err()&&tr.frames==0,"invalid Gen3 session")?;
    }
    r.record("proof_to_subscribe",1);r.record("layout_auto",1);r.record("remap_fallback",1);
    Ok(r)
}

#[test]fn apex_mini_usb(){mini(false).unwrap();}
#[test]fn apex_mini_rf(){mini(true).unwrap();}
#[test]fn apex_gen3(){gen3().unwrap();}
