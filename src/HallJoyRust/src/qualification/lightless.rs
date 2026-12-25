use super::*;
use crate::qualification::{Receipt,Trace,ensure};

struct Device{calls:usize,prefix:bool,reject:bool}
impl Transport for Device{
    fn cancelled(&self)->bool{self.calls>=24}
    fn exchange(&mut self,q:&[u8;REQUEST_BYTES],p:&mut [u8])->io::Result<usize>{
        ensure(q[..7]==[0,2,0x96,0x1c,0,0,0]&&q[8]==4&&q[7]%4==0&&q[7]<75,"MADLIONS invalid query")?;
        self.calls+=1;
        if self.reject{return Ok(26);}
        let start=usize::from(self.prefix);
        p[..33].fill(0);
        let payload=&mut p[start..start+32];
        payload[..8].copy_from_slice(&q[1..9]);
        if self.calls==1{
            payload[10..12].copy_from_slice(&350u16.to_be_bytes());
            payload[15..17].copy_from_slice(&123u16.to_be_bytes());
        }
        Ok(32+start)
    }
}
pub(crate) fn qualify()->io::Result<Receipt>{
    let id=(0x373b,0x1057);
    let mut r=Receipt::default();
    ensure(supported(id)&&layout(id)==Some("MADLIONS MAD68HE ANSI")&&matrix(id.0,id.1).iter().filter(|&&k|k!=0).count()==68
        &&collection(0xff60_0061,0,32,0,32),"Lightless layout or collection")?;
    for tr in poll(id)? {r.sample(&tr)?;}
    for bad in [(0x372e,0x1057),(0x373b,0x2023),(0x373b,0x105b)]{
        r.refused(!supported(bad)&&layout(bad).is_none(),"MADLIONS wrong product")?;
    }
    for (usage,i,o) in [(0xff60_0060,32,32),(COLLECTION,32,31),(COLLECTION,26,32)]{
        r.refused(!collection(usage,0,i,0,o),"MADLIONS bad collection")?;
    }
    let mut published=false;
    let s=drive(&mut Device{calls:0,prefix:false,reject:true},id,|_|{published=true;Ok(())});
    r.refused(s.is_err()&&!published,"truncated MADLIONS first sample")?;
    r.record("automatic_layout",1);
    r.record("proof_to_subscribe",1);
    Ok(r)
}
#[test] fn lightless_qualification(){qualify().unwrap();}

pub(crate) fn poll(id:(u16,u16))->io::Result<Vec<Trace>>{
    let mut traces=Vec::with_capacity(2);
    for prefix in [true,false]{
        let mut tr=Trace::default();
        let mut dev=Device{calls:0,prefix,reject:false};
        drive(&mut dev,id,|d|{
            if tr.frames==0{ensure(d[41]==1.0&&d[30]==123.0/350.0,"MADLIONS native 350")?;}
            tr.frame(d)
        })?;
        tr.chord()?; traces.push(tr);
    }
    Ok(traces)
}
