//! Screen-space placement shared by the Windows and Linux window adapters.
//! Saved dimensions are physical pixels at the saved DPI. Desktop coordinates
//! can be negative and must not be scaled about the primary monitor's origin.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub const DEFAULT: Rect = Rect {
    x: 0,
    y: 0,
    w: 821,
    h: 832,
};

pub fn scale(value: i32, from: i32, to: i32) -> i32 {
    if !(48..=768).contains(&from) || !(48..=768).contains(&to) {
        return value;
    }
    let from = i64::from(from);
    ((i64::from(value) * i64::from(to) + from / 2) / from).clamp(1, 10000) as i32
}
fn overlap(a: i32, w: i32, b: i32, v: i32) -> i64 {
    let (a, b) = (i64::from(a), i64::from(b));
    (a + i64::from(w)).min(b + i64::from(v)) - a.max(b)
}
impl Rect {
    pub fn fit(mut self, areas: &[Self]) -> Self {
        let mut best = None;
        for &area in areas {
            if area.w <= 0 || area.h <= 0 {
                continue;
            }
            let dx = overlap(self.x, self.w, area.x, area.w);
            let dy = overlap(self.y, self.h, area.y, area.h);
            let score = (dx.max(0) * dy.max(0), dx.min(0) + dy.min(0));
            if best.is_none_or(|(last, _)| score > last) {
                best = Some((score, area));
            }
        }
        if let Some((_, area)) = best {
            self.w = self.w.clamp(1, area.w);
            self.h = self.h.clamp(1, area.h);
            self.x = self.x.clamp(area.x, area.x.saturating_add(area.w - self.w));
            self.y = self.y.clamp(area.y, area.y.saturating_add(area.h - self.h));
        }
        self
    }
    pub fn intersection(self, b: Self) -> Option<Self> {
        let w = overlap(self.x, self.w, b.x, b.w);
        let h = overlap(self.y, self.h, b.y, b.h);
        (w > 0 && h > 0).then_some(Self {
            x: self.x.max(b.x),
            y: self.y.max(b.y),
            w: w as i32,
            h: h as i32,
        })
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_window_fit_v1(r: Rect, areas: *const Rect, n: usize) -> Rect {
    if areas.is_null() || n == 0 {
        return r;
    }
    // Host keeps the immutable array of enumerated work areas live for this call.
    r.fit(unsafe { std::slice::from_raw_parts(areas, n) })
}
#[unsafe(no_mangle)]
extern "C" fn halljoy_window_scale_v1(v: i32, from: i32, to: i32) -> i32 {
    scale(v, from, to)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn left_monitor_removed_and_taskbar_changed() {
        let left = Rect {
            x: -2560,
            y: -100,
            w: 2560,
            h: 1440,
        };
        let primary = Rect {
            x: 0,
            y: 48,
            w: 1920,
            h: 1032,
        };
        let r = Rect {
            x: -600,
            y: 0,
            w: 920,
            h: 800,
        };
        assert_eq!(r.fit(&[primary, left]), Rect { x: -920, ..r });
        assert_eq!(r.fit(&[primary]), Rect { x: 0, y: 48, ..r });
        assert_eq!(
            Rect {
                x: i32::MAX,
                y: i32::MIN,
                w: 9000,
                h: 9000
            }
            .fit(&[left, primary]),
            primary
        );
        assert_eq!(r.fit(&[Rect::default()]), r);
        assert_eq!(primary.intersection(left), None);
    }
    #[test]
    fn move_to_hidpi_and_back_preserves_origin() {
        let work = Rect {
            x: 1920,
            y: 0,
            w: 3840,
            h: 2100,
        };
        for dpi in [96, 120, 144, 168, 192, 240, 288] {
            let w = scale(820, 96, dpi);
            let rect = Rect {
                x: 2010,
                y: 100,
                w,
                h: scale(640, 96, dpi),
            };
            assert_eq!(rect.fit(&[work]), rect);
            assert_eq!(scale(w, dpi, 96), 820);
        }
        assert_eq!(scale(96, 0, 144), 96);
        assert_eq!(scale(i32::MAX, 48, 768), 10000);
    }
}
