//! Keyboard editor geometry in logical layout pixels. Hosts convert the
//! pointer to model coordinates and publish a single history entry per drag.
pub const EXACT: u32 = 1;
pub const GRID: u32 = 2;
pub const BYPASS: u32 = 4;
pub const PITCH: i32 = 46;
pub const MAX_POSITION: i32 = 4000;
/// Physical switches and media buttons can be narrower than normal keycaps.
/// Preserve their geometry when moving or saving a preset. Keep the existing
/// interactive minimum for conventional keys.
pub const COMPACT_MIN: i32 = 8;
pub fn resize_minimum(size:i32)->i32{
    // Accept existing narrow parts without letting a resize collapse them.
    size.clamp(COMPACT_MIN, 18)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(C)]
pub struct Geometry {
    pub rect: [i32; 4],
    pub row: i32,
    pub notch: [i32; 2],
}

#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Guide {
    pub axis: usize,
    pub coord: i32,
}

impl Geometry {
    fn valid(self) -> bool {
        (0..=20).contains(&self.row) && (0..2).all(|a| {
            (0..=MAX_POSITION).contains(&self.rect[a])
                && (COMPACT_MIN..=600).contains(&self.rect[a+2])
                && (0..self.rect[a+2]).contains(&self.notch[a])
        })
    }

    pub fn nudge(mut self, drow: i32, dx: i32, dw: i32, precise: bool) -> Self {
        if !self.valid() { return self; }
        self.rect[0] = self.rect[0].saturating_add(dx).clamp(0, MAX_POSITION);
        self.rect[2] = self.rect[2].saturating_add(dw).clamp((self.notch[0]+1).max(resize_minimum(self.rect[2])), 600);
        let dy = if precise { drow } else {
            let from = self.row;
            self.row = self.row.saturating_add(drow).clamp(0, 20);
            (self.row - from) * PITCH
        };
        self.rect[1] = self.rect[1].saturating_add(dy).clamp(0, MAX_POSITION);
        self
    }

    /// target is the desired top-left corner for movement. On resize it
    /// contains the absolute coordinate of each moving edge.
    pub fn drag(mut self, target: [i32; 2], edges: u32, flags: u32, scale: f32, guides: &[Guide]) -> Self {
        if !self.valid() || !scale.is_finite() || scale <= 0. || edges > 15 {
            return self;
        }
        let precise = flags & EXACT != 0;
        let bypass = flags & BYPASS != 0;
        for (a, &value) in target.iter().enumerate() {
            let side = (edges >> (2*a)) & 3;
            if edges != 0 && (side == 0 || side == 3 || a == 1 && side == 1 && !precise) {
                continue;
            }
            let size = self.rect[a+2];
            let start = self.rect[a];
            let far = start + size;
            let rows = a == 1 && !precise && edges == 0;
            let offset = if rows { start - self.row * PITCH } else { 0 };
            let mut x = value.clamp(-8192, 8192);
            if rows {
                self.row = (((x - offset) as f32 / PITCH as f32).round() as i32).clamp(0,20);
                x = offset + self.row * PITCH;
            } else if flags & GRID != 0 && !bypass {
                x = (x as f32 / 8.).round() as i32 * 8;
            }
            if edges == 0 { x = x.clamp(0, MAX_POSITION); }
            if !bypass {
                let unsnapped = x;
                let mut best = (6. / scale).min(8.);
                let width = if edges == 0 { size } else { 0 };
                let limit = if edges == 0 { MAX_POSITION } else { MAX_POSITION + 600 };
                for g in guides.iter().filter(|g| g.axis == a) {
                    for (i, anchor) in [0, width, width / 2].into_iter().enumerate() {
                        if i == 2 && width % 2 != 0 { continue; }
                        let candidate = g.coord.saturating_sub(anchor);
                        if !(0..=limit).contains(&candidate) { continue; }
                        if rows && (!(0..=20*PITCH).contains(&(candidate - offset))
                            || (candidate - offset) % PITCH != 0) { continue; }
                        let distance = (candidate - unsnapped).abs() as f32;
                        if distance <= best {
                            best = distance;
                            x = candidate;
                            if rows { self.row = (candidate - offset) / PITCH; }
                        }
                    }
                }
            }
            let minimum = (self.notch[a] + 1).max(resize_minimum(size));
            match side {
                1 => {
                    let pos = x.clamp((far - 600).max(0), (far - minimum).min(MAX_POSITION));
                    self.rect[a] = pos;
                    self.rect[a+2] = far - pos;
                }
                2 => self.rect[a+2] = (x - start).clamp(minimum, 600),
                _ => self.rect[a] = x,
            }
        }
        self
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_editor_nudge_v1(
    key: Geometry, rows: i32, dx: i32, dw: i32, exact: u8,
) -> Geometry {
    key.nudge(rows, dx, dw, exact != 0)
}

/// # Safety
/// The host supplies count readable Guide entries, or null with count zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_editor_drag_v1(
    key: Geometry, x: i32, y: i32, edges: u32, flags: u32,
    scale: f32, guides: *const Guide, count: usize,
) -> Geometry {
    if count > 64 || (count != 0 && guides.is_null()) { return key; }
    let guides = if count == 0 { &[][..] } else {
        // SAFETY: the adapter supplies a bounded array for this call.
        unsafe { std::slice::from_raw_parts(guides, count) }
    };
    key.drag([x, y], edges, flags, scale, guides)
}

#[cfg(test)]
mod tests {
    use super::*;
    const KEY: Geometry = Geometry { rect: [46, 49, 54, 86], row: 1, notch: [20, 32] };

    #[test]
    fn exact_rows_offsets_odd_widths_and_guide_ties() {
        let guides = [Guide { axis: 0, coord: 100 }, Guide { axis: 0, coord: 104 },
                      Guide { axis: 1, coord: 96 }];
        let snap = KEY.drag([102, 95], 0, 0, 1., &guides);
        assert_eq!(snap.rect, [104, 95, 54, 86]);
        assert_eq!(snap.row, 2);
        let exact = KEY.drag([102, 95], 0, EXACT, 1., &guides);
        assert_eq!(exact.rect, [104, 96, 54, 86]);
        assert_eq!(exact.row, 1);
        assert_eq!(KEY.drag([102, 95], 0, BYPASS|GRID, 1., &guides).rect, [102, 95, 54, 86]);
        let odd = KEY.nudge(0, 0, 1, false);
        assert_eq!(odd.drag([73, 0], 0, 0, 1., &guides).rect[0], 73);
        assert_eq!(KEY.nudge(1, 4, -4, false).rect, [50, 95, 50, 86]);
        assert_eq!(KEY.nudge(-1, -4, 4, true).rect, [42, 48, 58, 86]);
        assert_eq!(KEY.nudge(0, 0, -99, true).rect[2], 21);
    }

    #[test]
    fn resizing_respects_notch_and_preserves_fixed_edges() {
        for x in [0, 46, MAX_POSITION] {
            for y in [0, 49, MAX_POSITION] {
                let key = Geometry { rect: [x,y,54,86], ..KEY };
                for edges in [1,2,4,5,6,8,9,10] {
                    for d in [i32::MIN, -600, -1, 0, 1, 600, i32::MAX] {
                        let sized = key.drag([d, d], edges, EXACT, 1., &[]);
                        assert!(sized.valid());
                        if edges & 1 != 0 { assert_eq!(sized.rect[0]+sized.rect[2], x+54); }
                        if edges & 4 != 0 { assert_eq!(sized.rect[1]+sized.rect[3], y+86); }
                    }
                }
                assert_eq!(key.drag([0, 1], 4, 0, 1., &[]), key);
            }
        }
        let spaced = Geometry { rect: [5100, 0, 54, 86], ..KEY };
        assert_eq!(spaced.drag([4500, 0], 1, 0, 1., &[]), spaced);
        assert_eq!(unsafe { halljoy_editor_drag_v1(KEY, 0, 0, 0, 0, 1., std::ptr::null(), 1) }, KEY);
    }
}

#[test]
fn compact_switch_movement_preserves_factory_width(){
    for [w,h] in [[11,34],[26,17]] {
        let g=Geometry{rect:[4,49,w,h],row:1,notch:[0,0]};
        assert_eq!(g.nudge(1,2,0,false).rect,[6,95,w,h]);
        assert_eq!(g.drag([15,10],0,EXACT|BYPASS,1.,&[]).rect,[15,10,w,h]);
    }
    for initial in COMPACT_MIN..=40 {
        let g = Geometry { rect: [4,49,initial,40], row: 1, notch: [0,0] };
        assert_eq!(g.nudge(0,0,-100,true).rect[2], initial.min(18));
        assert_eq!(g.nudge(0,0,1,true).rect[2], initial + 1);
    }
    assert_eq!(resize_minimum(40),18);
}
