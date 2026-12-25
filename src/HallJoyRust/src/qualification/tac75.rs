use super::*;
use crate::qualification::{Receipt,Trace,ensure,replay::Replay};
#[derive(Clone,Copy,PartialEq)]
enum Case { Id4d,Id4e,Id59,Missing,Unbound,Duplicate,Sparse,Partial,Other,BadUuid,NoLive,BadLive,NoCal }
use Case::*;
fn run(c:Case)->io::Result<Trace>{
    let numbered=c==Id4e;
    let mut w=Replay::new(move|w,q,m|{
        let mut full=[0;64];full[0]=9;
        full[numbered as usize..].copy_from_slice(q);
        let q=full;
        ensure(m==Output::Interrupt&&q.iter().fold(0u8,|a,&b|a.wrapping_add(b))==255&&q[0]==9,"BY request framing")?;
        let mut p=[0u8;64];p[..7].copy_from_slice(&q[..7]);
        if q[1]==0x82{
            ensure(q==make(0x82,1,6,&[]),"BY UUID")?;
            p[7]=0x11;
            p[12]=match c{Other=>0x68,Id4e=>0x4e,Id59=>0x59,_=>0x4d};
        }else{
            let n=q[6] as usize/2;
            let ids:Vec<_>=(0..n).map(|i|q[8+2*i]).collect();
            ensure((1..=MAX_KEYS).contains(&n)&&ids.iter().all(|id|TAC75_IDS.contains(id))
                &&q==make(q[1],q[2],q[6],&ids),"BY physical batch")?;
            let scheduled=|op:u8,sub:u8|w.writes.iter().filter(|(r,_)|r[1-numbered as usize..3-numbered as usize]==[op,sub]).count();
            let live=scheduled(0x94,2);
            let map=scheduled(0x83,0);
            p[6]=(n*6) as u8;
            for (j,&id) in ids.iter().enumerate(){
                let row=&mut p[7+j*6..13+j*6];
                row[1]=id;
                match (q[1],q[2]){
                    (0x94,5)=>{
                        ensure(live==0&&map==0,"BY calibration order")?;
                        if c==Partial&&id==103{row.fill(0);p[6]-=6;continue;}
                        if c!=NoCal{
                            row[2..4].copy_from_slice(&12000u16.to_be_bytes());
                            row[4..].copy_from_slice(&4000u16.to_be_bytes());
                        }
                    }
                    (0x83,0)=>{
                        ensure(live==1,"BY unverified mapping")?;
                        if c==Missing{return Ok(());}
                        row[5]=match c{Unbound=>0,Duplicate=>4,Sparse if id!=73=>0,_=>53};
                    }
                    (0x94,2)=>{
                        if live==1{
                            ensure(map==0&&scheduled(0x94,5)==10&&n==if c==NoCal{1}else{4},"BY first poll")?;
                        }else{
                            ensure(map>=10&&!(id==103&&c==Partial),"BY uncalibrated key")?;
                        }
                        if c==NoLive{return Ok(());}
                        if live>=44{w.replies.push_back(vec![]);return Ok(());}
                        let raw:u16=match id{
                            73 if live>1&&live<=14=>8000,
                            98 if live>1&&live<=27=>4000,_=>12000
                        };
                        row[2..4].copy_from_slice(&raw.to_be_bytes());
                    }
                    _=>return Err(io::ErrorKind::Unsupported.into())
                }
            }
        }
        p[63]=255u8.wrapping_sub(p[..63].iter().fold(0u8,|a,&b|a.wrapping_add(b)));
        if (q[1]==0x82&&c==BadUuid)||(q[1..3]==[0x94,2]&&c==BadLive){p[63]^=1;}
        w.replies.push_back(p.to_vec());
        Ok(())
    });
    w.accept_map=true;
    let mut t=Trace::default();
    let mut simultaneous=false;
    let mut independent=false;
    let result=drive_with_priorities(&mut w,TAC75,numbered,|_,classes|{classes[73]=1;classes[98]=1;},|d|{
        let a=d[FACTORY[73] as usize];
        let b=d[FACTORY[98] as usize];
        simultaneous|=a==0.5&&b==1.0;
        independent|=simultaneous&&a==0.&&b==1.;
        t.frame(d)
    });
    if matches!(c,Other|BadUuid|NoLive|BadLive|NoCal){
        ensure(result.is_err()&&w.staged.is_none()&&w.writes.iter().all(|(q,_)|q[1]!=0x83)
            &&w.writes.len()==if matches!(c,Other|BadUuid){1}else{12},"BY refused before map")?;
    }else{
        result?;
        ensure(w.stop&&simultaneous&&independent&&t.final_neutral,"BY simultaneous and independent release")?;
        let (name,map)=w.staged.ok_or(io::ErrorKind::InvalidData)?;
        ensure(name=="Akko TAC75 HE ANSI"&&map.len()==83&&crate::verified_layout::representable(&map),"BY geometry")?;
        for (&id,&(key,actual)) in TAC75_IDS.iter().zip(&map){
            let expected=match c{Missing=>key,Unbound=>0,Duplicate=>4,Sparse if id!=73=>0,_=>53};
            ensure(key==FACTORY[id as usize]&&expected==actual,"BY assignment")?;
        }
    }
    Ok(t)
}
pub(crate) fn qualify()->io::Result<Receipt>{
    let mut r=Receipt::default();
    for c in [Id4d,Id4e,Id59,Missing,Unbound,Duplicate,Sparse,Partial]{r.sample(&run(c)?)?;}
    r.refused(report_shape(9,64)&&!report_shape(9,8)&&!report_shape(1,64),"BY report shape")?;
    for c in [Other,BadUuid,NoLive,BadLive,NoCal]{r.refused(run(c)?.frames==0,"BY refused")?;}
    r.record("proof_to_subscribe",1);
    r.record("physical_positions",TAC75_IDS.len());
    r.record("layout_auto",1);
    Ok(r)
}
#[test]fn tac75_qualification(){qualify().unwrap();}
