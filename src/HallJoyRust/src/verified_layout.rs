//! Select geometry only after the protocol has proved the keyboard identity.
//! Callers stage the result until the first complete analog frame.
type Identity = ((&'static str, &'static str), &'static str);

const ENTRIES: &[Identity] = &include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/verified_layouts.rs"));

pub fn find(protocol: &str, product: &str) -> Option<&'static str> {
    if (protocol, product) == ("nuphy-a0", "BLOODY-MS98-PLUS-1956-BA49") {
        return Some(crate::nuphy::bloody::PRESET);
    }
    if (protocol, product) == ("hex80", "ATK-RS8AIR") {
        return Some(crate::vendor_hid::RS8_ANSI);
    }
    if (protocol, product) == ("rongyuan-stream", "RY1B-2463") {
        return Some("MonsGeek FUN60 Pro ANSI");
    }
    if (protocol, product) == ("rongyuan-stream", "RY1B-2494") {
        return Some(crate::rongyuan::MX82_ANSI);
    }
    if (protocol, product) == ("rongyuan-stream", "RY1B-3098") {
        return Some(crate::rongyuan::MX82_ISO);
    }
    if (protocol, product) == ("rongyuan-stream", "RY1B-2782") {
        return Some(crate::rongyuan::TAC75_RY_PRESET);
    }
    if (protocol, product) == ("rongyuan-stream", "RY1B-3800") {
        return Some(crate::rongyuan::AKKO_TMR_PRESET);
    }
    if protocol == "aula-w669" {
        if let Some(layout) = crate::w669::fizz::preset(product) {
            return Some(layout);
        }
    }
    if (protocol, product) == ("aula-w669", crate::w669::dharma::PRODUCT) {
        return Some(crate::w669::dharma::PRESET);
    }
    if protocol == "logitech-rapid" {
        use crate::vendor_hid::logitech_rapid::g512x;
        match product {
            "G512X75-046D-C35F-ANSI" => return Some(g512x::ANSI),
            "G512X75-046D-C35F-ISO" => return Some(g512x::ISO),
            _ => {}
        }
    }
    let index = ENTRIES.binary_search_by(|entry| entry.0.cmp(&(protocol, product))).ok()?;
    Some(ENTRIES[index].1)
}

pub fn presets() -> impl Iterator<Item = &'static str> {
    ENTRIES.iter().map(|entry| entry.1).chain([
        crate::nuphy::bloody::PRESET, crate::rongyuan::MX82_ANSI, crate::rongyuan::MX82_ISO,
        crate::rongyuan::TAC75_RY_PRESET, crate::vendor_hid::RS8_ANSI, crate::rongyuan::AKKO_TMR_PRESET, crate::w669::dharma::PRESET, crate::w669::fizz::ISO, crate::w669::fizz::ABNT2,
        crate::vendor_hid::logitech_rapid::g512x::ANSI, crate::vendor_hid::logitech_rapid::g512x::ISO,
    ])
}

// A family may have many keyboards on the same vendor interface. Require an
// unambiguous exact suffix within its already verified family.
fn unique_suffix(family: &str, suffix: &str) -> Option<&'static str> {
    let mut matches = ENTRIES.iter().filter(|((route, key), _)| {
        route.starts_with(family) && key.ends_with(suffix)
    });
    let first = matches.next()?.1;
    matches.all(|entry| entry.1 == first).then_some(first)
}

pub fn mhub((vid, pid): (u16, u16)) -> Option<&'static str> {
    if (vid,pid)==crate::vendor_hid::fury_m30::USB {return find("furycube-m30","M30HE-19F5-FB28");}
    if (vid,pid)==crate::vendor_hid::mhub::NANO68_USB {return find("madlions-nano68","NANO68PRO-373B-106D");}
    if (vid, pid) == crate::vendor_hid::mhub::GT75_USB {
        return find("mchose-gt75", "GT75-3837-302D-ANSI");
    }
    unique_suffix("mchose-", &format!("-{vid:04X}-{pid:04X}"))
}

pub fn corsair(id: (u16, u16), region: u32) -> Option<&'static str> {
    let (protocol, model) = match id {
        crate::vendor_hid::k70::USB => ("corsair-k70-tkl", "K70PROTKL-1B1C-2B14"),
        crate::vendor_hid::vanguard::USB => ("corsair_vanguard", "VANGUARDPRO96-1B1C-2B0E"),
        _ => return None,
    };
    let suffix = match region {
        1 => "ANSI",
        2 => "ISO",
        4 => "JIS",
        _ => return None,
    };
    find(protocol, &format!("{model}-{suffix}"))
}

pub fn snapshot(board: u32) -> Option<&'static str> {
    // The Windows snapshot backend uses Common68_K80X68 for both FUN68 revisions.
    if board == 3091 {
        return find("rongyuan-stream", "RY1B-2811");
    }
    unique_suffix("rongyuan-snapshot", &format!("-{board}"))
}

pub fn shark(board: u32) -> Option<&'static str> {
    // The older Pro IDs are in attackshark_pro_layout_identity.h.
    match board {
        2308 | 2938 => Some("ATTACK SHARK X65 Pro HE ANSI"),
        2370 | 2901 => Some("ATTACK SHARK X68 Pro HE ANSI"),
        2356 | 2935 => Some("ATTACK SHARK X82 Pro HE ANSI"),
        _ => find("attackshark-ry5088", &board.to_string()),
    }
}

/// A single factory HID cannot represent independent switches once the
/// transport has combined their depths. Leave those matrices in slot order
/// in the protocol, which can still publish the correct logical assignments.
pub fn representable(pairs: &[(u16, u16)]) -> bool {
    if pairs.is_empty() || pairs.len() > crate::KEY_COUNT {
        return false;
    }
    let mut seen = [u16::MAX; crate::KEY_COUNT];
    for &(factory, assigned) in pairs {
        let Some(target) = seen.get_mut(usize::from(factory)) else { return false };
        if factory == 0 || usize::from(assigned) >= crate::KEY_COUNT
            || (*target != u16::MAX && *target != assigned)
        {
            return false;
        }
        *target = assigned;
    }
    true
}

// The O3C is the one layout with physical bind IDs independent of the
// printed usages. A self-pair means configuration unknown. Zero means the
// device explicitly reports an unassigned switch. Neither is a digital alias.
pub const O3C_FACTORY: [u16; 3] = [0x1d, 0x1b, 0x06];
pub const O3C_SWITCHES: [u16; 3] = [0x470, 0x471, 0x472];
pub fn o3c_labels(map: &[(u16, u16)]) -> Option<[u16; 3]> {
    if map.len() != 3 || !map.iter().zip(O3C_SWITCHES).all(|(&(source, target), key)| {
        source == key && (target == key || target == 0 || (4..=231).contains(&target))
    }) { return None; }
    Some([map[0].1, map[1].1, map[2].1])
}

/// Swaps read the original frame, multiple sources take the deepest travel.
/// Keys omitted by a partial map retain the same identity as the preview.
pub fn remap_depths(raw: &crate::Depths, assignments: &[(u16, u16)]) -> crate::Depths {
    let mut result = *raw;
    if let Some(labels) = o3c_labels(assignments) {
        for key in O3C_FACTORY { result[key as usize] = 0.0; }
        for ((key, factory), label) in O3C_SWITCHES.into_iter().zip(O3C_FACTORY).zip(labels) {
            let value = raw[factory as usize];
            result[key as usize] = value;
            let usage = if label == key { factory } else { label };
            if usage != 0 {
                let target = &mut result[usage as usize];
                *target = target.max(value);
            }
        }
        return result;
    }
    for &(factory, _) in assignments {
        if let Some(depth) = result.get_mut(usize::from(factory)) {
            *depth = 0.0;
        }
    }
    for &(factory, assigned) in assignments {
        if assigned != 0 && let Some(src) = raw.get(usize::from(factory))
            && let Some(dst) = result.get_mut(usize::from(assigned))
        {
            *dst = dst.max(*src);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_are_atomic_preserve_unlisted_keys_and_never_split_one_source() {
        for invalid in [&[][..], &[(0, 7)], &[(4, 7), (4, 8)], &[(4, u16::MAX)], &[(u16::MAX, 4)]] {
            assert!(!representable(invalid));
        }
        let pairs = [(4, 7), (7, 4), (8, 7), (9, 0), (9, 0), (10, 11)];
        assert!(representable(&pairs));
        let mut frame = [0.0; crate::KEY_COUNT];
        frame[4] = 0.711_217;
        frame[7..=12].copy_from_slice(&[0.4, 0.5, 1.0, 0.8, 0.9, 0.999_91]);
        let result = remap_depths(&frame, &pairs);
        assert_eq!(result[4], 0.4);
        assert_eq!(&result[7..=12], &[0.711_217, 0.0, 0.0, 0.0, 0.9, 0.999_91]);
        frame[4] = 0.0;
        assert_eq!(remap_depths(&frame, &pairs)[7], 0.5);
    }

    #[test]
    fn exact_family_and_regional_identity_only() {
        for &((route, key), expected) in ENTRIES {
            assert_eq!(find(route, key), Some(expected));
        }
        assert_eq!(find("aula-w669", "7295BRHEXYXK552JCARGB"), Some("Redragon K552-M ABNT2"));
        assert_eq!(find("aula-w669", "7295USHEXYXJCARGB"), Some("Redragon K552-M ANSI"));
        assert_eq!(find("aula-w669", "7295"), None);
        assert_eq!(find("aula-w669", "RY1B-2811"), None);
        assert_eq!(shark(2308), Some("ATTACK SHARK X65 Pro HE ANSI"));
        assert_eq!(snapshot(3091), Some("MonsGeek FUN68 HE ANSI"));
        assert_eq!(snapshot(3163), Some("Akko MOD68 HE ANSI"));
        assert_eq!(snapshot(0), None);
        assert_eq!(shark(3163), None);
        assert!(mhub((0x3837, 0x3007)).is_some());
        assert_eq!(mhub((0xffff, 0x3007)), None);
    }
}
