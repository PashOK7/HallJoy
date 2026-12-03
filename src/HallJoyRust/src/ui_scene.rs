use std::ops::Range;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
#[repr(C)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub fn width(self) -> i32 {
        (self.right - self.left).max(0)
    }
    pub fn height(self) -> i32 {
        (self.bottom - self.top).max(0)
    }

    pub fn intersect(self, other: Self) -> Self {
        Self::new(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        )
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

pub const OPTIONS: usize = 28;
pub const BASE_ROW: i32 = 44;

pub fn scale(dpi: u32, px: i32) -> i32 {
    ((px as i64 * dpi.clamp(48, 768) as i64 + 48) / 96) as i32
}

pub struct Layout {
    pub client: Rect,
    pub keyboard: Rect,
    pub viewport: Rect,
    pub track: Rect,
    pub row: i32,
}

impl Layout {
    pub fn new(width: i32, height: i32, dpi: u32) -> Self {
        let s = |px| scale(dpi, px);
        let width = width.max(0);
        let height = height.max(0);
        let side = s(16).min(width / 3);
        let top = s(52).min(height);
        let bottom = (top + ((height - top) / 2).min(s(174))).min(height);
        let view_top = (bottom + s(42)).min(height);
        let view_bottom = (height - side).max(view_top);
        Self {
            client: Rect::new(0, 0, width, height),
            keyboard: Rect::new(side, top, width - side, bottom),
            viewport: Rect::new(
                side,
                view_top,
                (width - side - s(12)).max(side),
                view_bottom,
            ),
            track: Rect::new(
                (width - side - s(8)).max(side),
                view_top,
                width - side,
                view_bottom,
            ),
            row: s(BASE_ROW),
        }
    }

    pub fn max_scroll(&self) -> i32 {
        (self.row * OPTIONS as i32 - self.viewport.height()).max(0)
    }

    pub fn visible_rows(&self, scroll: i32) -> Range<usize> {
        if self.viewport.height() == 0 {
            return 0..0;
        }
        let first = scroll / self.row;
        let end = (scroll + self.viewport.height() + self.row - 1) / self.row;
        first as usize..(end as usize).min(OPTIONS)
    }

    pub fn row_rect(&self, row: usize, scroll: i32) -> Rect {
        let y = self.viewport.top + row as i32 * self.row - scroll;
        Rect::new(self.viewport.left, y, self.viewport.right, y + self.row)
    }

    pub fn thumb(&self, scroll: i32) -> Rect {
        let height = self.track.height();
        let max = self.max_scroll();
        if height == 0 || max == 0 {
            return self.track;
        }
        let size = (height as i64 * height as i64 / (height + max) as i64) as i32;
        let size = size.clamp(self.row.min(height), height);
        let top = self.track.top + ((height - size) as i64 * scroll as i64 / max as i64) as i32;
        Rect::new(self.track.left, top, self.track.right, top + size)
    }
}

#[derive(Default)]
pub struct Motion {
    start: i32,
    value: i32,
    goal: i32,
    started_ms: u64,
    wheel_remainder: i32,
}

impl Motion {
    const DURATION_MS: u64 = 128;

    pub fn offset(&self) -> i32 {
        self.value
    }
    pub fn animating(&self) -> bool {
        self.value != self.goal
    }

    pub fn clamp(&mut self, max: i32) {
        self.value = self.value.clamp(0, max);
        self.start = self.start.clamp(0, max);
        self.goal = self.goal.clamp(0, max);
    }

    pub fn jump(&mut self, value: i32, max: i32) {
        self.goal = value.clamp(0, max);
        self.value = self.goal;
        self.start = self.goal;
    }

    pub fn move_by(&mut self, delta: i32, max: i32, now: u64) {
        self.advance(now);
        let goal = self.goal.saturating_add(delta).clamp(0, max);
        if goal != self.goal {
            self.start = self.value;
            self.goal = goal;
            self.started_ms = now;
        }
    }

    pub fn wheel(&mut self, delta: i32, row: i32, max: i32, now: u64) {
        let distance = self.wheel_remainder + delta * 3 * row;
        self.wheel_remainder = distance % 120;
        self.move_by(-distance / 120, max, now);
    }

    pub fn advance(&mut self, now: u64) -> bool {
        if !self.animating() {
            return false;
        }
        let old = self.value;
        let duration = Self::DURATION_MS;
        let remaining = duration.saturating_sub(now.saturating_sub(self.started_ms));
        // Ease out with a bounded cubic. Endpoints are exact even after a stalled UI tick.
        let distance = i64::from(self.start - self.goal);
        let fraction = (remaining * remaining * remaining) as i64;
        self.value =
            self.goal + (distance * fraction / (duration * duration * duration) as i64) as i32;
        old != self.value
    }
}

pub fn buffer_capacity(current: [i32; 2], needed: [i32; 2]) -> [i32; 2] {
    if needed[0] <= current[0] && needed[1] <= current[1] {
        return current;
    }
    needed.map(|size| size.clamp(1, i32::MAX - 127).saturating_add(127) & !127)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout_virtualizes_at_both_ends_and_clamps_thumb() {
        for dpi in [96, 120, 144, 192] {
            let layout = Layout::new(900, 600, dpi);
            assert!(layout.visible_rows(0).len() < OPTIONS);
            let max = layout.max_scroll();
            assert_eq!(layout.visible_rows(max).end, OPTIONS);
            assert_eq!(layout.thumb(max).bottom, layout.track.bottom);
            assert_eq!(layout.thumb(0).top, layout.track.top);
        }
        assert!(Layout::new(20, 20, 192).visible_rows(0).is_empty());
    }

    #[test]
    fn wheel_retargets_from_current_offset_and_never_overshoots() {
        let mut motion = Motion::default();
        for _ in 0..8 {
            motion.wheel(-15, 44, 500, 10);
        }
        motion.advance(60);
        let between = motion.offset();
        assert!((1..132).contains(&between));
        motion.wheel(120, 44, 500, 60);
        assert_eq!(motion.offset(), between);
        motion.advance(10_000);
        assert_eq!(motion.offset(), 0);
        motion.move_by(999, 500, 10_000);
        motion.advance(10_000 + Motion::DURATION_MS);
        assert_eq!(motion.offset(), 500);
        motion.clamp(12);
        assert_eq!(motion.offset(), 12);
    }

    #[test]
    fn growing_by_pixels_does_not_allocate_once_per_pixel() {
        let mut allocations = 0;
        let mut capacity = [0; 2];
        for width in 640..=960 {
            let next = buffer_capacity(capacity, [width, 500]);
            if next != capacity {
                allocations += 1;
                capacity = next;
            }
            assert!(capacity[0] >= width);
        }
        assert_eq!(allocations, 4);
        assert_eq!(buffer_capacity(capacity, [700, 500]), capacity);
    }
}
