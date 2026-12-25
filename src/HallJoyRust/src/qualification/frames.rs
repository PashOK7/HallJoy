//! Independent, offline report fixtures used by the desktop image gate.
//! Assertions use the native depth path and include malformed input, releases
//! and endpoints. These calls never acquire the user's keyboard or profiles.
use super::ensure;
use std::io;

pub(super) fn sayo()->io::Result<()>{
    use crate::sayo::*;
    let mut request=[0;1024];
    halljoy_sayo_read(0x10,2,&mut request);
    ensure(request[..8]==[0x22,0x13,0x36,0x15,4,0,0x10,2] && request[8..].iter().all(|&b|b==0),"O3C read command")?;
    let mut data=[0x22,0x12,0xa1,0x1c,10,0,0x15,1,0xd0,7,0x90,1,0,0];
    let mut depths=[0;3];
    for expected in [[2000,400,0],[0,400,0]] {
        ensure(payload_size(&data)==Some(6) && halljoy_sayo_depth(data[8..].try_into().unwrap(),&mut depths)
          && depths==expected && depths.map(|d|halljoy_sayo_depth_ratio(d))==[expected[0]as f32/4000.,0.1,0.],
          "O3C partial release or scale")?;
        data[8..10].fill(0);
        data[2..4].copy_from_slice(&0x14d1u16.to_le_bytes());
    }
    data[2]^=1;
    ensure(payload_size(&data).is_none(),"O3C checksum")
}

pub(super) fn matrix()->io::Result<()>{
    use crate::{aula::*,razer::tartarus_snapshot};
    let mut f=[0u8;132];
    f[..8].copy_from_slice(&[0x5c,128,0x92,0xa3,0,2,0xd0,7]);
    f[130]=255;
    let mut half=[[0u16;21];3];
    for expected in [2000,0] {
        let payload=win_max_payload(&f,0x12).and_then(|b|b.try_into().ok());
        ensure(payload.is_some_and(|p|halljoy_win_max_depth(p,&mut half)) &&
           half[0][0]==expected && half[2][20]==255,"WIN MAX matrix edge or release")?;
        f[6..8].fill(0);
    }
    ensure(win_max_payload(&f[..131],0x12).is_none(),"WIN MAX incomplete response")?;
    let mut bytes=[0;64];
    bytes[..11].copy_from_slice(&[1,0x21,0,0,0,3,1,5,21,20,255]);
    let mut result=[0;3];
    ensure(halljoy_matrix_21_event(&bytes,false,&mut result)&&result==[5,21,20],"ND75 edge event")?;
    bytes[8]=22;
    ensure(!halljoy_matrix_21_event(&bytes,false,&mut result),"ND75 invalid column")?;
    let mut r=[0;22];
    r[0]=6;
    r[12]=128;
    r[14]=255;
    r[21]=255;
    ensure(tartarus_snapshot(&r).is_some_and(|d| d[4]==128./255.&&d[7]==1.),"Tartarus physical chord")?;
    r[12]=0;
    ensure(tartarus_snapshot(&r).is_some_and(|d| d[4]==0.&&d[7]==1.),"Tartarus independent release")?;
    r[0]=5;
    ensure(tartarus_snapshot(&r).is_none(),"Tartarus wrong report")
}

pub(super) fn travel()->io::Result<()>{
    use crate::{hex80::*,neo65::*,logitech::halljoy_logitech_frame};
    let data=[2u8,0x96,0x1c,0,0,0,12,2,1,0,0x06,0x79,3,2,0,0,0,4];
    let mut out=[Reading::default();4];
    let mut parse=|data:&[u8]|{
        // SAFETY: the parser receives the exact borrowed range and one fixed output.
        unsafe{halljoy_hex80_chunk(data.as_ptr(),data.len(),12,2,3300,0,&mut out)}
    };
    ensure(parse(&data)&&!parse(&data[..17])&&out[0].travel==1657&&out[1].travel==0 &&
        halljoy_hex80_depth(out[0].travel,3300,0)==1657./3300.,"HEX80 short chunk or native precision")?;
    let mut reply=[0;33];
    reply[..14].copy_from_slice(&[0,0xd0,0xaa,77,3,1,0x0f,0xcd,0,0,0,200,1,0x2c]);
    let mut ranges=[Range::default();80];
    ensure(halljoy_neo_ranges(&reply,77,3,9,&mut ranges)&&
        crate::calibrated_depth(1950,ranges[77].low,ranges[77].high)==0.5&&ranges[78].high==0,"NEO65 calibration")?;
    reply.fill(0);
    reply[..7].copy_from_slice(&[0,0xd0,0xa6,79,1,7,0xd0]);
    let mut raw=[0;80];
    ensure(halljoy_neo_depth(&reply,79,1,&mut raw)&&raw[79]==2000,"NEO65 final cell")?;
    reply[5]=0xff;
    ensure(!halljoy_neo_depth(&reply,79,1,&mut raw)&&raw[79]==2000,"NEO65 invalid travel mutated live frame")?;
    let mut v2=[0x11u8,0xff,5,0,0,7,0,100,8,0,200,0xff,0,0,0xff,0,0,0xff,0,0];
    for n in [2,0,0] {
        let(mut ids,mut depths,mut count)=([0;128],[0;128],0);
        // SAFETY: v2 and all output arrays remain live through the decoder.
        let result=unsafe{halljoy_logitech_frame(5,400,v2.as_ptr(),v2.len(),&mut ids,&mut depths,&mut count)};
        ensure(result==1&&count==n&&(n==0||ids[..2]==[7,8]&&depths[..2]==[100,200]),"Logitech V2 chord and release")?;
        v2[5]=0xff;
        v2[8]=0xff;
        v2[7]=0;
        v2[10]=0;
    }
    Ok(())
}

pub(super) fn streams()->io::Result<()>{
    use crate::{aula::halljoy_mg75_depth,corsair::halljoy_corsair_k70_words,
        madlions::*,melgeek, vanguard_session, vendor_hid::alumix104};
    let mut mg=[0;132];
    let mut depths=[0;63];
    mg[2]=0x92;
    mg[5..8].copy_from_slice(&[2,0xd0,7]);
    ensure(halljoy_mg75_depth(&mg,&mut depths)&&depths[0]==2000&&depths[1]==0,"MG75 travel")?;
    mg[7]=0xff;
    ensure(!halljoy_mg75_depth(&mg,&mut depths)&&depths[0]==2000,"MG75 malformed frame changed samples")?;
    let mut mad=[0;20];
    mad[..6].copy_from_slice(&[0xa0,0x10,0,0x14,3,0x20]);
    let mut sample=[0;5];
    ensure(halljoy_mad68pr_depth(&mad,&mut sample)==1&&sample[0]==800,"MAD68 Pro R press")?;
    mad[4..6].fill(0);
    ensure(halljoy_mad68pr_depth(&mad,&mut sample)==1&&sample[0]==0,"MAD68 Pro R release")?;
    let(mut pending,mut key,mut low,mut t,mut received,mut raw)=(0,0,0,0,0,1);
    let mut push=|b:[u8;3],now:u64|{
        // SAFETY: b is a complete three-byte fragment for the duration of this call.
        let ok=unsafe{halljoy_mad68_dual_fragment(b.as_ptr(),b.len(),now,
            &mut pending,&mut key,&mut low,&mut t,&mut received,&mut raw)};
        (ok!=0).then_some((received,raw))
    };
    ensure(push([7,4,0x43],10).is_none() && push([7,4,0x50],11)==Some((4,1027)) &&
        push([7,4,0x40],12).is_none() && push([7,4,0x40],13)==Some((4,0)) &&
        push([7,4,0x42],14).is_none() && push([7,4,0x41],120).is_none(),"MAD68 Dual assembly and expiry")?;
    let mut air=[8,9,8,0,0,0,0,0,5,23,10,0,6,0,20,0];
    let checksum=melgeek::crc(&air[8..]);
    air[6..8].copy_from_slice(&checksum.to_le_bytes());
    let mut readings=[melgeek::Reading::default();14];
    ensure(melgeek::decode(&air,&mut readings)==Some(2)&&readings[0].position==23&&readings[1].position==0,"MADE68 Air mixed positions")?;
    air[6]^=1;
    ensure(melgeek::decode(&air,&mut readings).is_none(),"MADE68 Air invalid checksum")?;
    let mut frame=[0;257];
    frame[4..6].copy_from_slice(&2049u16.to_le_bytes());
    let mut samples=[0;67];
    ensure(halljoy_corsair_k70_words(&frame,67,&mut samples)&&samples[0]==2049,"K70 frame")?;
    frame[256]=1;
    ensure(!halljoy_corsair_k70_words(&frame,67,&mut samples),"K70 invalid tail")?;
    ensure(vanguard_session::sensor_depth(2500,2500,20,0)==0. &&
        vanguard_session::sensor_depth(2500,1800,20,0)>0.,"Vanguard thresholds")?;
    alumix104::fixture::qualify()
}
