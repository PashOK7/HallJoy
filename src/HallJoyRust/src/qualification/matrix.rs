use super::{Receipt,Trace,ensure,replay::Replay};
use crate::{aula::round::GAMMA_FACTORY,vendor_hid::{self,Output,rm6x21}};
use std::io;
pub(crate) fn rm6x21_response(op: u8, payload: &[u8]) -> Vec<Vec<u8>> {
        let mut response = vec![0; (payload.len() + 4).div_ceil(64) * 64];
        let size = payload.len() as u8;
        let command = op | 0x80;
        response[..4].copy_from_slice(&[0x5c, size, command,
            crate::aula::halljoy_win_max_checksum(size, command, *payload.last().unwrap())]);
        response[4..4 + payload.len()].copy_from_slice(payload);
        response.chunks_exact(64).map(<[u8]>::to_vec).collect()
    }


const GAMMA:u32=0x02040101;
#[derive(Clone,Copy,PartialEq)]
enum Gamma{Stock,Legacy,Duplicate,Remap,Board,Scale,Row,Partial,Checksum,Cancel,Range}
fn run_gamma(mode:Gamma)->io::Result<Trace>{
    use Gamma::*;
    let mut wire=Replay::new(move|w,q,m|{
        ensure(q.len()==64&&q[0]==0x5c&&m==Output::Interrupt,"Gamma wire framing")?;
        let op=q[2];
        let frame=w.writes.iter().filter(|(q,_)|q[2]==18&&q[5]==1).count();
        let payload=match op{
            1=>{
                let mut p=vec![0;60];
                p[1..5].copy_from_slice(&(GAMMA+u32::from(mode==Board)).to_le_bytes());
                for i in [8,25,42]{p[i]=16;}
                p[26..36].copy_from_slice(if mode==Legacy{b"App V1.0.6"}else{b"App V1.0.7"});
                p[59]=255;
                p
            }
            0=>vec![0,37,if mode==Scale{0}else{100},100,0,116,14],
            0x2b=>{
                let mut p=vec![0];
                for row in [q[5],q[6]]{
                    let start=usize::from(row)*21;
                    p.push(if mode==Row{row^1}else{row});
                    p.extend_from_slice(&GAMMA_FACTORY[start..start+21]);
                }
                p
            }
            0x23=>{
                let mut p=q[4..61].to_vec();
                for entry in p[1..].chunks_exact_mut(4){
                    let code:u16=match(mode,entry[0]){
                        (Legacy,_)=>0,
                        (Duplicate,4|7)=>4,
                        (Duplicate,26)=>0,
                        (Remap,26)=>7,
                        (_,1)=>0xf001,(_,k)=>u16::from(k)
                    };
                    entry[2..].copy_from_slice(&code.to_le_bytes());
                }
                p
            }
            0x12=>{
                if frame>3{w.replies.push_back(vec![]);return Ok(());}
                let mut p=vec![0,2];
                for k in 0..63{
                    let slot=(q[5]-1)*63+k;
                    let val:u16=match(frame,slot){
                        (1,44) if mode==Range=>5600,
                        (1,44)=>100,(1|2,66)=>1850,(1,111|116|121)=>3700,_=>0
                    };
                    p.extend_from_slice(&val.to_le_bytes());
                }
                p
            }
            _=>return Err(io::ErrorKind::Unsupported.into()),
        };
        let mut response=rm6x21_response(op,&payload);
        if op==0x12&&q[5]==2{
            if mode==Partial{response.pop();}
            if mode==Checksum{response[0][3]^=1;}
        }
        w.replies.extend(response);
        Ok(())
    });
    wire.stop=mode==Cancel;
    wire.accept_map=true;
    let mut seen=Vec::new();
    let mut t=Trace::default();
    let outcome=rm6x21::drive(&mut wire,Some(GAMMA),|v|{seen.push([v[26],v[7],v[44],v[0x409],v[79]]);t.frame(v)});
    if matches!(mode,Stock|Legacy|Duplicate|Remap){
        outcome?;
        ensure(seen==[[100.0/3700.0,0.5,1.0,1.0,1.0],[0.0,0.5,0.0,0.0,0.0],[0.0;5]],"Gamma physical depth mapping")?;
        ensure(wire.staged.as_ref().is_some_and(|(name,map)|*name=="Dark Project ALU87B Gamma ANSI"&&map.len()==87
            &&(mode!=Remap||map.contains(&(26,7)))),"Gamma layout stage")?;
        ensure(wire.clock.get().as_millis()==37,"extra Gamma scan delay")?;
    }else{
        ensure(t.frames==0&&(if mode==Cancel{wire.writes.is_empty()&&outcome.is_ok()}else{outcome.is_err()}),"invalid Gamma scan published")?;
    }
    Ok(t)
}
pub(super) fn gamma()->io::Result<Receipt>{
    let mut r=Receipt::default();
    ensure(rm6x21::board((0x1ca4,0x0101))==Some(GAMMA)&&rm6x21::COLLECTION==0xffa0_0001
        &&rm6x21::report(0,64),"missing Gamma interface")?;
    for m in [Gamma::Stock,Gamma::Legacy,Gamma::Duplicate,Gamma::Remap]{r.sample(&run_gamma(m)?)?;}
    r.refused(rm6x21::board((0x1ca4,0x0102)).is_none(),"foreign Gamma USB")?;
    r.refused(rm6x21::COLLECTION!=0xff60_0061,"wrong Gamma collection")?;
    r.refused(!rm6x21::report(0,63),"short Gamma report")?;
    for m in [Gamma::Board,Gamma::Scale,Gamma::Row,Gamma::Partial,Gamma::Checksum,Gamma::Cancel,Gamma::Range]{
        r.refused(run_gamma(m)?.frames==0,"invalid Gamma proof")?;
    }
    r.record("automatic_layout",1);r.record("proof_to_subscribe",1);
    Ok(r)
}

#[derive(Clone,Copy,PartialEq)]
enum Rs6{Factory,Missing,BadScale,Busy,Offset,Truncated,Cancelled}

fn rs6_session(mode:Rs6,model:&vendor_hid::HexModel)->io::Result<Trace>{
    use Rs6::*;
    let max:u16=if mode==Factory{3500}else{3300};
    let mut wire=Replay::new(move |w,q,out|{
        ensure(out==Output::Interrupt&&q.starts_with(&[2,0x96]),"RS6 vendor frame")?;
        if mode==Busy{return Err(io::ErrorKind::PermissionDenied.into());}
        if w.writes.len()==1{
            ensure(q[2]==0x24,"RS6 missing range proof")?;
            if mode!=Missing{
                let mut p=vec![2,0x96,0x24,0x0d,0xac];
                if mode==BadScale{p[3..].fill(0xff);}
                w.replies.push_back(p);
            }
        }else{
            ensure(q[2]==0x1c&&q.len()==8&&q[7]==4,"RS6 illegal address request")?;
            let mut p=vec![0;384];
            p[..8].copy_from_slice(q);
            if mode==Offset{p[6]^=4;}
            if mode==Truncated{p.truncate(12);}
            let x=w.writes.len();
            if x>82{w.replies.push_back(vec![]);return Ok(());}
            if q[6]==16&&x>2{
                let sweep=(x-3)/20;
                if sweep==0||sweep==3{p[10..12].copy_from_slice(&max.to_be_bytes());}
                if sweep<=1||sweep==3{p[15..17].copy_from_slice(&1660u16.to_be_bytes());}
            }
            w.replies.push_back(p);
        }
        Ok(())
    });
    wire.stop=mode==Cancelled;
    let mut tr=Trace::default();
    let mut samples=vec![];
    let outcome=vendor_hid::drive_hex(&mut wire,model,|v|{
        samples.push([v[0x2b],v[0x14]]);tr.frame(v)
    });
    if matches!(mode,Factory|Missing|BadScale){
        outcome?;
        let partial=crate::hex80::halljoy_hex80_depth(1660,max,8);
        ensure(samples==[[0.0,0.0],[1.0,partial],[0.0,partial],[0.0,0.0],[1.0,partial],[0.0,0.0]],
            "incorrect RS6 scale or lifecycle")?;
    }else{
        ensure(tr.frames==0&&(if mode==Cancelled{wire.writes.is_empty()&&outcome.is_ok()}else{outcome.is_err()}),"invalid RS6 proof")?;
    }
    Ok(tr)
}
pub(super) fn rs6()->io::Result<Receipt>{
    let mut r=Receipt::default();
    let model=vendor_hid::hex_model((0x373b,0x1330)).ok_or_else(||io::Error::other("missing RS6 USB"))?;
    ensure(model.layout()=="ATK-RS6V2"&&vendor_hid::HEX_USAGE==0xff60_0061&&vendor_hid::hex_report(0,384),"RS6 admission")?;
    for m in [Rs6::Factory,Rs6::Missing,Rs6::BadScale]{r.sample(&rs6_session(m,model)?)?;}
    for usb in [(0x48d,0x1330),(0x373b,0x21eb)]{r.refused(vendor_hid::hex_model(usb).is_none(),"foreign RS6 model")?;}
    r.refused(vendor_hid::HEX_USAGE!=0x0001_0061,"wrong RS6 page")?;
    r.refused(!vendor_hid::hex_report(0,31),"short RS6 payload")?;
    let mut ownership=std::collections::BTreeMap::new();
    for name in ["addressed","hex80"]{vendor_hid::unique_candidate(&mut ownership,1,name);}
    r.refused(ownership.get(&1)==Some(&None),"RS6 double claim")?;
    for m in [Rs6::Busy,Rs6::Offset,Rs6::Truncated,Rs6::Cancelled]{r.refused(rs6_session(m,model)?.frames==0,"RS6 bad report")?;}
    r.record("proof_to_subscribe",1);r.record("layout_auto",1);
    Ok(r)
}
#[test] fn gamma_qualification(){gamma().unwrap();}
#[test] fn rs6_qualification(){rs6().unwrap();}

// Reconstructed reports, never a claim of captured RS8 hardware input.
// The driver reads physical channels only. Reject even an attempted keymap,
// mode switch, calibration or configuration write in every scenario.
#[derive(Clone, Copy, PartialEq)]
enum Rs8 { Stock, Missing, BadScale, Loss, Busy, Offset, Truncated, Count, Cancelled }

fn rs8_session(mode: Rs8, model: &vendor_hid::HexModel) -> io::Result<Trace> {
    use Rs8::*;
    let max: u16 = if matches!(mode, Missing | BadScale) { 3300 } else { 3500 };
    let mut wire = Replay::new(move |w, q, out| {
        let n = w.writes.len();
        ensure(out == Output::Interrupt && q.starts_with(&[2,0x96]), "RS8 read only")?;
        if n == 1 {
            ensure(q == [2,0x96,0x24], "RS8 scale request")?;
            if mode == Busy { return Err(io::ErrorKind::PermissionDenied.into()); }
            if mode != Missing {
                let mut p = vec![2,0x96,0x24,0x0d,0xac];
                if mode == BadScale { p[3..].fill(0xff); }
                w.replies.push_back(p);
            }
            return Ok(());
        }
        ensure(q.len() == 8 && q[2..6] == [0x1c,0,0,0] && q[6] % 4 == 0
            && q[6] <= 100 && q[7] == 4, "RS8 chunk bounds")?;
        let mut p = vec![0;384];
        p[..8].copy_from_slice(q);
        if n == 2 {
            match mode {
                Offset => p[6] = 4,
                Count => p[7] = 3,
                Truncated => p.truncate(27),
                _ => {}
            }
        } else {
            // Drop one tail reply mid-chord. Other groups must still progress.
            if mode == Loss && n == 54 { return Ok(()); }
            if n > 236 { w.replies.push_back(vec![]); return Ok(()); }
            for i in 0..usize::from(q[7]) {
                let slot = usize::from(q[6]) + i;
                let travel = match slot {
                    36 if n <= 54 => max,             // W
                    95 if n <= 54 => 20,              // Menu, shallow
                    96 if n <= 54 => 1700,            // Fn
                    100 if n <= 54 => 1660,           // Down
                    101 if n <= 54 || n >= 159 => max,// Right, held at stop
                    66 => max,                         // non-key must stay ignored
                    _ => 0,
                };
                p[10+5*i..12+5*i].copy_from_slice(&travel.to_be_bytes());
            }
            if q[6] == 100 {
                if mode == Missing {
                    p[7] = 2;
                    p.truncate(18);
                } else {
                    p[18..28].fill(0xff); // unused records are not sensor values
                }
            }
        }
        w.replies.push_back(p);
        Ok(())
    });
    wire.stop = mode == Cancelled;
    let mut trace = Trace::default();
    let mut chord = false;
    let mut neutral_before_stop = false;
    let mut held = false;
    let result = vendor_hid::drive_hex_with_priorities(&mut wire, model, |keys, priorities| {
        priorities.fill(0);
        for (i,&hid) in keys.iter().enumerate() {
            if hid == 79 { priorities[i] = 2; }
            if hid == 26 { priorities[i] = 1; }
        }
    }, |v| {
        trace.frame(v)?;
        if v[26] == 1.0 && v[79] == 1.0 {
            chord |= v[81] == crate::hex80::halljoy_hex80_depth(1660,max,8)
                && v[101] > 0.0 && v[101] < 0.01 && v[1033] > 0.4
                && v.iter().filter(|&&d| d > 0.0).count() == 5;
        }
        if neutral_before_stop && v[79] == 1.0 { held = true; }
        neutral_before_stop |= chord && trace.final_neutral;
        Ok(())
    });
    if matches!(mode, Stock | Missing | BadScale | Loss) {
        result?;
        ensure(chord && neutral_before_stop && held && trace.first_neutral
            && trace.final_neutral && trace.full && trace.intermediate, "RS8 chord/cleanup")?;
        let addresses = &wire.writes[158..210];
        ensure(addresses.iter().filter(|(q,_)| q[6] == 100).count() >= 24
            && (0..26).all(|g| addresses.iter().any(|(q,_)| q[6] == g*4)),
            "RS8 final-group priority or background starvation")?;
    } else {
        let expected = match mode { Cancelled => 0, Busy => 1, _ => 2 };
        ensure(trace.frames == 0 && wire.writes.len() == expected
            && result.is_ok() == (mode == Cancelled), "RS8 proof boundary")?;
    }
    Ok(trace)
}

pub(super) fn rs8() -> io::Result<Receipt> {
    let model = vendor_hid::hex_model((0x373b,0x12a0)).ok_or_else(|| io::Error::other("RS8 USB"))?;
    ensure(model.layout() == "ATK RS8 Air ANSI" && model.report(0,384)
        && crate::verified_layout::find("hex80","ATK-RS8AIR") == Some(model.layout()), "RS8 layout")?;
    let mut r = Receipt::default();
    for mode in [Rs8::Stock, Rs8::Missing, Rs8::BadScale, Rs8::Loss] {
        r.sample(&rs8_session(mode,model)?)?;
    }
    for id in [(0x36b0,0x3002),(0x373b,0x21c4),(0x373b,0x12ca)] {
        r.refused(vendor_hid::hex_model(id).is_none(),"RS8 wrong device")?;
    }
    let mut desc = [6,0x60,0xff,9,0x61,0xa1,1,0x75,8,0x96,0x80,1,0x81,2,0x91,2,0xc0];
    let valid = |d: &[u8]| crate::descriptor::reports(d).and_then(|rep| rep.match_io(
        vendor_hid::HEX_USAGE, |r| model.report(r.id,r.bytes), |r| model.report(r.id,r.bytes))).is_some();
    ensure(valid(&desc), "RS8 IO")?;
    desc[4] = 0x62;
    r.refused(!valid(&desc), "RS8 foreign collection")?;
    r.refused(!model.report(0,383), "RS8 short report")?;
    r.refused(!model.report(1,384), "RS8 numbered report")?;
    let mut claims = std::collections::BTreeMap::new();
    for owner in ["one","two"] { vendor_hid::unique_candidate(&mut claims,1,owner); }
    r.refused(claims.get(&1) == Some(&None),"RS8 ambiguous")?;
    for mode in [Rs8::Busy,Rs8::Offset,Rs8::Truncated,Rs8::Count,Rs8::Cancelled] {
        r.refused(rs8_session(mode,model)?.frames == 0,"RS8 invalid session")?;
    }
    for field in ["proof_to_subscribe","layout_auto","priority_tail","read_only"] { r.record(field,1); }
    Ok(r)
}

#[test]
fn rs8_qualification() { rs8().unwrap(); }
