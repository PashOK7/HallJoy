pub(crate) fn qualify()->io::Result<crate::qualification::Receipt>{
    use crate::qualification::{ensure,Receipt,Trace};
    let mut r=Receipt::default();
    ensure(USB_ID==(0x2e3c,0xc365)&&REPORT_ID==1&&REPORT_BYTES==64&&COLLECTION==0xff1b_0091,"W669 envelope")?;
    for (index,name) in [Some("SI2828HEARGB"),Some("SI2828KZHEARGB"),None].into_iter().enumerate(){
        let mut w=Replay::new(name);
        w.short_range=index==1;
        w.zero_range=index==2;
        w.complete_map=false;
        w.live=vec![event(68,0,3),event(68,170,3),event(70,340,5),event(68,0,3)];
        let proof=prove(&mut w,"WIN 68 HE")?;
        let count=proof.matrix.iter().filter(|&&k|k!=0).count();
        ensure(count==68&&proof.win68&&!w.writes.iter().any(|p|p[1]==0x18),"WIN68 matrix proof")?;
        r.record("physical_channels",count);
        let mut t=Trace::default();
        let mut seen=vec![];
        let mut preset=None;
        activate(&mut w,proof,true,|p|preset=Some(p),|v|{seen.push([v[4],v[7]]);t.frame(v)})?;
        ensure(preset==Some("Aula WIN 68 HE Standard ANSI")&&!w.streaming&&w.writes.len()==4&&
            w.writes[1][5..7]==[24,4]&&w.writes[2][5..7]==[24,2]&&w.writes[3][5..7]==[24,3],"WIN68 command or layout")?;
        ensure(seen==[[0.,0.],[0.5,0.],[0.5,1.],[0.,1.],[0.,0.]],"WIN68 sequence")?;
        r.sample(&t)?;
    }
    r.refused(COLLECTION!=0xff1b_0090,"wrong W669 usage")?;
    let mut foreign=Replay::new(None);
    foreign.complete_map=false;
    r.refused(prove(&mut foreign,"Unrelated keyboard").is_err(),"foreign keyboard")?;
    let mut denied=Replay::new(None);
    denied.denied=true;
    r.refused(prove(&mut denied,"WIN 68 HE").is_err()&&denied.writes.is_empty(),"W669 access")?;
    let mut bad=Replay::new(None);
    bad.max=0;
    r.refused(prove(&mut bad,"WIN 68 HE").is_err(),"W669 scale")?;
    for i in 0..3{
        let mut w=Replay::new(Some("SI2828HEARGB"));
        let proof=prove(&mut w,"WIN 68 HE")?;
        w.cancelled.set(i==1);
        w.bad_enable=i==2;
        let mut connected=false;
        let mut attempts=0;
        let s=activate(&mut w,proof,i!=0,|_|connected=true,|_|{attempts+=1;Ok(())});
        r.refused(!connected&&attempts==0&&!w.streaming&&
            match i{0=>s.is_err()&&w.writes.len()==2,1=>s.is_ok()&&w.writes.len()==2,
                _=>s.is_err()&&w.writes.len()==4&&w.writes[3][6]==3},"W669 unproved subscription")?;
    }
    let mut claims=std::collections::BTreeMap::new();
    for i in [1,2]{crate::vendor_hid::unique_candidate(&mut claims,USB_ID,i);}
    r.refused(claims.get(&USB_ID)==Some(&None),"W669 collision")?;
    for k in ["proof_to_subscribe","layout_auto","vendor_framing","short_descriptor_length","connected_after_sample"]{r.record(k,1);}
    Ok(r)
}

#[test] fn win68_qualification(){qualify().unwrap();}

pub(crate) fn qualify_dharma() -> io::Result<crate::qualification::Receipt> {
    use crate::qualification::{Receipt, Trace, ensure};
    use crate::support_advisory::{self, Proof};
    let mut r = Receipt::default();
    let mut expected = [0u8; SLOTS];
    for &(slot, hid, _, _) in &dharma::KEYS {
        ensure(!expected.contains(&hid) && expected[slot] == 0, "overlapping Dharma sensors")?;
        expected[slot] = hid;
    }
    ensure(expected[80] == 40 && expected[100] == 135 && expected[109] == 88 &&
           expected[116] == 44 && expected[121] == 250 && expected[130] == 99,
           "ABNT2 main, numpad and Fn locations")?;
    for (i, id) in [Some(dharma::PRODUCT), None, Some("7555brhexyxcpargb "), Some(dharma::PRODUCT)]
        .into_iter().enumerate()
    {
        let mut w = Replay::new(id);
        // Model the tester's absent table and hostile assignment metadata.
        // None of these assignments is necessary to address physical sensors.
        match i {
            0 => w.complete_map = false,
            1 => w.overrides.fill(0xff),
            2 => w.overrides.fill(4),
            _ => {
                w.overrides[68] = 7;
                w.overrides[70] = 0xff;
                w.overrides[1] = 0xfe;
            }
        }
        let proof = prove(&mut w, "K556RGB-M")?;
        ensure(proof.matrix == expected && proof.layout_product() == Some(dharma::PRODUCT)
            && !proof.win68 && proof.travel_range() == (8, 340), "Dharma identity and range")?;
        w.live = vec![event(116, 0, 3), event(68, 170, 3), event(70, 340, 5),
                      event(68, 8, 3), event(70, 0, 3)];
        for &(slot, _, _, _) in &dharma::KEYS {
            w.live.extend([event(slot, 255, 5), event(slot, 0, 3)]);
        }
        let mut preset = None;
        let mut trace = Trace::default();
        let mut n = 0;
        let mut activity = Vec::new();
        activate_observed(&mut w, proof, true, |layout| preset = Some(layout), |frame| {
            if n < 5 {
                let chord = [[0.,0.], [0.5,0.], [0.5,1.], [0.,1.], [0.,0.]];
                ensure([frame[4],frame[7]] == chord[n], "Dharma independent A and D")?;
            } else if n < 5 + 2 * dharma::KEYS.len() {
                let hid = dharma::KEYS[(n - 5) / 2].1 as usize;
                let down = (n - 5) % 2 == 0;
                ensure(frame[hid] == if down { 0.75 } else { 0.0 }
                    && frame.iter().filter(|&&v| v != 0.).count() == usize::from(down),
                    "Dharma per-key travel and release")?;
            }
            n += 1;
            trace.frame(frame)
        }, |count| activity.push(count))?;
        ensure(activity.len() == n - 1 && activity[..5] == [0, 1, 2, 1, 0],
               "Dharma physical events, excluding cleanup")?;
        ensure(n == 6 + 2 * dharma::KEYS.len() && preset == Some(dharma::PRESET)
            && w.writes.len() == 4 && w.writes[2] == aula::stream::mask(&expected)
            && w.writes[3] == analog(3, false) && !w.streaming,
            "Dharma layout, physical mask and cleanup")?;
        r.sample(&trace)?;
    }
    for (product, name) in [(Some("7555USHEXYXK556CPARGB"), dharma::USB_NAME), (None, "K556RGB")] {
        let mut other = Replay::new(product);
        other.complete_map = false;
        r.refused(prove(&mut other, name).is_err() && !other.streaming
            && !other.writes.iter().any(|p| p[6] == 2), "foreign W669 identity")?;
    }
    check_boundaries(&mut r, dharma::PRODUCT, dharma::USB_NAME)?;
    let notice = |id, preset| support_advisory::flags(7, id, Some(preset), Proof::Standard);
    ensure(notice(USB_ID, dharma::PRESET) == 0, "Dharma USB support notice")?;
    ensure(notice(USB_ID, "Redragon K673WB-RGB-M ANSI") & 2048 != 0
        && notice((USB_ID.0, 0), dharma::PRESET) & 2048 != 0,
        "Dharma approval must match both layout and product")?;
    r.record("supported_no_notice", 1);
    r.record("physical_channels", dharma::KEYS.len());
    r.record("proof_to_subscribe", 1);
    r.record("layout_auto", 1);
    r.record("vendor_framing", 1);
    Ok(r)
}

#[test]
fn dharma_qualification() { qualify_dharma().unwrap(); }

fn check_boundaries(r: &mut crate::qualification::Receipt, product: &'static str, usb: &str) -> io::Result<()> {
    r.refused(COLLECTION == 0xff1b_0091 && REPORT_BYTES == 64 && REPORT_ID == 1
        && USB_ID == (0x2e3c, 0xc365), "W669 interface contract")?;
    let mut denied = Replay::new(Some(product));
    denied.denied = true;
    r.refused(prove(&mut denied, usb).is_err() && denied.writes.is_empty(), "access denied")?;
    let mut bad = Replay::new(Some(product));
    bad.max = 0;
    r.refused(prove(&mut bad, usb).is_err() && bad.writes.len() == 2, "invalid travel")?;
    for i in 0..3 {
        let mut w = Replay::new(Some(product));
        let p = prove(&mut w, usb)?;
        w.cancelled.set(i == 1);
        w.bad_enable = i == 2;
        let mut selected = false;
        let result = activate(&mut w, p, i != 0, |_| selected = true, |_| Err(io::Error::other("early frame")));
        r.refused(!selected && !w.streaming && match i {
            0 => result.is_err() && w.writes.len() == 2,
            1 => result.is_ok() && w.writes.len() == 2,
            _ => result.is_err() && w.writes.len() == 4 && w.writes[3] == analog(3, false),
        }, "W669 subscription boundary")?;
    }
    let mut claims = std::collections::BTreeMap::new();
    for k in [1,2] { crate::vendor_hid::unique_candidate(&mut claims, USB_ID, k); }
    r.refused(claims.get(&USB_ID) == Some(&None), "ambiguous W669 interface")?;
    Ok(())
}

pub(crate) fn qualify_fizz() -> io::Result<crate::qualification::Receipt> {
    use crate::qualification::{Receipt, Trace, ensure};
    use crate::support_advisory::{self, Proof};
    let mut r = Receipt::default();
    let generic = "Gaming Keyboard";
    for (i, (product, usb, expected, count)) in [
        (Some("7153USHEXYXCPARGB"), generic, fizz::ANSI, 61),
        (Some("7153USHEXYXX6GTCPARGB"), generic, fizz::ANSI, 61),
        (Some("7153ushexyxacpargb "), generic, fizz::ANSI, 61),
        (Some("7153USHEDC546CPARGB"), generic, fizz::ANSI, 61),
        (Some("7153USHEXYXJCARGB"), generic, fizz::ANSI, 61),
        (Some("7153UKHEXYXCPARGB"), generic, fizz::ISO, 62),
        (Some("7153BRHEXYXCPARGB"), generic, fizz::ABNT2, 63),
        (None, "K617RGB-MP", fizz::ANSI, 61),
        (None, "K617RGB-MPSP", fizz::ISO, 62),
        (None, "K617RGB-MP (PT)", fizz::ABNT2, 63),
    ].into_iter().enumerate() {
        let mut w = Replay::new(product);
        match i % 4 {
            0 => w.complete_map = false,
            1 => w.overrides.fill(0xff),
            2 => w.overrides.fill(4),
            _ => { w.overrides[68] = 7; w.overrides[70] = 0xff; w.overrides[1] = 0xfe; }
        }
        let mut observed = false;
        let proof = prove_observed(&mut w, usb, |source, id| {
            observed = source == if product.is_some() { "firmware" } else { "descriptor" }
                && id.and_then(fizz::preset) == Some(expected);
        })?;
        let m = proof.matrix;
        ensure(observed && proof.physical_channels() == count && proof.travel_range() == (8, 340)
            && m[68] == 4 && m[70] == 7 && m[120] == 250 && m[116] == 44
            && match expected {
                fizz::ANSI => m[58] == 49 && m[100] == 229 && m[122] == 228,
                fizz::ISO => m[79] == 50 && m[89] == 100 && m[100] == 0 && m[102] == 229 && m[124] == 228,
                _ => m[79] == 50 && m[89] == 100 && m[100] == 135 && m[102] == 229 && m[124] == 228,
            }, "K617 regional matrix")?;
        w.live = vec![event(116,0,3), event(68,170,3), event(70,340,5), event(68,8,3), event(70,0,3)];
        let mut hids = Vec::new();
        for (slot, &key) in m.iter().enumerate().filter(|(_, key)| **key != 0) {
            ensure(!hids.contains(&key), "duplicate K617 channel")?;
            hids.push(key);
            w.live.extend([event(slot,255,5),event(slot,0,3)]);
        }
        let mut selected = None;
        let mut trace = Trace::default();
        let mut n = 0;
        activate(&mut w, proof, true, |layout| selected = Some(layout), |frame| {
            if n < 5 {
                let chord = [[0.,0.], [0.5,0.], [0.5,1.], [0.,1.], [0.,0.]];
                ensure([frame[4],frame[7]] == chord[n], "K617 independent A and D")?;
            } else if n < 5 + count * 2 {
                let hid = hids[(n - 5) / 2] as usize;
                let down = (n - 5) % 2 == 0;
                ensure(frame[hid] == if down { 0.75 } else { 0.0 }
                    && frame.iter().filter(|&&v| v != 0.).count() == usize::from(down),
                    "K617 individual release")?;
            }
            n += 1;
            trace.frame(frame)
        })?;
        ensure(n == 6 + count * 2 && selected == Some(expected) && !w.streaming
            && w.writes.len() == 4 && w.writes[2] == aula::stream::mask(&m)
            && w.writes[3] == analog(3,false), "K617 subscription and layout")?;
        let notice = |id| support_advisory::flags(7, id, selected, Proof::Standard);
        ensure(notice(USB_ID) == 0 && notice((USB_ID.0, 0)) & 2048 != 0,
            "K617 approval requires the verified USB product and regional layout")?;
        r.sample(&trace)?;
    }
    for (id, name) in [(Some("7153USHEUNKNOWN"), "K617RGB-M"), (None, generic), (None,"K617")] {
        let mut w = Replay::new(id);
        w.complete_map = false;
        let mut safe = false;
        let refused = prove_observed(&mut w, name, |_, id| safe = id.is_none()).is_err();
        r.refused(safe && refused && !w.writes.iter().any(|v| v[6] == 2), "K617 unsafe fallback")?;
    }
    check_boundaries(&mut r, "7153USHEXYXACPARGB", generic)?;
    r.record("physical_channels", 61);
    r.record("iso_channels", 62);
    r.record("brazil_channels", 63);
    r.record("supported_no_notice", 1);
    r.record("proof_to_subscribe", 1);
    r.record("layout_auto", 1);
    r.record("vendor_framing", 1);
    Ok(r)
}

#[test]
fn fizz_qualification() { qualify_fizz().unwrap(); }
