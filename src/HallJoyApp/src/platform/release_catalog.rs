//! Independent image contract for the full desktop application.
//! Keep this list explicit. Do not derive it from routes! or the USB tables.
use std::io;
use super::{diagnostics::GROUPS,vendor};
use halljoy_mapping::{support_advisory as advisory,vendor_hid};

const REQUIRED:&[&str]=&[
    "A0","Ace60","Ace68Gt","Addressed","ApexLegacy","ApexMiniRadio","ApexMiniUsb","ApexTklGen3",
    "BkX68","Boom68","CorsairK70","CorsairVanguard","DrunkDeer","FuryM30","Gt75","He80",
    "Hero","Hex","JingTai","KeychronDepth","KeychronOnboard","KeychronTravel","LogitechRapid",
    "MHub","Mad68Dual","Mad68ProR","Madlions","Magcore87","MelGeek","Mini60","Nano68",
    "Neo65","OpenAir75","Razer","Rm6x21","RongYuanCombined","RongYuanPoll","RongYuanRadio",
    "RongYuanStream","Sayo","SparkLink","Tartarus","W669","Witmod","Wooting","Yotei104",
];

fn require(ok:bool,reason:&str)->io::Result<()>{
    if ok{Ok(())}else{Err(io::Error::other(format!("Incomplete HallJoy image: {reason}")))}
}
/// Exercise the desktop owner itself before a transport or output starts.
/// The same executable must preserve passive input until the firmware has
/// proved that the requested binding representation fits.
#[cfg(any(windows, target_os = "linux"))]
pub(crate) fn onboard()->io::Result<()>{
    use super::{Source, GamepadProfile, onboard::{Firmware,Mode}};
    let mut mode=Mode::new(false);
    require(Source::K4Onboard.onboard() && mode.indicator().is_none(),"onboard without proof")?;
    let path=std::path::Path::new("offline-k4");
    let v1=Firmware{flags:2,capacity:5044};
    let v3=Firmware{flags:2,capacity:5328};
    mode.proof(path,Some(v1));
    require(mode.indicator().is_some() && !mode.requested,"K4 switch without takeover")?;
    mode.select(true,true);
    let button=GamepadProfile::from_ini(b"[Input]
ButtonPressThreshold=900
[Pad1_Buttons]
A=4",None)
        .map_err(|e|io::Error::other(e.to_string()))?;
    require(mode.preflight(&button).is_err() && !mode.reserved,"K4 early lease")?;
    mode.proof(path,Some(v3));
    require(mode.preflight(&button).is_ok() && mode.indicator().is_some_and(|s|s.firmware==Some(v3)),"K4 compatible profile")?;
    mode.select(false,true);
    mode.proof(path,None);
    require(!mode.requested && mode.indicator().is_none(),"K4 stale switch")
}

pub(crate) fn full()->io::Result<()>{
    #[cfg(any(windows, target_os = "linux"))]
    onboard()?;
    require(GROUPS.len()==REQUIRED.len(),"route count")?;
    for &name in REQUIRED{
        require(GROUPS.iter().filter(|n|**n==name).count()==1,name)?;
    }
    // Product gates, collection ownership and sample proof are tested by
    // the per-family replay. Exercise the actual runtime dispatcher here.
    for (vid,pid,label) in [
        (0x38f0,0x0000,""), // unrelated device
        (0x19f5,0x6120,"OpenAir75"),(0x0c45,0x8092,"He80"),
        (0x0c45,0x80cc,"BkX68"),(0x369b,0x00b0,"Magcore87"),
        (0x0c45,0x80ac,"Yotei104"),(0x0c45,0x80b5,"Boom68"),
        (0x0416,0x7372,"Witmod"),(0x0c45,0x80a2,"Mini60"),
        (0x0c45,0x8032,"Mini60"),(0x0c45,0x80a1,"Mini60"),
        (0x28e9,0x3265,"Mad68Dual"),(0x373b,0x1109,"Mad68ProR"),
        (0x373b,0x1330,"Hex"),(0x373b,0x12a0,"Hex"),(0x352d,0x2387,"DrunkDeer"),
        (0x046d,0xc364,"LogitechRapid"),(0x046d,0xc35f,"LogitechRapid"),
        (0x0416,0x0114,"MelGeek"),
        (0x3837,0x300d,"MHub"),(0x3837,0x3003,"MHub"),(0x373b,0x106d,"Nano68"),
        (0x3837,0x302d,"Gt75"),(0x3837,0x3007,"Ace68Gt"),(0x41e4,0x2101,"Ace60"),
        (0x19f5,0xfb28,"FuryM30"),(0x1b1c,0x2b14,"CorsairK70"),
        (0x1b1c,0x2b0e,"CorsairVanguard"),(0x372e,0x103e,"Hero"),
        (0x1ca4,0x0101,"Rm6x21"),(0x1ca2,0x1901,"Rm6x21"),
        (0x1c4f,0xee88,"JingTai"),(0x8089,0x0009,"Sayo"),
        (0x1038,0x1610,"ApexLegacy"),(0x1038,0x1642,"ApexTklGen3"),
        (0x1038,0x1624,"ApexMiniRadio"),(0x1038,0x1626,"ApexMiniUsb"),
        // Disabled F75 research must never be probed.
        (0x38a6,0x2729,""),(0x38a6,0x2742,""),(0x0c45,0xfefe,""),
    ]{
        let selected=vendor::catalog_route((vid,pid),if vid==0x1c4f{"CLOUD98 KEYBOARD "}else{""});
        if selected.unwrap_or_default()!=label{
            return Err(io::Error::other(format!("USB {vid:04X}:{pid:04X} expected {label}, got {selected:?}")));
        }
    }
    require(vendor_hid::sparklink::candidate((0x1ca6,0x3002))
        &&!vendor_hid::sparklink::candidate((0x3151,0x3002))
        &&vendor_hid::addressed::candidate((0x38ee,0x0016))
        &&!vendor_hid::addressed::candidate((0x372e,0x103e)), "shared interface ownership")?;
    require(!vendor_hid::mini60::pro_name("Red Square Alumix 68 Yotei")
        &&vendor_hid::mini60::pro_name("AULA MINI60 HE PRO"),"Alumix 68 ownership")?;
    let limited=advisory::flags(26,(0x28e9,0x3265),None,advisory::Proof::Standard);
    require(limited==advisory::Mad68DualLimited&&advisory::notice(limited)
        .is_some_and(|n|n.severity==advisory::Severity::Limited),"MAD68 V2 Dual limited warning")?;
    require(advisory::notice(advisory::YOTEI_SELECTED_ONLY).is_some(),"Alumix 104 advisory")?;
    require(crate::rongyuan::receiver::candidate((0x3151, 0x5026))
        && !crate::rongyuan::receiver::candidate((0x3150, 0x5026)), "FUN60 Pro receiver")?;
    // Resolve the identity returned by the RF route through the actual preset aliases.
    let stock = crate::layouts::Catalog {
        items: crate::layouts::Catalog::stock().collect(), warnings: Vec::new(),
    };
    let mut rs8_desc = [0x06,0x60,0xff,9,0x61,0xa1,1,9,0x62,0x15,0,0x26,0xff,0,
        0x96,0x80,1,0x75,8,0x81,2,9,0x63,0x15,0,0x26,0xff,0,0x96,0x80,1,0x75,8,0x91,2,0xc0];
    let rs8 = vendor::rs8_layout(&rs8_desc);
    require(rs8 == Some("ATK RS8 Air ANSI")
        && rs8 == halljoy_mapping::verified_layout::find("hex80","ATK-RS8AIR")
        && rs8.and_then(|name| stock.index(name)).is_some_and(|i| {
            let item = &stock.items[i];
            item.keys.len() == 87 && item.keys.iter().map(|k| k.hid)
                .eq(vendor_hid::RS8_KEYS.into_iter().filter(|&k| k != 0))
                && item.keys.iter().any(|k| k.hid == 101 && k.label == "Menu")
        })
        && advisory::flags(2, vendor_hid::RS8_USB, rs8, advisory::Proof::Standard) == 0
        && advisory::flags(2, (0x373b, 0x12a1), rs8, advisory::Proof::Standard)
            == advisory::AtkHex80Family, "RS8 Air verified USB layout and exact notice scope")?;
    for index in [4,15,29] {
        rs8_desc[index] ^= 1;
        require(vendor::rs8_layout(&rs8_desc).is_none(),"RS8 foreign descriptor")?;
        rs8_desc[index] ^= 1;
    }
    {
        use halljoy_mapping::nuphy::{bloody, passive_layout};
        let (vid, pid) = bloody::USB;
        let preset = passive_layout(vid, pid);
        require(preset == Some(bloody::PRESET)
            && preset == halljoy_mapping::verified_layout::find("nuphy-a0", "BLOODY-MS98-PLUS-1956-BA49")
            && stock.index(bloody::PRESET).is_some_and(|i| {
                let item = &stock.items[i];
                item.keys.len() == 99 && item.keys.iter().map(|k| k.hid)
                    .eq(bloody::KEYS.iter().map(|key| key.0))
            })
            && advisory::flags(41, bloody::USB, preset, advisory::Proof::Standard)
                == advisory::CritHit, "Bloody MS98 Plus calibrated A0 layout and notice")?;
    }
    for (board, slots, marker, preset) in [
        (2494, 87, "RY1B-2494", halljoy_mapping::rongyuan::MX82_ANSI),
        (3098, 88, "RY1B-3098", halljoy_mapping::rongyuan::MX82_ISO),
    ] {
        let usb = halljoy_mapping::rongyuan::MX82_USB;
        let mx = halljoy_mapping::rongyuan::wired_profile(board, usb.0.into(), usb.1.into())
            .ok_or_else(|| io::Error::other("Missing CHERRY MX 8.2 Pro TMR"))?;
        require(mx.layout == Some(preset)
            && mx.layout == halljoy_mapping::verified_layout::find("rongyuan-stream", marker)
            && stock.index(preset).is_some_and(|i| {
                let item = &stock.items[i];
                let has = |hid| item.keys.iter().any(|k| k.hid == hid);
                let iso = board == 3098;
                item.keys.len() == slots && has(0x409)
                    && has(49) != iso && has(50) == iso && has(100) == iso
                    && item.keys.iter().all(|k| k.hid != 0
                        && mx.keys.iter().filter(|&&key| key == k.hid).count() == 1)
                    && mx.keys.iter().filter(|&&k| k != 0).all(|k|
                        item.keys.iter().any(|ui| ui.hid == *k))
                    && item.keys.iter().any(|k| k.hid == 40 && if iso {
                        k.rect == [633, 97, 68, 91] && k.notch == [9, 44]
                    } else {
                        k.rect == [595, 144, 106, 44] && k.notch == [0, 0]
                    })
            })
            && advisory::flags(22, usb, mx.layout, advisory::Proof::Stream(board)) == 0
            && advisory::flags(22, usb, mx.layout, advisory::Proof::Standard)
                == advisory::RongYuanStream, "CHERRY physical layout and wired confirmation")?;
    }
    let tac = halljoy_mapping::rongyuan::wired_profile(2782, 0x3151, 0x502d)
        .ok_or_else(|| io::Error::other("Missing TAC75 HE RongYuan"))?;
    require(tac.layout == Some("Akko TAC75 HE RongYuan ANSI")
        && tac.layout == halljoy_mapping::verified_layout::find("rongyuan-stream", "RY1B-2782")
        && tac.layout.and_then(|name| stock.index(name)).is_some_and(|i| {
            let item = &stock.items[i];
            item.keys.len() == 83 && item.keys.iter().all(|k|
                k.hid != 0 && tac.keys.iter().filter(|&&key| key == k.hid).count() == 1)
        })
        && advisory::flags(22, (0x3151, 0x502d), tac.layout, advisory::Proof::Stream(2782))
            == advisory::RongYuanStream, "TAC75 HE RongYuan wired layout and notice")?;
    let tmr = halljoy_mapping::rongyuan::wired_profile(3800, 0x38ee, 1)
        .ok_or_else(|| io::Error::other("Missing Akko 5075 V5 TMR"))?;
    require(tmr.layout == Some("Akko 5075 V5 TMR ANSI")
        && tmr.layout == halljoy_mapping::verified_layout::find("rongyuan-stream", "RY1B-3800")
        && tmr.layout.and_then(|name| stock.index(name)).is_some_and(|i| {
            let item = &stock.items[i];
            item.label.contains("5075 V5 TMR") && item.keys.len() == 83
                && tmr.keys.iter().filter(|&&key| key != 0).all(|key|
                    item.keys.iter().any(|k| k.hid == *key))
        })
        && advisory::flags(22, (0x38ee, 1), tmr.layout, advisory::Proof::Stream(3800))
            == 0
        && advisory::flags(22, (0x38ee, 1), tmr.layout, advisory::Proof::Stream(3779))
            == advisory::RongYuanStream, "Akko 5075 V5 TMR wired layout and scoped confirmation")?;
    require(stock.index("MonsGeek FUN60 Pro ANSI").is_some_and(|i| {
        let layout = &stock.items[i];
        layout.name == "MonsGeek FUN60 Pro + FUN60 Ultra TMR ANSI" && layout.keys.len() == 61
    }), "FUN60 Pro RF auto-layout")?;
    require(crate::layouts::has_preset(crate::layouts::DEFAULT)
        &&crate::layouts::has_preset("Keychron K4 HE ANSI - Imported")
        &&crate::layouts::has_preset("Dark Project ALU87B Gamma ANSI")
        &&crate::layouts::has_preset("IPI Cloud98 ANSI"),"required presets")?;
    Ok(())
}
#[test]fn desktop_catalog_is_complete(){full().unwrap();}
