//! Pure comparisons of key geometry and key sets. They only report facts for
//! the editor and the picker and never change a layout or a binding.
use super::Key;

/// Neighbours may share this many layout pixels. The vendor drawing behind the
/// built-in Aula HERO 99 HE preset has such rounded positions.
const ROUNDING_PX: i32 = 3;

/// Filled area as up to two rectangles `[left, top, right, bottom]`.
/// A notched key has a full upper arm and a lower arm that starts at the notch.
pub(crate) fn pieces(key: &Key) -> impl Iterator<Item = [i32; 4]> {
    let [x, y, w, h] = key.rect;
    let [cut, step] = key.notch;
    let (right, bottom) = (x + w, y + h);
    let notched = cut > 0;
    let upper = [x, y, right, if notched { y + step } else { bottom }];
    std::iter::once(upper).chain(notched.then_some([x + cut, y + step, right, bottom]))
}

fn overlap(a: &Key, b: &Key) -> bool {
    pieces(a).any(|p| pieces(b).any(|q| {
        (0..2).all(|axis| p[axis + 2].min(q[axis + 2]) - p[axis].max(q[axis]) > ROUNDING_PX)
    }))
}

/// Index pairs of keys whose filled areas cover each other. Touching is allowed.
pub(crate) fn overlaps(keys: &[Key]) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    for (i, key) in keys.iter().enumerate() {
        pairs.extend(keys[i + 1..].iter().enumerate()
            .filter(|(_, other)| overlap(key, other)).map(|(j, _)| (i, i + 1 + j)));
    }
    pairs
}

/// Keys of `keys` whose HID does not exist in `other`. Compares codes rather
/// than labels, so a renamed key is not a difference.
pub(crate) fn only_in<'a>(keys: &'a [Key], other: &'a [Key]) -> impl Iterator<Item = &'a Key> {
    keys.iter().filter(|key| key.hid != 0 && !other.iter().any(|k| k.hid == key.hid))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(hid: u16, rect: [i32; 4], notch: [i32; 2]) -> Key {
        Key { label: hid.to_string(), hid, row: 0, packed_x: None, rect, notch }
    }

    #[test]
    fn iso_enter_reports_only_a_key_that_enters_its_filled_area() {
        // Enter 70x86 with a 12 px notch below 40 px. The key left of the
        // lower arm may use the notch, but not the arm itself.
        let enter = key(40, [100, 0, 70, 86], [12, 40]);
        let hash = |x| key(50, [x, 46, 42, 40], [0, 0]);
        assert!(overlaps(&[enter.clone(), hash(70)]).is_empty());
        assert_eq!(overlaps(&[enter.clone(), hash(80)]), [(0, 1)]);
        let above = key(48, [58, 0, 42, 40], [0, 0]);
        assert!(overlaps(&[above, enter]).is_empty());
    }

    #[test]
    fn rounding_and_touching_are_not_conflicts() {
        let row = |x| key(4, [x, 0, 42, 41], [0, 0]);
        assert!(overlaps(&[row(0), row(42)]).is_empty());
        assert!(overlaps(&[row(0), row(39)]).is_empty());
        assert_eq!(overlaps(&[row(0), row(38)]), [(0, 1)]);
    }

    #[test]
    fn differences_follow_codes_and_ignore_labels_and_unassigned_keys() {
        let ansi = [key(49, [0; 4], [0; 2]), key(29, [0; 4], [0; 2])];
        let mut iso = [key(50, [0; 4], [0; 2]), key(29, [0; 4], [0; 2]), key(0, [0; 4], [0; 2])];
        iso[1].label = "Renamed".into();
        let ids = |a: &[Key], b: &[Key]| only_in(a, b).map(|k| k.hid).collect::<Vec<_>>();
        assert_eq!(ids(&iso, &ansi), [50]);
        assert_eq!(ids(&ansi, &iso), [49]);
    }

    #[test]
    fn built_in_presets_have_no_overlapping_keys() {
        for layout in crate::layouts::Catalog::stock() {
            assert_eq!(overlaps(&layout.keys), [], "{}", layout.name);
        }
    }
}
