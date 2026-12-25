use super::*;
use crate::qualification::{Trace, Receipt,ensure,replay::Replay};

const CASES:[((u16,u16),u32,usize);3]=[
    ((0x1ca6,0x3002),0x0030_0002,81),((0x1ca6,0x3007),0x0030_0007,81),
    ((0x1ca6,0x1a10),0x001a_0010,82),
];
#[derive(Copy,Clone,PartialEq)]
enum Mode {Factory,Unbound,Aliases,Unsupported,Remap,Missing,Extra,Sparse,Version,Generic,Foreign,Row,Loss}

fn session(id:(u16,u16),board:u32,case:Mode)->io::Result<(Trace,usize)>{
    use Mode::*;
    let map=factory(id,board).ok_or_else(||io::Error::other("SparkLink factory missing"))?;
    let mut w=Replay::new(move|wire,q,mode|{
        ensure(q.len()==64&&mode==Output::Interrupt,"SparkLink transport")?;
        let mut p=q.to_vec();
        let row=q[3] as usize;
        match q[0]{
            1=>{
                ensure(q[1]==2,"SparkLink proof")?;
                p[2]=if case==Foreign{2}else{1};
                p[4..8].copy_from_slice(&if case==Generic{board^0x10000}else{board}.to_be_bytes());
                if case==Version{p[8..16].copy_from_slice(b"v21.1234");}
            }
            3=>{
                if row==3&&case==Missing{return Ok(());}
                if let Some(cells)=map.get(row){
                    for (&key,field) in cells.iter().zip(p[4..].chunks_exact_mut(2)){
                        let value=match case{
                            Unbound=>0,
                            Aliases=>4,
                            Unsupported=>0xabcc,
                            Remap if key==4=>16,
                            Extra if key==0=>7,
                            Sparse if !matches!(key,4|7)=>0,
                            _=>key
                        };
                        field.copy_from_slice(&value.to_le_bytes());
                    }
                }
            }
            4=>{
                if case==Row{p[3]^=1;}
                if case==Loss{wire.read_steps.push_back(Err(io::ErrorKind::NotConnected.into()));}
                let frame=wire.writes.iter().filter(|(packet,_)|packet[0]==4&&packet[3]==0).count();
                if frame>3{wire.replies.push_back(vec![]);return Ok(());}
                if row==3{
                    if frame==1{p[6..8].copy_from_slice(&1750u16.to_le_bytes());}
                    if frame<=2{p[10..12].copy_from_slice(&3500u16.to_le_bytes());}
                    if case==Extra{p[34..36].copy_from_slice(&3500u16.to_le_bytes());}
                }
            }
            _=>return Err(io::ErrorKind::Unsupported.into()),
        }
        wire.replies.push_back(p);
        Ok(())
    });
    w.accept_map=true;
    let mut trace=Trace::default();
    let mut chord=vec![];
    let status=drive(&mut w,id,|v|{
        let pair=[v[4],v[7]];
        if chord.last()!=Some(&pair){chord.push(pair);}
        trace.frame(v)
    });
    if matches!(case,Foreign|Row|Loss){
        ensure(status.is_err()&&trace.frames==0,"invalid SparkLink input")?;
        return Ok((trace,0));
    }
    status?;
    ensure(chord==[[0.,0.],[0.5,1.],[0.,1.],[0.,0.]]&&trace.peak==2,"SparkLink physical map")?;
    if case==Generic{
        ensure(w.staged.is_none(),"unverified SparkLink board selected layout")?;
        return Ok((trace,0));
    }
    let Some((_,map))=w.staged else{return Err(io::Error::other("no SparkLink physical map"));};
    ensure(crate::verified_layout::representable(&map)&&map.contains(&(4,match case{Unbound|Unsupported=>0,Remap=>16,_=>4})),"SparkLink overlay")?;
    Ok((trace,map.len()))
}

pub(crate) fn qualify()->io::Result<Receipt>{
    use Mode::*;
    let mut r=Receipt::default();
    for (id,board,n) in CASES{
        for case in [Factory,Unbound,Aliases,Unsupported,Remap,Missing,Extra,Sparse,Version,Generic]{
            let (t,len)=session(id,board,case)?;
            if case!=Generic{
                ensure(len==n,"SparkLink physical count")?;
                r.record(if id.1==0x1a10{"ipi_physical_channels"}else{"physical_channels"},len);
            }
            r.sample(&t)?;
        }
    }
    r.refused(!candidate((0x3151,0x3002)),"SparkLink foreign VID")?;
    r.refused(COLLECTION>>16==0xffb0&&COLLECTION!=0xff60_0001,"SparkLink other page")?;
    r.refused(COLLECTION&0xffff==1&&COLLECTION!=0xffb0_0002,"SparkLink other usage")?;
    for case in [Foreign,Row,Loss]{
        r.refused(session(CASES[0].0,CASES[0].1,case)?.0.frames==0,"SparkLink invalid response")?;
    }
    r.record("proof_to_subscribe",1);
    Ok(r)
}
#[test] fn three_sparklink_firmwares(){qualify().unwrap();}
