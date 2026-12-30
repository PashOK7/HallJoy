//! Corrections to the frozen migration data, applied only when copying factory
//! keys into a layout. Never reflow a user's file or a live remapped layout.
use super::{BuiltinKey, Key};

pub(super) fn keys(name: &str, source: &[BuiltinKey]) -> Vec<Key> {
    let mut keys: Vec<_> = source.iter().map(Key::from).collect();
    // Absolute left edge, top, right edge, bottom, stem left, shoulder bottom.
    // These are preset coordinates, not a rule that every ISO has one pitch.
    let [x, y, right, bottom, stem, shoulder] = match name {
        "DrunkDeer A75 ISO" => [595, 97, 654, 184, 609, 139],
        "DrunkDeer G75 JIS" => [592, 89, 655, 176, 606, 131],
        "Redragon Otiim Magnetic K729RGB-M ABNT2" => [620, 96, 687, 184, 638, 138],
        "MCHOSE Ace 60 Pro Nordic ISO" => [620, 46, 684, 134, 636, 88],
        "Royal Kludge RK68 HE ISO" => [567, 45, 629, 123, 580, 82],
        "SteelSeries Apex Pro TKL Gen 3 ISO" | "SteelSeries Apex Pro TKL Gen 3 JIS" => {
            [621, 102, 687, 192, 633, 145]
        }
        "Corsair VANGUARD PRO 96 ISO" | "Corsair VANGUARD PRO 96 JIS" => {
            [594, 98, 658, 184, 605, 140]
        }
        // The vendor diagrams compress the stagger to 6 units (zero on
        // Skyfall 65). Keep letter widths and pitch, adjust the two modifiers.
        "HATOR Skyfall 65 MAG Ultima 8K Wireless ISO" => {
            stagger(&mut keys, -16, -5);
            [560, 42, 620, 122, 571, 80]
        }
        "HATOR Skyfall 80 MAG Ultima 8K Wireless ISO" => {
            stagger(&mut keys, -3, 3);
            [621, 111, 692, 199, 633, 153]
        }
        "EPOMAKER HE68 Lite ISO" => {
            stagger(&mut keys, -3, 3);
            [621, 46, 690, 132, 633, 86]
        }
        super::G84_JIS => {
            stagger(&mut keys, -3, 3);
            [621, 101, 684, 187, 633, 141]
        }
        "GamaKay TK75 TMR ISO" => {
            stagger(&mut keys, -3, 3);
            [622, 112, 691, 198, 634, 152]
        }
        "Akko 5075 V5 HE ISO" => {
            stagger(&mut keys, -3, 3);
            [621, 112, 692, 198, 633, 152]
        }
        _ => return keys,
    };
    if let Some(enter) = keys.iter_mut().find(|k| k.hid == 40) {
        enter.rect = [x, y, right - x, bottom - y];
        enter.notch = [stem - x, shoulder - y];
    }
    keys
}

fn stagger(keys: &mut [Key], tab: i32, caps: i32) {
    for k in keys {
        match k.hid {
            43 => k.rect[2] += tab,
            57 => k.rect[2] += caps,
            // Physical Q..] and A..# positions before any remap.
            20 | 26 | 8 | 21 | 23 | 28 | 24 | 12 | 18 | 19 | 47 | 48 => k.rect[0] += tab,
            4 | 22 | 7 | 9 | 10 | 11 | 13 | 14 | 15 | 51 | 52 | 50 => k.rect[0] += caps,
            _ => {}
        }
    }
}

// Build-time catalog export only. A nonstandard physical layout must be
// investigated before adding a documented, model-specific exception.
#[cfg(not(target_os = "android"))]
pub(super) fn check(name: &str, keys: &[Key]) -> std::io::Result<()> {
    let error = |why: &str| super::invalid(format!("{name}: Enter geometry: {why}"));
    let regional = name
        .split_whitespace()
        .any(|s| matches!(s, "ISO" | "JIS" | "ABNT2") || s.starts_with("ISO-"));
    let mut enters = keys.iter().filter(|k| k.hid == 40);
    let Some(enter) = enters.next() else {
        return if regional {
            Err(error("missing main Enter"))
        } else {
            Ok(())
        };
    };
    if enters.next().is_some() {
        return Err(error("duplicate main Enter"));
    }
    let [x, y, width, height] = enter.rect;
    let [cut, step] = enter.notch;
    let tall = keys
        .iter()
        .find(|k| k.hid == 4)
        .is_some_and(|k| height * 2 > k.rect[3] * 3);
    if !regional && !tall && enter.notch == [0, 0] {
        return Ok(());
    }
    if !(1..width).contains(&cut) || !(1..height).contains(&step) {
        return Err(error("missing or invalid shoulder"));
    }
    // Use the nearest physical row ends, independent of language and labels.
    let left = |at: i32| {
        keys.iter()
            .filter(|k| {
                let [kx, ky, _, kh] = k.rect;
                kx < x && ky <= at && at < ky + kh
            })
            .max_by_key(|k| k.rect[0] + k.rect[2])
            .map(|k| k.rect)
    };
    let [ux, uy, uw, uh] = left(y + height / 4).ok_or_else(|| error("missing upper neighbour"))?;
    let [lx, ly, lw, lh] =
        left(y + 3 * height / 4).ok_or_else(|| error("missing lower neighbour"))?;
    if y != uy || y + step != uy + uh || y + height != ly + lh {
        return Err(error(&format!(
            "top/shoulder/bottom {:?}, expected {:?}",
            [y, y + step, y + height],
            [uy, uy + uh, ly + lh]
        )));
    }
    if ly <= y + step || x <= ux + uw || x + cut <= lx + lw {
        return Err(error("no clearance from adjacent keys"));
    }
    Ok(())
}

#[cfg(all(test, not(target_os = "android")))]
mod tests {
    use super::*;
    #[test]
    fn shoulder_stops_at_upper_row_even_with_one_unit_of_drift() {
        let mut layout = super::super::Catalog::stock()
            .find(|l| l.name == super::super::TK75_HE_V2_UK)
            .unwrap();
        let i = layout.keys.iter().position(|k| k.hid == 40).unwrap();
        let original = layout.keys[i].clone();
        assert!(check(&layout.name, &layout.keys).is_ok());
        for notch in [[0, 0], [12, 41], [12, 43], [12, 48], [6, 42]] {
            layout.keys[i].notch = notch;
            assert!(check(&layout.name, &layout.keys).is_err(), "{notch:?}");
        }
        for field in [1, 3] {
            layout.keys[i] = original.clone();
            layout.keys[i].rect[field] += 1;
            assert!(check(&layout.name, &layout.keys).is_err());
        }
    }
}
