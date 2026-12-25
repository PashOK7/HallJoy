use super::{apply_passive,format,passive_shape,passive_interface,passive_layout};
use crate::{KEY_COUNT,qualification::{Receipt,Trace,ensure}};
use std::io;

fn report(key:u8,depth:u16,stroke:u16)->[u8;64]{
    let mut p=[0u8;64];
    p[..6].copy_from_slice(&[0xa0,0x10,0,key,3,45]);
    p[6..8].copy_from_slice(&depth.to_be_bytes());
    p[14..16].copy_from_slice(&stroke.to_be_bytes());
    p
}
pub(crate) fn qualify(crit:bool)->io::Result<Receipt>{
    let mut r=Receipt::default();
    let vid=0x19f5;
    let products:&[u16]=if crit{&[0x9054]}else{&[0xfb3a,0xfb52]};
    for &pid in products{
        let (name,count)=match pid{
            0x9054=>("CritHit C-LAVA 81 PRO ANSI",81),
            0xfb3a=>("Redragon Otiim Magnetic K729RGB-M ANSI",87),
            _=>("Redragon Otiim Magnetic K729RGB-M ABNT2",89)
        };
        let fmt=format(vid,pid).ok_or_else(||io::Error::other("unmapped A0 product"))?;
        ensure(passive_layout(vid,pid)==Some(name)&&passive_interface(vid,pid,Some(1))&&
            (0..KEY_COUNT as u16).filter(|&k|fmt.maps(k)).count()==count&&fmt.maps(0x409)&&
            fmt.maps(0x87)==(pid==0xfb52)&&fmt.maps(0x64)==(pid==0xfb52),"A0 key coverage")?;
        for changed in [false,true]{
            let rev=if changed{0x107}else{0x103};
            ensure(passive_shape(vid,pid,rev,0x10000,0,64,!(crit&&changed)),"A0 interface rejected")?;
            let max:u16=match(crit,changed){(true,false)=>360,(true,true)=>400,(false,false)=>351,(false,true)=>401};
            let reported=if crit{max+5}else{max};
            let mut tr=Trace::default();
            let mut frame=[0.;KEY_COUNT];
            let mut data=vec![];
            for (key,position) in [(26,157),(7,max),(26,0),(7,0)]{
                let mut input=[0;65];
                input[1..].copy_from_slice(&report(key,position,reported));
                ensure(apply_passive(vid,pid,&input[usize::from(changed)..],&mut frame),"lost A0 report")?;
                data.push([frame[26],frame[7]]);
                tr.frame(&frame)?;
            }
            let depth=157.0/max as f32;
            ensure(data==[[depth,0.],[depth,1.],[0.,1.],[0.,0.]],"A0 scale or release")?;
            r.sample(&tr)?;
        }
    }
    let pid=products[0];
    r.refused([0xaf08,0xaf28,0xfb3b].iter().all(|&other|!passive_shape(vid,other,0,0x10000,0,64,true)),"wrong USB")?;
    r.refused(!passive_interface(vid,pid,Some(0))&&!passive_interface(vid,pid,None),"wrong interface")?;
    r.refused(!passive_shape(vid,pid,0,0x10006,0,64,true),"keyboard usage")?;
    r.refused(!passive_shape(vid,pid,0,0x10000,0,if crit{15}else{64},false),"A0 invalid shape")?;
    let mut frame=[0.;KEY_COUNT];
    frame[26]=0.4;
    let held=frame;
    for p in [&[0xaa,0xa0][..],&[0xa1][..],&report(26,0,if crit{5}else{0})[..],&report(26,50,350)[..15],
        &{let mut a=report(26,50,350);a[2]=3;a}[..]]{
        r.refused(!apply_passive(vid,pid,p,&mut frame)&&frame==held,"unrelated A0 packet changed held keys")?;
    }
    r.record("proof_to_subscribe",1);r.record("automatic_layout",1);
    Ok(r)
}

#[test]fn passives_qualify(){qualify(false).unwrap();qualify(true).unwrap();}
