//! Runtime model notices. Status never participates in protocol admission.
//! Call only for a proved source, before applying user layout overrides.
#![allow(non_upper_case_globals)]

struct Rule {
    flag: u64,
    protocol: u8,
    allow: &'static [u64],
    excluded: Option<u64>,
    confirmed: &'static [(u64, u16)],
}

include!(concat!(env!("OUT_DIR"), "/support_rules.rs"));

pub const Mad68DualLimited: u64 = 1 << 21;
pub const FamilyCandidate: u64 = 1 << 6;
pub const KeyboardBusy: u64 = 1 << 31;
pub const CorsairVanguardPending: u64 = 1 << 33;
pub const CorsairK70TklPending: u64 = 1 << 35;
type Excluded = ((u16,u16), Option<&'static str>, &'static str);
/// Only used as a fallback for an unconnected desktop. Never OR a model
/// index into flags from proved sources or interpret it as protocol proof.
pub const INVENTORY_ONLY:u64=0xff00_0000_0000_0000;
pub const YOTEI_SELECTED_ONLY:u64=INVENTORY_ONLY;

pub fn excluded(id:(u16,u16), product:impl FnOnce()->Option<String>) -> u64 {
    let mut name=None;
    let mut product=Some(product);
    for (n,&(usb,required,_)) in EXCLUDED.iter().enumerate() {
        if usb!=id {continue;}
        if let Some(expected)=required {
            if let Some(read)=product.take(){name=read();}
            if !name.as_deref().is_some_and(|s|s.trim_end_matches([' ','\r','\n']).eq_ignore_ascii_case(expected)){
                continue;
            }
        }
        return ((n+1) as u64)<<56;
    }
    0
}

fn inventory_notice(mask:u64)->Option<Notice> {
    if mask==YOTEI_SELECTED_ONLY {
        return Some(Notice{ title:"{0}: research incomplete",model:"Red Square Alumix 104 Yotei",
            details:"The firmware reports one selected sensor. Reliable simultaneous key travel is unavailable. Gamepad and MIDI output from this keyboard are disabled.",
            severity:Severity::Unverified });
    }
    let model=EXCLUDED.get(((mask>>56) as usize).checked_sub(1)?)?.2;
    let details=match model {
        "ASUS ROG Falcata"=>"HallJoy does not support analog input on the reviewed stock firmware (8.00.24). The keyboard still works for normal typing.",
        "AULA F75 HE"=>"No usable analog input was found on the reviewed stock firmware. HallJoy support is unavailable; the keyboard keeps working normally. Research is preserved.",
        _=>"HallJoy has checked this keyboard: its firmware does not provide analog key travel that HallJoy can use, so this keyboard will not be supported. It keeps working as a normal keyboard.",
    };
    Some(Notice{title:"{0}: not supported",model,details,severity:Severity::Limited})
}

pub const BoomTrial: u64 = 1 << 48;
pub const NuPhy: u64 = 1 << 12;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Proof {
    #[default]
    Standard,
    StockTravel,
    BoomStatus,
    Shark(u32),
    Snapshot(u32),
    Stream(u32),
}

pub fn token(preset: &str) -> u64 {
    match preset {
        crate::nuphy::bloody::PRESET => 0x1956ba4900000001,
        crate::rongyuan::MX82_ANSI => 0x046a012d000009be,
        crate::rongyuan::MX82_ISO => 0x046a012d00000c1a,
        crate::vendor_hid::RS8_ANSI => 0x373b12a000000001,
        // Original IDs from attackshark_pro_layout_identity.h, aula_rm_family.h
        // and the regional K617 overrides in the Windows W669 backend.
        crate::vendor_hid::logitech_rapid::g512x::ANSI => 0x046dc35f00000001,
        crate::vendor_hid::logitech_rapid::g512x::ISO => 0x046dc35f00000002,
        "ATTACK SHARK X65 Pro HE ANSI" => 0x5348583635414e53,
        "ATTACK SHARK X68 Pro HE ANSI" => 0x5348583638414e53,
        "ATTACK SHARK X82 Pro HE ANSI" => 0x5348583832414e53,
        "Aula WIN 60 HE PRO ANSI" => 0x57494e363050524f,
        "Aula WIN 68 HE PRO / MAX ANSI" => 0x57494e363850524f,
        "Aula HERO 68 HE PRO ANSI" => 0x484552363850524f,
        crate::rongyuan::TAC75_RY_PRESET => 0xbeb7e73a34ddd700,
        crate::rongyuan::AKKO_TMR_PRESET => 0x3fc3a3f11d062cc4,
        crate::w669::dharma::PRESET => 0x4b35353600000001,
        "Redragon K617 HE ANSI" => 0x4b36313700000001,
        "Redragon K617 HE ABNT2" => 0x4b36313700000002,
        crate::w669::fizz::ISO => 0x4b36313700000003,
        _ => TOKENS.binary_search_by_key(&preset, |item| item.0).map_or(0, |i| TOKENS[i].1),
    }
}

pub fn flags(protocol: u8, id: (u16, u16), preset: Option<&str>, proof: Proof) -> u64 {
    let (vid, pid) = id;
    let (protocol, board) = match proof {
        Proof::StockTravel => return KeychronStock,
        Proof::BoomStatus => return BoomTrial,
        Proof::Shark(board) => (17, board),
        Proof::Snapshot(board) => (21, board),
        Proof::Stream(board) => (22, board),
        Proof::Standard => (protocol, 0),
    };
    let token = match (protocol, vid, pid) {
        (4, ..) => (u64::from(vid) << 16) | u64::from(pid),
        (25, 0x1038, 0x1610) => 0, // confirmed legacy Apex uses the zero token
        (26, ..) => return Mad68DualLimited,
        (41, 0x19f5, 0x6130 | 0x6132 | 0x6112 | 0xa011) => return NuPhy,
        (3 | 30, ..) if preset.is_none() => return GenericProtocol,
        // MX 8.2 shares one PID across two layouts. Only the matching wired
        // identity may use the catalog's confirmed (preset token, PID) pair.
        (22, ..) if matches!(preset, Some(crate::rongyuan::MX82_ANSI | crate::rongyuan::MX82_ISO))
            && (id != crate::rongyuan::MX82_USB
                || crate::rongyuan::wired_profile(board, vid.into(), pid.into())
                    .and_then(|profile| profile.layout) != preset) => 0,
        _ => preset.map_or(0, token),
    };
    let mut flags = 0;
    for rule in RULES {
        if rule.protocol == protocol
            && (rule.allow.is_empty() || rule.allow.contains(&token))
            && rule.excluded != Some(token)
            && !rule.confirmed.contains(&(token, pid))
        {
            flags |= rule.flag;
        }
    }
    // Same physical geometry on different boards. Do not suppress the notice
    // for the whole family after one successful hardware test.
    match (protocol, vid, pid, board) {
        (17, 0x3151, 0x5029, 3743) => flags & !AttackShark,
        (22, 0x3151, 0x5030 | 0x5038, 4226) | (22, 0x38ee, 1, 3951 | 3800) => flags & !RongYuanStream,
        _ => flags,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Severity { Limited, Review, Unverified }

pub const DISMISS_DELAY_SECS: u64 = 60;

/// Only the invitation and informational hardware review may be hidden.
/// Closing them never silences failures or warnings about typing side effects.
pub fn dismissible(mask: u64, connected: bool, failure: bool) -> bool {
    !failure && (mask == 0 || (connected && mask & (Mad68DualLimited | CorsairVanguard
        | KeyboardBusy | FamilyCandidate | NuPhy | CorsairVanguardPending | CorsairK70TklPending) == 0))
}

impl Severity {
    /// Background, outline, accent, title, QR paper and ink in that order.
    pub const fn palette(self) -> [[u8; 3]; 6] {
        match self {
            Self::Limited => [[51,30,35],[118,61,72],[214,103,122],[245,164,182],[239,209,216],[73,31,43]],
            Self::Review => [[53,42,24],[140,102,40],[239,179,70],[255,205,112],[250,229,186],[62,42,12]],
            Self::Unverified => [[35,38,44],[100,110,125],[155,166,185],[210,218,230],[210,215,224],[38,43,52]],
        }
    }
}

#[derive(Clone, Copy)]
pub struct Notice {
    pub title: &'static str,
    pub model: &'static str,
    pub details: &'static str,
    pub severity: Severity,
}

// Only plain hardware review notices may become a testing invitation.
// A matching USB identity alone cannot establish that travel is arriving.
const REVIEW_ONLY: u64 = AttackShark | Hero84 | AulaRm | GravaStar | Ipi | Mg75Pro
    | Redragon | Slice75 | RongYuan | RongYuanStream | TartarusPro | Neo65
    | SparkLinkV2 | SteelSeriesApex | AtkHex80Family | MchoseFamily | LogitechRapid
    | MelGeekMade68Air | FirePhoenixBkX68 | EpomakerHe80 | EpomakerMagcore87
    | DarkProjectGamma | CritHit;

pub fn display_notice(mask: u64, has_travel: bool) -> Option<Notice> {
    if has_travel && mask != 0 && mask & !REVIEW_ONLY == 0 {
        return Some(Notice {
            title: "Help test your keyboard",
            details: "HallJoy is receiving key travel data. Map a key to a gamepad control and try pressing it. Then click “Open log”, share HallJoy.log on Discord and tell us about any input lag and how consistently presses register.",
            model: "",
            severity: Severity::Review,
        });
    }
    notice(mask)
}

/// Prefer actionable firmware limitations when several devices are connected.
/// Strings are translation keys shared with the Windows resource catalog.
pub fn notice(mask: u64) -> Option<Notice> {
    if mask == 0 { return None; }
    if mask & INVENTORY_ONLY != 0 { return inventory_notice(mask); }
    let priority = [Mad68DualLimited, CorsairVanguard, KeyboardBusy, KeychronStock];
    let flag = priority.into_iter().find(|f| f & mask != 0).unwrap_or(mask);
    let severity = match flag {
        Mad68DualLimited => Severity::Limited,
        FamilyCandidate | NuPhy | CorsairVanguardPending | CorsairK70TklPending => Severity::Unverified,
        _ => Severity::Review,
    };
    let (title, model) = match flag {
        KeychronStock => ("{0}: low-quality firmware analog", "Keychron"),
        AttackShark => ("{0}: testing incomplete", "ATTACK SHARK"),
        Hero84 => ("{0}: hardware testing incomplete", "AULA HERO"),
        AulaWin68Standard => ("{0}: experimental analog", "AULA WIN 68 HE"),
        AulaRm => ("{0}: hardware testing incomplete", "AULA"),
        GravaStar => ("{0}: hardware testing incomplete", "GravaStar"),
        Ipi => ("{0}: hardware testing incomplete", "IPI / QBZ"),
        Mg75Pro => ("{0}: hardware testing incomplete", "Keyboard"),
        Redragon => ("{0}: hardware testing incomplete", "Redragon"),
        Slice75 => ("{0}: hardware testing incomplete", "Chilkey Slice75 HE"),
        RongYuan => ("{0}: hardware testing incomplete", "Akko / MonsGeek / EPOMAKER"),
        RongYuanStream => ("{0}: hardware testing incomplete", "Keyboard"),
        TartarusPro => ("{0}: hardware testing incomplete", "Tartarus Pro"),
        Neo65 => ("{0}: hardware testing incomplete", "Neo65 SONIC HE+"),
        SparkLinkV2 => ("{0}: hardware testing incomplete", "Keyboard"),
        SteelSeriesApex => ("{0}: hardware testing incomplete", "SteelSeries Apex Pro"),
        AtkHex80Family => ("{0}: hardware testing incomplete", "ATK"),
        MchoseFamily => ("{0}: hardware testing incomplete", "MCHOSE"),
        LogitechRapid => ("{0}: hardware testing incomplete", "Logitech G RAPID"),
        MelGeekMade68Air => ("{0}: hardware testing incomplete", "MelGeek MADE68 Air"),
        GenericProtocol => ("Keyboard not in the list: hardware testing incomplete", ""),
        CorsairVanguard => ("{0}: experimental analog", "CORSAIR VANGUARD PRO 96"),
        FuryCubeM30 => ("{0}: experimental analog", "FuryCube M30 HE"),
        MadlionsNano68Pro => ("{0}: experimental analog", "MADLIONS Nano 68 Pro"),
        FirePhoenixBkX68 => ("{0}: hardware testing incomplete", "Fire Phoenix BK-X68"),
        EpomakerHe80 => ("{0}: hardware testing incomplete", "EPOMAKER HE80"),
        EpomakerMagcore87 => ("{0}: hardware testing incomplete", "EPOMAKER Magcore 87"),
        DarkProjectGamma => ("{0}: hardware testing incomplete", "Dark Project ALU87B Gamma"),
        // Shared by the two calibrated A0 readers. The live keyboard
        // invitation is localized and deliberately independent of the model.
        CritHit => ("{0}: hardware testing incomplete", "Keyboard"),
        Mad68DualLimited => ("{0}: low-quality firmware analog", "MAD 68 V2 Dual"),
        NuPhy => ("{0}: compatibility review incomplete", "NuPhy"),
        BoomTrial => ("BOOM68-USB: status analog; hardware validation pending", ""),
        FamilyCandidate => ("Keyboard support is unverified", ""),
        KeyboardBusy => ("Keyboard HID interface is busy", ""),
        CorsairK70TklPending => ("{0}: analog not connected", "CORSAIR K70 PRO TKL"),
        CorsairVanguardPending => ("{0}: analog not connected", "CORSAIR VANGUARD PRO 96"),
        _ => ("Connected keyboards: support needs testing", ""),
    };
    let details = match flag {
        KeyboardBusy => "Another app may be interfering. Close keyboard configuration apps and browser configurator tabs, then try again. Keep software required for analog input running. If this continues, check the USB connection.",
        BoomTrial => "Status reports passed the initial check. Verify simultaneous keys and releases on this firmware.",
        KeychronStock => "Stock firmware reports one key at a time. Analog updates can slow down when several keys are held. Close Keychron Launcher while using HallJoy.",
        Mad68DualLimited => "This firmware has no suitable analog protocol. This is the best available method: shallow input is lost, small changes are delayed, and normal typing is blocked. Exit HallJoy to restore typing.",
        CorsairVanguard => "Stock firmware 2.8.171; 0.1 mm depth steps. Close CORSAIR WEB HUB and other keyboard apps. Do not recalibrate or change switches/settings while HallJoy is active; pause and resume afterwards. Typing latency and USB behavior still need hardware testing.",
        GenericProtocol => "This keyboard is not in HallJoy's list, but it uses a supported protocol, so analog input is enabled. Key positions come from the keyboard itself; range and behavior are not verified. Report it on Discord with HallJoy.log so the model can be added.",
        NuPhy => "The analog report mapping for this firmware is not verified. This model is not yet listed as supported. Report problems on Discord.",
        FamilyCandidate => "This USB identity is shared by several keyboard models. Exact model support is unverified. Join Discord to help identify and test it.",
        CorsairK70TklPending => "HallJoy found the keyboard. The analog check requires stock firmware 1.12.54 and ANSI, ISO or JIS. Open log and send HallJoy.log if it fails to connect.",
        CorsairVanguardPending => "HallJoy found the keyboard but has not validated its firmware, layout, calibration and live sensor data. Open log and send HallJoy.log. Only reviewed firmware 2.8.171 and ANSI/ISO/JIS layouts are admitted.",
        MadlionsNano68Pro => "Tested firmware image: stock v1.08. Close FGG HUB before using HallJoy. Pause HallJoy before changing keyboard settings.",
        FuryCubeM30 => "Requires the first keyboard profile and reviewed firmware 1.11. Pause HallJoy before changing keyboard settings.",
        AulaWin68Standard => "USB analog uses the factory key positions. Close the AULA web configurator before using HallJoy. This model still needs hardware testing.",
        _ => "Support is implemented; hardware testing is incomplete. Analog range or behavior may need adjustment. Report problems on Discord.",
    };
    Some(Notice { title, model, details, severity })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verified_layout::find;

    #[test]
    fn every_support_banner_has_a_translated_title_and_body() {
        use crate::language::{catalog_text, LANGUAGES};
        let individual = (0..56).map(|i| 1u64 << i);
        let inventory = (1..=255u64).map(|i| i << 56);
        for mask in individual.chain(inventory).chain([REVIEW_ONLY, GenericProtocol | FamilyCandidate]) {
            for active in [false, true] {
                let Some(notice) = display_notice(mask, active) else { continue };
                for key in [notice.title, notice.details] {
                    for index in 0..LANGUAGES.len() {
                        let text = catalog_text(index, key)
                            .unwrap_or_else(|| panic!("mask={mask:x} language={index} missing {key}"));
                        assert_eq!(text.contains("{0}"), key.contains("{0}"));
                    }
                }
            }
        }
    }

    #[test]
    fn mx82_confirmation_requires_the_matching_wired_board_and_layout() {
        use crate::rongyuan::{MX82_ANSI, MX82_ISO, MX82_USB};
        for (board, name, other) in [(2494, MX82_ANSI, MX82_ISO), (3098, MX82_ISO, MX82_ANSI)] {
            let proof = Proof::Stream(board);
            let preset = Some(name);
            assert_eq!(flags(22, MX82_USB, preset, proof), 0);
            assert_eq!(flags(22, MX82_USB, preset, Proof::Standard), RongYuanStream);
            assert_eq!(flags(22, MX82_USB, preset, Proof::Stream(2626)), RongYuanStream);
            assert_eq!(flags(22, MX82_USB, Some(other), proof), RongYuanStream);
            assert_eq!(flags(22, MX82_USB, None, proof), RongYuanStream);
            assert_eq!(flags(22, (0x3151, MX82_USB.1), preset, proof), RongYuanStream);
            assert_eq!(flags(22, (MX82_USB.0, 0x012e), preset, proof), RongYuanStream);
        }
    }

    #[test]
    fn akko_5075_tmr_confirmation_requires_the_wired_board_proof() {
        let preset = Some(crate::rongyuan::AKKO_TMR_PRESET);
        let id = (0x38ee, 1);
        assert_eq!(flags(22, id, preset, Proof::Stream(3800)), 0);
        assert_eq!(flags(22, id, preset, Proof::Standard), RongYuanStream);
        assert_eq!(flags(22, (0x3151, 0x5030), preset, Proof::Stream(3800)), RongYuanStream);
        for board in [3779, 3964, 4060] {
            let other = crate::rongyuan::wired_profile(board, id.0.into(), id.1.into()).unwrap();
            assert_eq!(flags(22, id, other.layout, Proof::Stream(board)), RongYuanStream);
        }
    }

    #[test]
    fn review_invitation_requires_live_travel_and_preserves_specific_warnings() {
        let mask = flags(22, (0x3151, 0x502d), Some(crate::rongyuan::TAC75_RY_PRESET), Proof::Stream(2782));
        assert_eq!(mask, RongYuanStream);
        let invite = display_notice(mask, true).unwrap();
        assert_eq!(invite.title, "Help test your keyboard");
        assert!(invite.severity == Severity::Review);
        assert!(display_notice(0, true).is_none());
        assert_eq!(display_notice(YOTEI_SELECTED_ONLY, false).unwrap().details,
            notice(YOTEI_SELECTED_ONLY).unwrap().details);
        assert_ne!(display_notice(mask, false).unwrap().title, invite.title);
        assert_eq!(display_notice(mask | Redragon, true).unwrap().title, invite.title);
        for special in [KeyboardBusy, KeychronStock, FamilyCandidate, Mad68DualLimited,
            CorsairVanguard, CorsairK70TklPending, CorsairVanguardPending, BoomTrial,
            NuPhy, GenericProtocol, FuryCubeM30, MadlionsNano68Pro, AulaWin68Standard] {
            for flags in [special, special | mask] {
                let current = display_notice(flags, true).unwrap();
                let original = notice(flags).unwrap();
                assert_eq!((current.title, current.details), (original.title, original.details));
            }
        }
        use crate::language::{LANGUAGES, translate};
        for i in 1..LANGUAGES.len() {
            assert_ne!(translate(i, invite.title), invite.title);
            assert_ne!(translate(i, invite.details), invite.details);
            let text = translate(i, invite.details);
            assert!(text.contains("Discord") && text.contains("HallJoy.log"));
            assert!(text.contains(translate(i, "Open log")));
        }
        assert_eq!(translate(3, invite.title), "Помогите проверить клавиатуру");
    }

    #[test]
    fn a_dismissed_invitation_cannot_hide_a_limited_device_or_error() {
        assert!(dismissible(0, false, false));
        assert!(dismissible(RongYuanStream | Hero84, true, false));
        for mask in [KeyboardBusy, FamilyCandidate, Mad68DualLimited, CorsairVanguard, NuPhy] {
            assert!(!dismissible(mask | Hero84, true, false));
        }
        assert!(!dismissible(0, false, true));
        assert!(notice(0).is_none());
        let dual = notice(RongYuanStream | Mad68DualLimited).unwrap();
        assert_eq!(dual.model, "MAD 68 V2 Dual");
        assert!(dual.severity == Severity::Limited);
        assert!(notice(KeychronStock).unwrap().severity == Severity::Review);
        for rule in RULES {
            assert!(!notice(rule.flag).unwrap().title.starts_with("Connected keyboards"));
        }
    }

    #[test]
    fn only_a_proved_board_or_a_confirmed_product_suppresses_its_notice() {
        let gamma = find("aula-rm6x21", "02040101");
        assert_eq!(flags(6, (0, 0), gamma, Proof::Standard), DarkProjectGamma);
        assert_eq!(flags(6, (0x1ca2, 0x0101), gamma, Proof::Standard), 0);
        let tk = crate::rongyuan::wired_profile(4226, 0x3151, 0x5030).unwrap().layout.unwrap();
        for pid in [0x5030, 0x5038] {
            let check = |board| flags(0, (0x3151, pid), Some(tk), Proof::Stream(board));
            assert_eq!(check(4226), 0);
            assert_eq!(check(3590), RongYuanStream);
        }
        let crithit = find("crithit-a0", "C-LAVA81-PRO-19F5-9054");
        assert_eq!(flags(41, (0x19f5, 0x9054), crithit, Proof::Standard), 0);
        assert_eq!(flags(41, (0x19f5, 0x9055), crithit, Proof::Standard), CritHit);
        assert_eq!(flags(25, (0x1038, 0x1610), Some("SteelSeries Apex Pro ANSI"), Proof::Standard), 0);
        assert_eq!(flags(38, (0x3434, 0xe30), None, Proof::Standard), 0);
        assert_eq!(flags(38, (0x3434, 0xe30), None, Proof::StockTravel), KeychronStock);
        assert_eq!(flags(4, (0x1ca6, 0x0528), None, Proof::Standard), SparkLinkV2);
        assert_eq!(flags(26, (0x28e9, 0x3265), None, Proof::Standard), Mad68DualLimited);
        assert_eq!(flags(41, (0x19f5, 0x6130), None, Proof::Standard), NuPhy);
        assert_eq!(flags(44, (0x19f5, 0x6130), None, Proof::Standard), 0);
    }
}

#[cfg(test)]
#[test]
fn exact_inventory_does_not_claim_a_shared_pid() {
    let lookup=|id,name:&str|excluded(id,||Some(name.to_owned()));
    for id in [(0x38a6,0x2729),(0x38a6,0x2742),(0x0c45,0xfefe)] {
        let dongle=id.0==0x0c45;
        let flag=lookup(id,if dongle{"aula f75 he dongle  "}else{"AULA F75 HE\n"});
        let info=notice(flag).unwrap();
        assert_eq!(info.model,"AULA F75 HE");
        assert!(info.severity==Severity::Limited);
        assert!(!dismissible(flag,false,false));
        assert_eq!(lookup(id,"unrelated receiver"),0);
    }
    assert_eq!(excluded((0x0c45,0x80a2),||unreachable!()),0);
    assert_eq!(notice(excluded((0x0b05,0x1c2f),||unreachable!())).unwrap().model,"ASUS ROG Falcata");
    assert!(notice(YOTEI_SELECTED_ONLY).unwrap().details.contains("selected sensor"));
}
