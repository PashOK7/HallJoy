//! Offline diagnostic only. No model registration or mode changes.
use super::{Receipt,Trace,ensure,replay::Replay};
use crate::{Depths,driveall,vendor_hid::{Output,Transport}};
use std::{io,time::Duration};
const POS:[u8;4]=[34,49,50,51];
fn request(info:bool)->[u8;64]{
    let mut packet=[0u8;64];
    packet[0]=0xaa;
    packet[1]=if info{0x10}else{0x68};
    packet[2]=if info{48}else{32};
    packet[6]=1;
    if !info{for (i,k) in POS.into_iter().enumerate(){packet[8+i*8]=k;}}
    packet
}
fn transfer(link:&mut impl Transport,info:bool)->io::Result<[u8;65]>{
    let packet=request(info);
    link.require_idle()?;
    link.write(&packet,Output::Interrupt)?;
    let mut buf=[0;65];
    let deadline=link.now()+Duration::from_millis(450);
    ensure(link.read(&mut buf[1..],deadline)?==Some(64)&&buf[1]==0x55&&buf[2..6]==packet[1..5],"AK980 response header")?;
    if info{
        ensure(buf[13..17]==[0x45,0x0c,0x43,0x80],"AK980 identity")?;
    }else{
        ensure(buf[9..41]!=packet[8..40],"AK980 status echo")?;
    }
    Ok(buf)
}
fn diagnostic(w:&mut impl Transport,t:&mut Trace)->io::Result<()>{
    transfer(w,true)?;
    while !w.cancelled(){
        let buf=transfer(w,false)?;
        let mut words=[[0;3];7];
        ensure(driveall::halljoy_driveall_status_words(&buf,4,&mut words),"AK980 status records")?;
        let mut d:Depths=[0.;crate::KEY_COUNT];
        for (i,key) in [26,4,22,7].into_iter().enumerate(){
            d[key]=f32::from(words[i][2])/65535.;
        }
        ensure(words[0][2]==if t.frames==1{123}else{0}&&words[1][2]==if matches!(t.frames,1|2){243}else{0},"AK980 independent stroke")?;
        t.frame(&d)?;
    }
    Ok(())
}
pub(super) fn qualify()->io::Result<Receipt>{
    let mut r=Receipt::default();
    for case in 0..5{
        let mut w=Replay::new(move|w,q,m|{
            let n=w.writes.len();
            ensure(m==Output::Interrupt&&q==request(n==1),"AK980 command")?;
            let mut reply=q.to_vec();
            reply[0]=0x55;
            if n==1{
                reply[12..16].copy_from_slice(&[0x45,0x0c,if case==2{0x44}else{0x43},0x80]);
                reply[38]=u8::from(case!=1);
            }else{
                if case==4{return Ok(());}
                if case==3{reply[3]=1;}
                if n<=5{
                    reply[8..].fill(0);
                    reply[8]=u8::from(case==1);
                    if n==3{reply[11]=123;}
                    if n==3||n==4{reply[19]=243;}
                }
            }
            w.replies.push_back(reply);
            Ok(())
        });
        let mut t=Trace::default();
        let result=diagnostic(&mut w,&mut t);
        if case<=1{
            ensure(result.is_err_and(|e|e.to_string()=="AK980 status echo")&&t.frames==4&&w.writes.len()==6,"AK980 end of diagnostic")?;
            r.sample(&t)?;
        }else{
            r.refused(result.is_err()&&t.frames==0&&w.writes.len()==if case==2{1}else{2},"AK980 evidence")?;
        }
    }
    r.record("proof_to_subscribe",1);
    r.record("diagnostic_only",1);
    Ok(r)
}
#[test]fn ak980_qualification(){qualify().unwrap();}
