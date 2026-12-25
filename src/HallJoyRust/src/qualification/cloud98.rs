//! ANSI fixture (6 x 21). Exercises the same assembled exchanges as USB.
use super::{Receipt,Trace,ensure,replay::Replay,matrix::rm6x21_response};
use crate::{vendor_hid::{Output,jingtai},verified_layout};
use std::io;
const KEYS:[u8;126]=[41, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 76, 74, 73, 75, 78, 0, 0, 0, 53, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 42, 83, 84, 85, 86, 0, 0, 0, 43, 20, 26, 8, 21, 23, 28, 24, 12, 18, 19, 47, 48, 49, 95, 96, 97, 87, 0, 0, 0, 57, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 40, 92, 93, 94, 0, 0, 0, 0, 0, 225, 29, 27, 6, 25, 5, 17, 16, 54, 55, 56, 229, 82, 89, 90, 91, 88, 0, 0, 0, 0, 224, 227, 226, 44, 230, 1, 80, 81, 79, 98, 99, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const USB:(u16,u16)=(0x1c4f,0xee88);
#[derive(Clone,Copy,PartialEq)]
enum Case { Remap,Duplicate,Unbound,Missing,Extra,Lost,Boot,Range,Echo,Partial,Row,Empty,Checksum,Owner }
use Case::*;
fn run(case:Case)->io::Result<Trace>{
    let profile=jingtai::profile(USB,"CLOUD98 KEYBOARD ").ok_or(io::ErrorKind::NotFound)?;
    let mut wire=Replay::new(move|w,q,m|{
        ensure(q.len()==64&&q[0]==0x5c&&m==Output::Interrupt&&q[1]<=60
            &&q[3]==crate::aula::halljoy_win_max_checksum(q[1],q[2],q[3+q[1] as usize]),"Cloud98 request")?;
        if case==Lost{return Err(io::ErrorKind::BrokenPipe.into());}
        let mut p=[0;128];
        let n=match q[2]{
            1=>{
                p[1..5].copy_from_slice(&0x12020303u32.to_le_bytes());
                p[5..7].copy_from_slice(&416u16.to_le_bytes());
                if case==Boot{p[7]=0xff;}
                32
            }
            0x12=>{
                let poll=w.writes.iter().filter(|(r,_)|r[2]==0x12).count()-1;
                ensure(q[4]==2&&q[5]==1+(poll%2) as u8,"Cloud98 half")?;
                if poll==8{w.replies.push_back(vec![]);return Ok(());}
                if case==Partial&&poll==5{return Err(io::ErrorKind::BrokenPipe.into());}
                p[1]=2;
                if poll==2{p[2..4].copy_from_slice(&1750u16.to_le_bytes());}
                if poll==3||poll==5{p[86..88].copy_from_slice(&3500u16.to_le_bytes());}
                if case==Range{p[3]=0xff;}
                128
            }
            0x2b=>{
                let row=q[5] as usize;
                ensure(row<=4&&q[6]==q[5]+1,"Cloud98 row")?;
                p[1]=if case==Row{8}else{q[5]};
                p[23]=q[6];
                if case!=Empty{
                    p[2..23].copy_from_slice(&KEYS[row*21..row*21+21]);
                    p[24..45].copy_from_slice(&KEYS[row*21+21..row*21+42]);
                }
                if case==Extra&&row==0{p[22]=101;}
                45
            }
            0x23=>{
                for j in 0..14{
                    let key=q[5+j*4];
                    p[1+j*4]=key;
                    let v:u16=match case{
                        Duplicate=>4,Unbound=>0,Remap if key==41=>20,
                        _ if key==1=>0xf001,_=>key.into()
                    };
                    p[3+j*4..5+j*4].copy_from_slice(&v.to_le_bytes());
                }
                if case==Missing{1}else{57}
            }
            _=>return Err(io::ErrorKind::Unsupported.into())
        };
        let mut reply=rm6x21_response(q[2],&p[..n]);
        if case==Echo&&q[2]==0x12{reply[0][2]=0xab;}
        if case==Checksum{reply[0][3]^=1;}
        w.replies.extend(reply);
        Ok(())
    });
    wire.accept_map=true;
    wire.cancel_on_stage=case==Owner;
    let mut tr=Trace::default();
    let mut held=None;
    let result=jingtai::drive(&mut wire,profile,|d|{
        if tr.frames==0{held=Some(*d);}
        if case!=Partial{
            ensure(d[41]==if tr.frames==0{0.5}else{0.0}&&d[224]==if tr.frames<2{1.0}else{0.0},"Cloud98 independent release")?;
        }
        tr.frame(d)
    });
    if matches!(case,Remap|Duplicate|Unbound|Missing|Extra){
        ensure(tr.frames==3&&wire.stop,"Cloud98 complete samples")?;
        let (preset,map)=wire.staged.ok_or(io::ErrorKind::InvalidData)?;
        ensure(preset=="IPI Cloud98 ANSI"&&map.len()==98+usize::from(case==Extra)&&verified_layout::representable(&map),"Cloud98 layout")?;
        let mapped=verified_layout::remap_depths(&held.unwrap(),&map);
        ensure(match case{
            Remap=>mapped[20]==0.5&&mapped[41]==0.0,
            Duplicate=>map.iter().all(|p|p.1==4)&&mapped[4]==1.0,
            Unbound=>map.iter().all(|p|p.1==0)&&mapped.iter().all(|&v|v==0.),
            _=>map.iter().all(|p|p.0==p.1)&&mapped[41]==0.5
        },"Cloud98 assigned channels")?;
    }else if case==Partial{
        ensure(result.is_err()&&tr.frames==2&&tr.final_neutral,"Cloud98 partial delivery")?;
    }else if case==Owner{
        ensure(wire.stop&&wire.writes.iter().filter(|(q,_)|q[2]==0x12).count()==2&&tr.frames==0,"Cloud98 stale owner")?;
    }else{
        ensure(result.is_err()&&wire.staged.is_none()&&tr.frames==0,"Cloud98 unproved samples")?;
    }
    Ok(tr)
}
pub(super) fn qualify()->io::Result<Receipt>{
    let mut r=Receipt::default();
    ensure(jingtai::candidate(USB)&&KEYS.iter().filter(|&&k|k!=0).count()==98,"Cloud98 identity")?;
    for c in [Remap,Duplicate,Unbound,Missing,Extra]{r.sample(&run(c)?)?;}
    r.refused(jingtai::profile(USB,"CLOUD98 Keyboard Pro").is_none(),"Cloud98 product")?;
    r.refused(jingtai::profile((USB.0,0xee89),"CLOUD98 Keyboard").is_none(),"Cloud98 USB")?;
    for c in [Lost,Boot,Range,Echo,Partial,Row,Empty,Checksum,Owner]{
        let t=run(c)?;
        r.refused(t.frames==0||(c==Partial&&t.final_neutral),"Cloud98 rejection")?;
    }
    r.record("proof_to_subscribe",1);
    r.record("automatic_layout",1);
    r.record("keys",98);
    Ok(r)
}
#[test]fn cloud98_qualification(){qualify().unwrap();}
