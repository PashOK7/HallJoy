//! Layout editor geometry only. Keep the report out of the undo history.
//! Based on the shaped Enter check contributed by d9911 in PR #24.
use super::Key;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Shape {
    rect: [i32; 4],
    notch: [i32; 2],
}

impl Shape {
    fn of(key: &Key) -> Self {
        Self {
            rect: key.rect,
            notch: key.notch,
        }
    }

    fn pieces(self) -> impl Iterator<Item = [i32; 4]> {
        let [x, y, w, h] = self.rect;
        let [cut, step] = self.notch;
        let split = cut > 0 && step > 0;
        let upper = [x, y, x + w, y + if split { step } else { h }];
        std::iter::once(upper).chain(split.then_some([x + cut, y + step, x + w, y + h]))
    }

    fn overlaps(self, other: Self) -> bool {
        self.pieces().any(|a| {
            other
                .pieces()
                .any(|b| a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3])
        })
    }
}

#[derive(Default)]
pub(crate) struct Conflicts {
    hero: bool,
    geometry: Vec<Shape>,
    order: Vec<usize>,
    involved: Vec<bool>,
    pub(crate) pairs: usize,
}

// One factory drawing has 30 existing 1–3 px overlaps. Exempt only its
// original rectangles, never apply a global tolerance to custom layouts.
pub(crate) const HERO_NAME: &str = "Aula HERO 99 HE ANSI";
fn rounded_factory_pair(a: Shape, b: Shape) -> bool {
    static HERO: std::sync::OnceLock<Vec<Shape>> = std::sync::OnceLock::new();
    let shapes = HERO.get_or_init(|| {
        super::builtins()
            .find(|item| item.name == HERO_NAME)
            .map(|item| {
                item.keys
                    .iter()
                    .map(|k| Shape {
                        rect: k.rect,
                        notch: k.notch,
                    })
                    .collect()
            })
            .unwrap_or_default()
    });
    a != b && shapes.contains(&a) && shapes.contains(&b)
}

impl Conflicts {
    pub(crate) fn update(&mut self, keys: &[Key], hero: bool) -> bool {
        if self.hero == hero && self.geometry.iter().copied().eq(keys.iter().map(Shape::of)) {
            return false;
        }
        self.hero = hero;
        self.geometry.clear();
        self.geometry.extend(keys.iter().map(Shape::of));
        self.involved.clear();
        self.involved.resize(keys.len(), false);
        self.pairs = 0;
        self.order.clear();
        self.order.extend(0..keys.len());
        self.order
            .sort_unstable_by_key(|&i| self.geometry[i].rect[0]);
        for (pos, &i) in self.order.iter().enumerate() {
            let a = self.geometry[i];
            for &j in &self.order[pos + 1..] {
                let b = self.geometry[j];
                if b.rect[0] >= a.rect[0] + a.rect[2] {
                    break;
                }
                if a.overlaps(b) && !(hero && rounded_factory_pair(a, b)) {
                    self.involved[i] = true;
                    self.involved[j] = true;
                    self.pairs += 1;
                }
            }
        }
        true
    }

    pub(crate) fn contains(&self, index: usize) -> bool {
        self.involved.get(index).copied().unwrap_or(false)
    }

    pub(crate) fn next(&self, selected: Option<usize>) -> Option<usize> {
        let start = selected
            .map_or(0, |i| i.saturating_add(1))
            .min(self.involved.len());
        (start..self.involved.len())
            .chain(0..start)
            .find(|&i| self.contains(i))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(x: i32, y: i32) -> Key {
        Key {
            label: String::new(),
            hid: 4,
            row: 0,
            packed_x: None,
            rect: [x, y, 42, 40],
            notch: [0; 2],
        }
    }

    #[test]
    fn iso_cutout_is_empty_and_one_pixel_in_a_custom_layout_counts() {
        let mut keys = [
            Key {
                rect: [100, 0, 70, 86],
                notch: [12, 40],
                ..key(0, 0)
            },
            key(70, 46),
            key(58, 0),
        ];
        let mut c = Conflicts::default();
        assert!(c.update(&keys, false));
        assert_eq!(c.pairs, 0);
        keys[1].label = "renamed".into();
        assert!(!c.update(&keys, false));
        keys[0].notch[0] -= 1;
        assert!(c.update(&keys, false));
        assert_eq!(c.pairs, 1);
        assert_eq!(
            (c.next(None), c.next(Some(0)), c.next(Some(1))),
            (Some(0), Some(1), Some(0))
        );
        keys[1].rect = [115, 10, 42, 65];
        c.update(&keys, false);
        assert_eq!(c.pairs, 1); // crosses both pieces of the same Enter
        c.update(&keys[..1], false);
        assert_eq!(c.next(None), None);
    }

    #[test]
    fn crowded_layout_counts_pairs_without_storing_a_quadratic_list() {
        let mut c = Conflicts::default();
        let keys = vec![key(0, 0); 512];
        c.update(&keys, false);
        assert_eq!(c.pairs, 512 * 511 / 2);
        assert!(!c.update(&keys, false));
        assert_eq!(c.next(Some(511)), Some(0));
    }

    #[test]
    fn stock_drawings_have_no_unexpected_overlaps() {
        for layout in crate::layouts::Catalog::stock() {
            let mut c = Conflicts::default();
            if layout.name == HERO_NAME {
                c.update(&layout.keys, false);
                assert_eq!(c.pairs, 30);
            }
            c.update(&layout.keys, layout.name == HERO_NAME);
            assert_eq!(c.pairs, 0, "{}", layout.name);
        }
    }
}
