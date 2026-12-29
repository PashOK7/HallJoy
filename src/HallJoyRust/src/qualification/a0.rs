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
pub(crate) fn ms98() -> io::Result<Receipt> {
    use super::bloody::{USB, PRESET, KEYS};
    use crate::descriptor::{Passive, InputReport, reports};

    let (vid, pid) = USB;
    let mut r = Receipt::default();
    ensure(passive_layout(vid, pid) == Some(PRESET)
        && crate::verified_layout::find("nuphy-a0", "BLOODY-MS98-PLUS-1956-BA49") == Some(PRESET)
        && passive_interface(vid, pid, Some(1)) && super::fixed_travel_scale(vid, pid).is_none()
        && super::otiim_layout(vid, pid).is_none(), "MS98 passive route and dynamic scale")?;
    // Synthesized descriptors. Both Generic Desktop, usage zero and a
    // vendor page can carry this stream. No release-number gate or writes.
    for (windows, usage, rev, stroke) in [(true, 0x10000u32, 0x100, 355u16),
        (false, 0xff000001, 0, 405u16)] {
        let d = [6, (usage >> 16) as u8, (usage >> 24) as u8, 9, usage as u8, 0xa1, 1,
            0x75, 8, 0x95, 64, 0x81, 2, 0xc0];
        let parsed = reports(&d).ok_or(io::ErrorKind::InvalidData)?;
        ensure(parsed.passive_input(vid, pid, rev)
            == [(Passive::A0, InputReport { id: 0, bytes: 64 })], "MS98 descriptor")?;

        let mut frame = [0.; KEY_COUNT];
        let mut tr = Trace::default();
        let max = stroke - 5;
        let mut push = |event: [u8; 64], expected: &[(usize, f32)]| -> io::Result<()> {
            let mut input = [0; 65];
            input[1..].copy_from_slice(&event);
            ensure(apply_passive(vid, pid, &input[usize::from(!windows)..], &mut frame),
                "MS98 packet rejected")?;
            ensure(frame.iter().enumerate().all(|(i, v)| {
                let value = expected.iter().find(|e| e.0 == i).map_or(0., |e| e.1);
                (*v - value).abs() < 1e-6
            }), "MS98 key, normalization or independent release")?;
            tr.frame(&frame)
        };
        let half = max / 2;
        push(report(26, half, stroke), &[(26, 0.5)])?;
        push(report(7, stroke, stroke), &[(26, 0.5), (7, 1.)])?;
        push(report(26, 0, stroke), &[(7, 1.)])?;
        push(report(7, 0, stroke), &[])?;
        // Numpad Enter and regular Enter must not collapse to key_index 76.
        push(report(40, max, stroke), &[(40, 1.)])?;
        push(report(88, half, stroke), &[(40, 1.), (88, 0.5)])?;
        push(report(40, 0, stroke), &[(88, 0.5)])?;
        push(report(88, 0, stroke), &[])?;
        for &(key, _, _) in &KEYS {
            for down in [true, false] {
                let mut packet = report(key as u8, if down { 123 } else { 0 }, stroke);
                match key {
                    0xe0..=0xe6 => packet[2..4].copy_from_slice(&[1 << (key - 0xe0), 0]),
                    0x409 => packet[1..4].copy_from_slice(&[0xf0, 0xff, 1]),
                    _ => {}
                }
                let depth = if down { 123. / f32::from(max) } else { 0. };
                push(packet, &[(usize::from(key), depth)])?;
            }
        }
        r.sample(&tr)?;
    }
    r.refused([(0x09da, 0x7098), (vid, 0xba31), (0x19f5, pid)].into_iter()
        .all(|(v, p)| !passive_shape(v, p, 0, 0x10000, 0, 64, true)), "wrong USB")?;
    r.refused([Some(0), Some(2), None].into_iter().all(|n| !passive_interface(vid,pid,n)),
        "unrelated interface")?;
    r.refused([0x10006, 0x10002, 0xc0001].into_iter().all(|u|
        !passive_shape(vid,pid,0,u,0,64,true)), "ordinary HID collection")?;
    r.refused(!passive_shape(vid,pid,0,0x10000,0,63,true)
        && !passive_shape(vid,pid,0,0x10000,1,64,true), "different report shape")?;
    let mut frame = [0.; KEY_COUNT];
    frame[26] = 0.4;
    let held = frame;
    let mut status = [0; 64];
    status[0] = 0xa1;
    let mut reply = [0; 64];
    reply[..2].copy_from_slice(&[0xaa, 0xa0]);
    let mut mask = report(7, 22, 355);
    mask[2] = 3;
    for packet in [&status[..], &reply[..], &mask[..], &report(7, 200, 355)[..63],
        &report(7, 22, 5)[..], &report(7, u16::MAX, 355)[..], &report(0x65, 22, 355)[..]] {
        r.refused(!apply_passive(vid, pid, packet, &mut frame) && frame == held,
            "MS98 unrelated reply must preserve a held key")?;
    }
    r.record("proof_to_subscribe",1);
    r.record("automatic_layout",1);
    r.record("keys", KEYS.len());
    r.record("writes",0);
    Ok(r)
}

#[test]
fn ms98_passive_qualification() {
    ms98().unwrap();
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
    if !crit {
        qualify_repair()?;
        r.record("profile_flag", 1);
    }
    r.record("proof_to_subscribe",1);r.record("automatic_layout",1);
    Ok(r)
}

// Reconstructed K729 reports. No OS HID handle or persistent settings.
fn qualify_repair() -> io::Result<()> {
    use super::otiim::{enable, notification, Outcome, Failure};
    let refuse = |_: &[u8;64]| Err(io::Error::other("unexpected Otiim traffic"));
    for (pid,rev) in [(0xaf08,0x103),(0xaf28,0x103),(0x9054,0x103),(0xfb3a,0x200)] {
        ensure(enable((0x19f5,pid),rev,None,refuse,||false)==Err(Failure::Target),"Otiim target")?;
    }
    for pid in [0xfb3au16,0xfb52] {
        for slot in 0..4 {
            let mut event = [0;64];
            event[0]=0xa1;
            event[2]=slot;
            ensure(slot==0 || notification(&event).is_none(),"Otiim conflicting notification")?;
            event[10]=slot;
            let live=notification(&event);
            event[0]=0xa2;
            ensure(live==Some(slot) && notification(&event)==live && notification(&event[..14]).is_none(),
                "Otiim live selector")?;
            for case in 0..16 {
                let mut writes=0;
                let mut reads=0;
                let mut selectors=0;
                let mut flags=if case==1 {0xae} else {0xa6};
                let observed=if case==12 || slot==0 {None} else {live};
                let result = enable((0x19f5,pid),0x103,observed, |tx| {
                    let sum=|p:&[u8;64]| p[4..].iter().copied().fold(0u8,u8::wrapping_add);
                    ensure(tx[0]==0x55 && tx[3]==sum(tx) && tx[2]==0 && tx[7]==0
                        && tx[9..].iter().all(|v|*v==0),"Otiim framing")?;
                    let mut rx=*tx;
                    rx[0]=0xaa;
                    match tx[1] {
                        0xf1 => {
                            selectors+=1;
                            ensure(tx[4..7]==[8,0,4],"Otiim selector request")?;
                            rx[8..12].copy_from_slice(&[slot,0,6,0]);
                            if slot==0 && case!=12 {rx[8..12].copy_from_slice(&[0,4,0xaa,0xbb]);}
                            rx[12..16].fill(0xa2);
                            if case==2 {rx[8]=4;}
                            if case==3 {rx[15]=0;}
                            if case==13 && selectors==2 {rx[8..12].copy_from_slice(&[slot^1,0,6,0]);}
                            if case==14 {rx[11]=0xfe;}
                        }
                        5 => {
                            ensure(tx[4]==32 && tx[6]==0 && (tx[5]==slot*64 || tx[5]==0),"Otiim profile read")?;
                            rx[8..12].copy_from_slice(&[0x50,4,0xaa,0xbb]);
                            if tx[5]==slot*64 {
                                reads+=1;
                                rx[15]=flags;
                                if case==4 { rx[10]=0; }
                                if case==5 && reads==2 {rx[12]=1;}
                                if case==6 {rx[5]^=64;}
                                if case==8 && writes==1 {rx[17]=10;}
                            }
                            if case==11 {rx[8]=0x51;}
                        }
                        6 => {
                            writes+=1;
                            ensure(reads==2 && selectors==2 && writes==1 && tx[4..7]==[1,slot*64+7,0]
                                && tx[8]==flags|8 && flags&8==0,"Otiim write boundary")?;
                            flags=tx[8];
                            if case==7 {return Err(io::ErrorKind::TimedOut.into());}
                            if case==15 {rx[8]^=1;}
                        }
                        _ => return Err(io::Error::other("unexpected Otiim command")),
                    }
                    rx[3]=sum(&rx);
                    if case==9 {rx[3]^=1;}
                    Ok(rx)
                },||case==10);
                let expected=match case {
                    0=>Ok(Outcome::Verified), 1=>Ok(Outcome::AlreadyEnabled),
                    2|3|14=>Err(Failure::Selector), 4|11=>Err(Failure::Profile),
                    5|13=>Err(Failure::Changed), 6|9=>Err(Failure::Reply),
                    7|15=>Err(Failure::WriteUncertain), 8=>Err(Failure::Verify),
                    12 if slot!=0=>Err(Failure::Unconfirmed), 12=>Ok(Outcome::Verified),
                    _=>Err(Failure::Cancelled),
                };
                ensure(result==expected && writes==usize::from(matches!(case,0|7|8|15) || case==12 && slot==0),
                    "Otiim profile persistence or refusal")?;
            }
        }
    }
    Ok(())
}

#[test]fn passives_qualify(){qualify(false).unwrap();qualify(true).unwrap();}
