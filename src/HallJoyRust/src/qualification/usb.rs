use super::{ensure, replay::Replay, Receipt, Trace};
use crate::{Depths, magcore87, open_air75, vendor_hid::{self,Output,exact::{self,Device}}};
use std::{cell::Cell, io, rc::Rc};

fn valid(d:Device,product:&str,size:usize)->bool{
    d.matches(d.usb,product,d.interface,d.usage,(0,size),(0,size))
}

#[derive(Clone, Copy, PartialEq)]
enum Fault {None, BadFrame, Version, Busy, Cancel, Disconnect, Foreign, Missing, Start}

pub(super) fn air75()->io::Result<Receipt>{
    let mut result=Receipt::default();
    let d=exact::AIR75;
    ensure(d.matches((0x19f5,0x6120),"Air75 HE (open-air75he)",Some(1),0xff60_0061,(0,64),(0,64))
       &&d.layout=="NuPhy Air75 HE ANSI","Air75 layout selection")?;
    for variant in 0..3{
        let (trace,_,outcome,channels)=air_frames(variant,Fault::None);
        outcome?;
        ensure(channels==84 &&trace.first_neutral&&trace.intermediate&&trace.full,"Air75 travel and geometry")?;
        result.sample(&trace)?;
        result.record("physical_channels",channels);
    }
    result.refused(!valid(d,"Air75 HE",64),"stock product accepted")?;
    result.refused(!valid(d,d.product,32),"short reports accepted")?;
    result.refused(!d.matches((0x19f5,0x6121),"Bootloader",Some(1),d.usage,(0,64),(0,64)),"bootloader accepted")?;
    for fault in [Fault::BadFrame,Fault::Version,Fault::Busy,Fault::Cancel]{
        let (trace,io,status,_)=air_frames(0,fault);
        result.refused(trace.frames==0 && if fault==Fault::Cancel{status.is_ok()&&io.writes.is_empty()}else{status.is_err()},"Air75 admission")?;
    }
    result.record("proof_to_subscribe",1);
    result.record("layout_auto",1);
    Ok(result)
}
fn air_frames(variant:usize,fault:Fault)->(Trace,Replay,io::Result<()>,usize){
    let mut wire=Replay::new(move |w,q,m|{
        ensure(q.len()==64 && m==Output::Interrupt,"invalid Air75 framing")?;
        let mut packet=q.to_vec();
        match q[0]{
            0x40=>{
                ensure(w.writes.len()==1,"repeated Air75 probe")?;
                if fault==Fault::Busy{return Err(io::ErrorKind::PermissionDenied.into());}
                packet[1]=if fault==Fault::Version{2}else{3};
            }
            0x44=>{
                ensure(w.writes.len()>1,"missing initial probe")?;
                let i=w.writes.len()-2;
                let page=i%3;
                ensure((q[1],q[2])==[(0,30),(30,30),(60,24)][page],"partial Air75 scan")?;
                let round=i/3;
                if round>=4{w.replies.push_back(vec![]);return Ok(());}
                if page==2 &&fault==Fault::BadFrame{packet[2]=23;}
                for offset in 0..q[2] as usize{
                    let index=offset+q[1] as usize;
                    let travel:u16=match (round,index) {
                        (1,_) if variant==2=>500,
                        (1,0)=>1,
                        (1|2,83)=>1000,
                        (1,33) if variant==1=>557,
                        _=>0,
                    };
                    packet[3+offset*2..5+offset*2].copy_from_slice(&travel.to_le_bytes());
                }
            }
            _=>return Err(io::ErrorKind::Unsupported.into()),
        }
        w.replies.push_back(packet);
        Ok(())
    });
    wire.stop=fault==Fault::Cancel;
    let mut trace=Trace::default();
    let result=open_air75::drive(&mut wire,|v|{
        if trace.frames==1{ensure(v[41]==if variant==2{0.5}else{0.001}&&v[79]==if variant==2{0.5}else{1.0},"Air75 page ordering")?;}
        if trace.frames==2{ensure(v[41]==0.0 &&v[79]==1.0,"Air75 independent release")?;}
        trace.frame(v)
    });
    let channels=wire.writes.iter().skip(1).take(3).map(|(q,_)|q[2] as usize).sum();
    (trace,wire,result,channels)
}

pub(super) fn magcore()->io::Result<Receipt>{
    let mut r=Receipt::default();
    let d=exact::MAGCORE87;
    ensure(d.matches((0x369b,0xb0),"EPOMAKER Magcore 87",Some(2),0xff60_0061,(0,32),(0,32))
        &&d.layout=="EPOMAKER Magcore 87 ANSI","Magcore layout")?;
    r.refused(!valid(d,"EPOMAKER",32),"wrong product")?;
    r.refused(!d.matches(d.usb,d.product,Some(2),0xff68_0061,(0,32),(0,32)),"wrong collection")?;
    for fault in [Fault::None,Fault::Disconnect,Fault::Missing,Fault::Cancel]{
        let mut io=Replay::new(move|w,q,m|{
            ensure(m==Output::Interrupt&&q.len()==32&&q[..3]==[0xf4,3,0]&&q[5]==255,"Magcore query")?;
            let round=(w.writes.len()-1)/88;
            if fault==Fault::Disconnect&&round>0{return Err(io::ErrorKind::NotConnected.into());}
            if round>=3{w.replies.push_back(vec![]);return Ok(());}
            w.replies.push_back(q.to_vec());
            if fault!=Fault::Missing{
                let mut answer=q.to_vec();
                answer[5]=0;
                answer[6]=match (q[3],q[4]){(2,14) if round==0=>73,(3,6) if round<2=>156,_=>0};
                w.replies.push_back(answer);
            }
            Ok(())
        });
        io.stop=fault==Fault::Cancel;
        let mut tr=Trace::default();
        let mut samples=vec![];
        let res=magcore87::drive(&mut io,|v|{samples.push([v[4],v[7]]);tr.frame(v)});
        match fault {
            Fault::Cancel=>r.refused(res.is_ok()&&io.writes.is_empty()&&tr.frames==0,"Magcore cancellation")?,
            Fault::Missing=>r.refused(res.is_err()&&tr.frames==0,"Magcore echo")?,
            _=>{
                let seen=io.writes.iter().take(88).map(|(q,_)|(q[3],q[4])).collect::<std::collections::BTreeSet<_>>();
                ensure(seen.len()==88 && samples.first()==Some(&[73.0/255.0,156.0/255.0]),"Magcore incomplete first scan")?;
                if fault==Fault::Disconnect{ensure(res.is_err()&&tr.frames==2,"Magcore disconnect")?;}
                else{res?;ensure(samples.get(1)==Some(&[0.0,156.0/255.0]),"Magcore release")?;}
                r.sample(&tr)?;
            }
        }
    }
    r.record("automatic_layout",1);
    r.record("proof_to_subscribe",1);
    Ok(r)
}

fn stream(d:Device,variant:usize,fault:Fault)->io::Result<Trace>{
    let bk=d==exact::BK_X68;
    let (a,b)=if bk{(34,49)}else{(49,51)};
    let (x,y)=if bk{(26,4)}else{(4,7)};
    let last_neutral=Rc::new(Cell::new(false));
    let before_stop=last_neutral.clone();
    let proper_cleanup=Rc::new(Cell::new(false));
    let after_stop=proper_cleanup.clone();
    let mut wire=Replay::new(move |w,q,m|{
        ensure(q.len()==64&&q[0]==0xaa && q[6]==u8::from(!bk||q[1]==0x10),"Sonix request framing")?;
        let control=variant==1;
        match q[1]{
            0x10=>{
                if fault==Fault::Busy{return Err(io::ErrorKind::PermissionDenied.into());}
                if (control&&m==Output::Interrupt)||fault==Fault::Missing{return Ok(());}
                let mut reply=vec![0;64];
                reply[..3].copy_from_slice(&[0x55,0x10,48]);
                reply[12..14].copy_from_slice(&0x0c45u16.to_le_bytes());
                reply[14..16].copy_from_slice(&d.usb.1.to_le_bytes());
                if fault==Fault::Foreign{reply[14]^=0x11;}
                if fault==Fault::BadFrame{reply.truncate(11);}
                w.replies.push_back(reply);
            }
            0x66=>{
                ensure(w.writes.len()==2+usize::from(control)&&control==(m==Output::Control),"incorrect subscription route")?;
                if fault==Fault::Start{return Err(io::ErrorKind::TimedOut.into());}
                let mut sample=|slot:u8,travel:u16,waits:usize|{
                    let mut packet=vec![0;64];
                    packet[..3].copy_from_slice(&[0x55,0xfb,slot]);
                    packet[10..12].copy_from_slice(&travel.to_le_bytes());
                    packet[12]=34;
                    w.replies.push_back(packet);
                    w.read_steps.push_back(Ok(waits));
                };
                sample(a,0,0);
                sample(a,170,0);
                sample(b,340,0);
                if variant==2{
                    sample(240,300,400);
                    sample(a,171,40);
                    w.read_steps.push_back(Err(io::ErrorKind::UnexpectedEof.into()));
                }else if control&&!bk{
                    sample(a,170,3);
                    sample(b,340,0);
                    sample(a,0,2);
                    w.read_steps.push_back(Ok(8));
                    w.replies.push_back(vec![]);
                }else{
                    sample(a,0,if control{400}else{0});
                    sample(b,0,0);
                    w.replies.push_back(vec![]);
                }
            }
            0x67=>{
                ensure(control==(m==Output::Control),"wrong cleanup channel")?;
                after_stop.set(before_stop.get());
            }
            _=>return Err(io::ErrorKind::Unsupported.into()),
        }
        Ok(())
    });
    wire.stop=fault==Fault::Cancel;
    let mut tr=Trace::default();
    let mut pairs=vec![];
    let mut submit=|v:&Depths|{
        tr.frame(v)?;
        pairs.push([v[x],v[y]]);
        last_neutral.set(tr.final_neutral);
        Ok(())
    };
    let status=if bk{vendor_hid::drive_bk_x68(&mut wire,&mut submit)}else{vendor_hid::drive_he80(&mut wire,&mut submit)};
    let ops:Vec<_>=wire.writes.iter().map(|(q,_)|q[1]).collect();
    if fault!=Fault::None{
        ensure(tr.frames==0,"unproven depth submission")?;
        ensure(match fault{
            Fault::Cancel=>ops.is_empty()&&status.is_ok(),
            Fault::Start=>status.is_err()&&ops==[0x10,0x66,0x67],
            _=>status.is_err()&&!ops.is_empty()&&ops.iter().all(|op|*op==0x10)
        },"incorrect failed-probe lifecycle")?;
        return Ok(tr);
    }
    ensure(proper_cleanup.get()&&ops.last()==Some(&0x67),"stream did not clear before stopping")?;
    ensure(pairs.starts_with(&[[0.0,0.0],[0.5,0.0],[0.5,1.0]]),"Sonix chord")?;
    if variant==2{
        ensure(status.is_err_and(|e|e.kind()==io::ErrorKind::UnexpectedEof)
            &&pairs[3..]==[[171.0/340.0,1.0],[0.0,0.0]],"failed silent hold")?;
    }else{
        status?;
        ensure(pairs[3..]==[[0.0,1.0],[0.0,0.0]],"Sonix independent releases")?;
    }
    if bk&&variant>0{ensure(wire.clock.get().as_secs()>=10,"short BK-X68 hold")?;}
    Ok(tr)
}

pub(super) fn sonix(bk:bool)->io::Result<Receipt>{
    let d=if bk{exact::BK_X68}else{exact::HE80};
    let (pid,product,name)=if bk{(0x80cc,"BK-X68","Fire Phoenix BK-X68 ANSI")}else{(0x8092,"EPOMAKER HE80","EPOMAKER HE80 ANSI")};
    ensure(d.matches((0x0c45,pid),product,Some(2),0xff68_0061,(0,64),(0,64))&&d.layout==name,"Sonix layout identity")?;
    let mut r=Receipt::default();
    for scenario in 0..if bk{3}else{2}{
        let tr=stream(d,scenario,Fault::None)?;
        r.sample(&tr)?;
    }
    if bk{
        stream(d,0,Fault::None)?.chord()?;
        r.record("quiet_hold",1);
        r.record("clear_before_stop",1);
    }
    r.refused(!valid(d,"Gaming Keyboard",64),"unverified product")?;
    r.refused(!d.matches(d.usb,d.product,None,0xff60_0061,(0,64),(0,64)),"wrong usage")?;
    for fault in [Fault::Busy,Fault::Foreign,Fault::BadFrame,Fault::Missing,Fault::Start,Fault::Cancel]{
        r.refused(stream(d,0,fault)?.frames==0,"unproven subscription")?;
    }
    r.record("automatic_layout",1);
    r.record("proof_to_subscribe",1);
    Ok(r)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn qualified_usb_devices(){
        for (r,a,b) in [(air75(),3,7),(magcore(),2,4),(sonix(false),2,8),(sonix(true),3,8)]{
            let r=r.unwrap();
            assert_eq!((r.positive,r.negative),(a,b));
        }
    }
}
