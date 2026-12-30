//! Global and Mouse settings, in physical pixels. Hosts measure translated text.
use crate::curve_graph::halljoy_curve_graph_ease as ease;
use crate::ui_scene::{Rect, scale};

#[repr(C)]
#[derive(Default, Debug)]
pub struct GlobalMetrics {
    pub width: i32,
    pub dpi: u32,
    pub variants: i32,
    pub split: i32,
    pub title: i32,
    pub join: i32,
    pub community_height: i32,
    pub status_height: i32,
    pub editor: i32,
    pub folder: i32,
    pub licenses: i32,
    pub pause: i32,
    pub state: i32,
    pub hint: i32,
    pub clear: i32,
    pub logging_error: i32,
    pub reset: i32,
    pub reset_hint: i32,
    pub flags: u32,
    pub auto_text: i32,
    pub split_text: i32,
    pub start_text: i32,
}
pub const TRAY: u32 = 1;
pub const LOGGING: u32 = 2;
pub const RESET: u32 = 4;
pub const DEVICE_ACCESS: u32 = 8;

// Optional session services consume a row without changing the existing C layout.
impl Global {
    pub fn access_button(&self, m: &GlobalMetrics) -> Option<Rect> {
        if m.flags & DEVICE_ACCESS == 0 { return None; }
        let y = self.start.bottom + scale(m.dpi, 6);
        Some(Rect::new(0, y, m.width.max(1), y + scale(m.dpi, 28)))
    }
}

#[repr(C)]
#[derive(Default, Debug)]
pub struct Global {
    pub community: Rect,
    pub join: Rect,
    pub layout: Rect,
    pub automatic: Rect,
    pub status: Rect,
    pub brand: Rect,
    pub model: Rect,
    pub variant: Rect,
    pub editor: Rect,
    pub folder: Rect,
    pub licenses: Rect,
    pub pause: Rect,
    pub state: Rect,
    pub hint: Rect,
    pub split: Rect,
    pub keys: [Rect; 3],
    pub clear: [Rect; 3],
    pub minimize: Rect,
    pub start: Rect,
    pub close: Rect,
    pub logging: Rect,
    pub error: Rect,
    pub language: Rect,
    pub reset: Rect,
    pub reset_hint: Rect,
    pub height: i32,
    pub text_width: i32,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_global_layout_v1(m: &GlobalMetrics, out: &mut Global) {
    *out = Global::default();
    let p = |v| scale(m.dpi, v);
    let w = m.width.max(1);
    let row = |y: i32, h| Rect::new(0, y, w, y + p(h));
    let button = |n: i32, t: i32| p(n).max(t + p(20)).min(w);
    let pair = |y, a: i32, b: i32, h, g| {
        let first = Rect::new(0, y, a, y + p(h));
        let (x, y) = if a + p(g) + b > w {
            (0, first.bottom + p(g))
        } else {
            (a + p(g), y)
        };
        (first, Rect::new(x, y, x + b, y + p(h)))
    };
    let card = w.min(p(480));
    let usable = (card - p(28)).max(1);
    let join = button(132, m.join).min(usable);
    let stacked = card < p(440) || m.title > usable - join - p(18);
    out.text_width = if stacked {
        usable
    } else {
        usable - join - p(18)
    };
    let x = if stacked { p(14) } else { card - p(14) - join }.min(w - join);
    let y = if stacked {
        p(68).max(m.community_height + p(22))
    } else {
        p(24)
    };
    out.join = Rect::new(x, y, x + join, y + p(32));
    out.community = Rect::new(
        0,
        0,
        card,
        (out.join.bottom + p(12))
            .max(p(80))
            .max(m.community_height + p(24)),
    );
    // Both hosts draw the heading 24 points above the reference rectangle.
    // Its bottom is 6 points above layout.top, not at layout.bottom.
    out.layout = row(out.community.bottom + p(24) + p(24), 18);
    let check = |y, text| Rect::new(0, y, w, y + p(28).max(text + p(6)));
    out.automatic = check(out.layout.top + p(4), m.auto_text);
    let y = out.automatic.bottom + p(4);
    out.status = Rect::new(0, y, w, y + p(20).max(m.status_height));
    // The brand and model captions begin 26 points above the combo faces.
    let y = out.status.bottom + p(12) + p(26);
    let variants = m.variants != 0;
    let wrap = w < p(if variants { 416 } else { 300 });
    let brand = if wrap { w } else { p(160).min((w - p(10)) / 2) };
    out.brand = Rect::new(0, y, brand, y + p(26));
    let (x, y) = if wrap {
        (0, y + p(62))
    } else {
        (brand + p(10), y)
    };
    let v = if variants {
        p(96).min((w - x) * 42 / 100)
    } else {
        0
    };
    let end = if variants {
        (w - v - p(10)).max(x + 1)
    } else {
        w
    };
    out.model = Rect::new(x, y, end, y + p(26));
    if variants {
        out.variant = Rect::new(w - v, y, w, y + p(26));
    }
    let y = out.model.bottom + p(18);
    out.editor = Rect::new(0, y, button(210, m.editor), y + p(28));
    (out.folder, out.licenses) = pair(
        out.editor.bottom + p(14),
        button(210, m.folder),
        button(100, m.licenses),
        28,
        10,
    );
    (out.pause, out.state) = pair(
        out.licenses.bottom + p(14),
        button(210, m.pause),
        p(100).max(m.state).min(w),
        32,
        14,
    );
    let y = out.state.bottom + p(8);
    out.hint = Rect::new(0, y, w, y + p(40).max(m.hint));
    out.split = check(out.hint.bottom + p(10), m.split_text);
    let mut y = out.split.bottom + p(6);
    let clear = button(68, m.clear).min(w / 2);
    for i in 0..3 {
        if (i == 0) == (m.split != 0) {
            continue;
        }
        out.keys[i] = Rect::new(0, y, (w - clear - p(8)).max(1), y + p(28));
        out.clear[i] = Rect::new(w - clear, y, w, y + p(28));
        y += p(34);
    }
    y += p(8);
    if m.flags & TRAY != 0 {
        out.minimize = row(y, 28);
        y += p(34);
    }
    out.start = check(y, m.start_text);
    y = out.start.bottom + p(6);
    if let Some(button) = out.access_button(m) { y = button.bottom + p(6); }
    if m.flags & TRAY != 0 {
        out.close = row(y, 28);
        y += p(34);
    }
    if m.flags & LOGGING != 0 {
        out.logging = row(y, 28);
        y += p(34);
        if m.logging_error != 0 {
            out.error = row(y, 44);
            y += p(52);
        }
    }
    y += p(10) + p(18) + p(7);
    out.language = Rect::new(0, y, w.min(p(320)), y + p(26));
    y = out.language.bottom + p(28);
    if m.flags & RESET != 0 {
        y += p(18) + p(7);
        out.reset = Rect::new(0, y, button(210, m.reset), y + p(30));
        y = out.reset.bottom + p(7);
        out.reset_hint = Rect::new(0, y, w, y + p(34).max(m.reset_hint));
        y = out.reset_hint.bottom;
    }
    out.height = y + p(16);
}

#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
pub struct Pause {
    pub keys: [u32; 3],
    pub split: u32,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_pause_settings_v1(keys: &[i32; 3], split: i32, legacy: u32) -> Pause {
    let old = keys[0] < 0;
    let keys = std::array::from_fn(|i| {
        let code = if old {
            (legacy >> (8 * i)) & 255
        } else {
            keys[i] as u32
        };
        if crate::input_shortcuts::valid(code) {
            code
        } else {
            0
        }
    });
    Pause {
        keys,
        split: if old {
            (legacy >> 24) & 1
        } else {
            u32::from(split == 1)
        },
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_capture_allowed_v1(
    focused: bool,
    typing: bool,
    popup: bool,
    same_page: bool,
) -> bool {
    focused && !typing && !popup && same_page
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wheel {
    pub visible: bool,
    pub press_ms: u32,
    pub step: u32,
    pub decay: u32,
}
impl Default for Wheel {
    fn default() -> Self {
        halljoy_wheel_settings_v1(0, 42, 25, 250)
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_wheel_settings_v1(
    visible: i32,
    press: i32,
    step: i32,
    decay: i32,
) -> Wheel {
    Wheel {
        visible: visible != 0,
        press_ms: slider(7820, press),
        step: slider(7821, step),
        decay: slider(7822, decay),
    }
}
#[cfg(any(test, feature = "portable-hid-catalog"))]
impl Wheel {
    pub fn read(doc: &crate::gamepad_profile::ProfileDocument) -> Self {
        let field = |section, key, default| {
            doc.get(section, key)
                .and_then(|v| v.parse().ok())
                .unwrap_or(default)
        };
        halljoy_wheel_settings_v1(
            field(
                "Window",
                "ShowMouseBindings",
                field("Main", "MouseToStickEnabled", 0),
            ),
            field("Window", "MouseWheelPressMs", 42),
            field("Window", "MouseWheelStepPercent", 25),
            field("Window", "MouseWheelDecay", 250),
        )
    }
    pub fn write(self, d: &mut crate::gamepad_profile::ProfileDocument) {
        for (name, value) in [
            ("ShowMouseBindings", u32::from(self.visible)),
            ("MouseWheelPressMs", self.press_ms),
            ("MouseWheelStepPercent", self.step),
            ("MouseWheelDecay", self.decay),
        ] {
            d.set("Window", name, value);
        }
    }
}

#[repr(C)]
#[derive(Default, Debug)]
pub struct Target {
    pub label: Rect,
    pub combo: Rect,
    pub next: i32,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_mouse_target_v1(dpi: u32, w: i32, label: i32, option: i32) -> Target {
    let p = |x| scale(dpi, x);
    let w = w.max(1);
    let lw = label + p(8);
    let cw = p(126).max(option + p(28)).min(w);
    let wrap = lw + cw > w;
    let x = if wrap { 0 } else { lw };
    let y = if wrap { p(26) } else { 0 };
    Target {
        label: Rect::new(
            0,
            if wrap { 0 } else { p(6) },
            if wrap { w } else { lw },
            if wrap { p(22) } else { p(28) },
        ),
        combo: Rect::new(x, y, x + cw, y + p(28)),
        next: y + p(28) + p(12),
    }
}

#[repr(C)]
#[derive(Default, Debug)]
pub struct StickPlot {
    pub cx: f32,
    pub cy: f32,
    pub radius: f32,
    pub x: f32,
    pub y: f32,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_mouse_plot_v1(
    dpi: u32,
    width: i32,
    height: i32,
    x: f32,
    y: f32,
) -> StickPlot {
    let p = |x| scale(dpi, x);
    let h = height - 2 * p(10) - p(20) - p(24);
    let side = (width - 2 * p(10)).min(h);
    let cx = width as f32 * 0.5;
    let cy = (p(10) + p(20) + p(2)) as f32 + h as f32 * 0.5;
    let radius = if side >= p(40) {
        (side as f32 * 0.5 - 4.).max(12.)
    } else {
        0.
    };
    let axis = |v: f32| {
        if v.is_finite() {
            v.clamp(-1., 1.) * radius
        } else {
            0.
        }
    };
    StickPlot {
        cx,
        cy,
        radius,
        x: cx + axis(x),
        y: cy - axis(y),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_settings_reveal_v1(from: f32, target: bool, elapsed: u32) -> f32 {
    let goal = if target { 1. } else { 0. };
    from + (goal - from) * ease(elapsed.min(210), 210)
}
#[repr(C)]
#[derive(Default, Debug)]
pub struct Section {
    pub height: i32,
    pub slide: i32,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_section_v1(dpi: u32, full: i32, open: f32) -> Section {
    let t = open.clamp(0., 1.);
    Section {
        height: (full.max(0) as f32 * t).round() as i32,
        slide: (scale(dpi, 7) as f32 * (t - 1.)).round() as i32,
    }
}

/// Page animations advance only for frames the host actually sampled. The
/// underlying timeline remains available for absolute-time measurements.
#[derive(Clone, Copy, Default)]
pub struct PresentedReveal {
    timeline: Reveal,
    last: Option<u64>,
    elapsed: u64,
}

impl PresentedReveal {
    fn tick(&mut self, now: u64, next: bool) -> u64 {
        let delta = self.last.replace(now).map_or(0, |t| now.saturating_sub(t));
        if next == self.timeline.target {
            self.elapsed = self.elapsed.saturating_add(delta.min(
                u64::from(crate::mouse_preview::Visibility::MAX_STEP_MS),
            ));
        }
        self.elapsed
    }

    pub fn sample(&mut self, now: u64, next: bool) -> f32 {
        let t = self.tick(now, next);
        self.timeline.sample(t, next)
    }

    pub fn sample_block(&mut self, now: u64, next: bool) -> f32 {
        let t = self.tick(now, next);
        self.timeline.sample_block(t, next)
    }
}

#[derive(Clone, Copy, Default)]
pub struct Reveal {
    start: Option<u64>,
    target: bool,
    from: f32,
}
impl Reveal {
    pub fn sample(&mut self, now: u64, next: bool) -> f32 {
        self.sample_with_duration(now, next, 210)
    }

    /// The nested Keyboard and Mouse blocking controls share the shorter
    /// Win32 reveal. Reversing mid-animation starts at the displayed value.
    pub fn sample_block(&mut self, now: u64, next: bool) -> f32 {
        self.sample_with_duration(now, next, 170)
    }

    fn sample_with_duration(&mut self, now: u64, next: bool, duration: u32) -> f32 {
        let Some(start) = self.start else {
            self.start = Some(now);
            self.target = next;
            self.from = u8::from(next) as f32;
            return self.from;
        };
        let elapsed = now.saturating_sub(start).min(u64::from(duration)) as u32;
        let goal = u8::from(self.target) as f32;
        let value = if elapsed == duration {
            goal
        } else {
            self.from + (goal - self.from) * ease(elapsed, duration)
        };
        if self.target != next {
            self.target = next;
            self.from = value;
            self.start = Some(now);
        }
        value
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub min: i32,
    pub max: i32,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_mouse_limits_v1(id: i32) -> Limits {
    let (min, max) = match id {
        7820 => (1, 500),
        7821 => (1, 100),
        7822 => (0, 1000),
        7803 => (10, 800),
        7811 => (0, 100),
        7812 => (0, 2000),
        _ => (0, 0),
    };
    Limits { min, max }
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_settings_language_v1(current: u32, requested: u32) -> u32 {
    let supported = |n: u32| (n as usize) < crate::language::LANGUAGES.len();
    if supported(requested) {
        requested
    } else if supported(current) {
        current
    } else {
        0
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permission_row_leaves_existing_layout_unchanged_unless_requested() {
        for dpi in [96, 120, 144, 192, 240] {
            for flags in [LOGGING | RESET, LOGGING | RESET | TRAY] {
                let mut m = GlobalMetrics { width: scale(dpi, 220), dpi, flags, ..Default::default() };
                let (mut original, mut with) = (Global::default(), Global::default());
                halljoy_global_layout_v1(&m, &mut original);
                assert!(original.access_button(&m).is_none());
                m.flags |= DEVICE_ACCESS;
                halljoy_global_layout_v1(&m, &mut with);
                let access = with.access_button(&m).unwrap();
                assert_eq!(original.start.bottom, with.start.bottom);
                assert!(access.top > with.start.bottom);
                assert!(access.bottom < if flags & TRAY != 0 { with.close.top } else { with.logging.top });
                assert_eq!(with.height - original.height, scale(dpi, 28) + scale(dpi, 6));
            }
        }
    }

    #[test]
    fn automatic_layout_fits_the_measured_status_without_extra_blank_lines() {
        for dpi in [96, 120, 144, 192, 240] {
            let px = |n| scale(dpi, n);
            for lines in [1, 2, 4] {
                let mut g = Global::default();
                let m = GlobalMetrics {
                    width: px(302), dpi, status_height: px(20 * lines), ..Default::default()
                };
                halljoy_global_layout_v1(&m, &mut g);
                assert_eq!(g.automatic.top - (g.layout.top - px(6)), px(4) + px(6));
                assert_eq!(g.status.height(), m.status_height);
                assert_eq!(g.brand.top - px(26) - g.status.bottom, px(12));
            }
        }
    }

    #[test]
    fn narrow_translated_global() {
        for dpi in [96, 120, 144, 192, 240] {
            for width in [140, 210, 300, 415, 416, 780] {
                for split in [0, 1] {
                    let mut g = Global::default();
                    let m = GlobalMetrics {
                        dpi,
                        width: scale(dpi, width),
                        variants: 1,
                        split,
                        flags: 7,
                        folder: scale(dpi, 282),
                        title: scale(dpi, 305),
                        pause: scale(dpi, 260),
                        clear: scale(dpi, 104),
                        community_height: scale(dpi, 104),
                        logging_error: 1,
                        ..Default::default()
                    };
                    halljoy_global_layout_v1(&m, &mut g);
                    let rows = [
                        g.join,
                        g.automatic,
                        g.brand,
                        g.model,
                        g.variant,
                        g.editor,
                        g.folder,
                        g.licenses,
                        g.pause,
                        g.state,
                        g.split,
                        g.keys[0],
                        g.keys[1],
                        g.keys[2],
                        g.clear[0],
                        g.clear[1],
                        g.clear[2],
                        g.minimize,
                        g.start,
                        g.close,
                        g.logging,
                        g.language,
                        g.reset,
                    ];
                    for (i, &r) in rows.iter().enumerate() {
                        if r == Rect::default() {
                            continue;
                        }
                        assert!(
                            r.left >= 0
                                && r.width() > 0
                                && r.right <= m.width
                                && r.bottom <= g.height
                        );
                        for &other in &rows[..i] {
                            let overlap = r.intersect(other);
                            assert!(
                                overlap.width() == 0 || overlap.height() == 0,
                                "{r:?} {other:?}"
                            );
                        }
                    }
                    assert_eq!(g.keys[0].width() > 0, split == 0);
                    assert_eq!(g.keys[1].width() > 0, split == 1);
                }
            }
        }
    }
    #[test]
    fn current_legacy_and_invalid_chords() {
        let old = halljoy_pause_settings_v1(&[-1, 0, 0], 0, 0x01060504);
        assert_eq!(old.keys, [4, 5, 6]);
        assert_eq!(old.split, 1);
        let current = halljoy_pause_settings_v1(&[0x213, 0x2e0, 0x1010], 0, 0x01060504);
        assert_eq!(current.keys, [0x213, 0, 0]);
        assert_eq!(current.split, 0);
        assert!(!halljoy_capture_allowed_v1(false, false, false, true));
        assert!(!halljoy_capture_allowed_v1(true, false, false, false));
    }
    #[test]
    fn presented_sections_match_preview_and_keep_progress_through_stalls() {
        let mut section = PresentedReveal::default();
        let mut nested = PresentedReveal::default();
        let mut shell = crate::mouse_preview::Visibility::new(false);
        for (now, target) in [(0,false), (55,true), (900,true), (912,true), (4600,false), (4610,false)] {
            let outer = section.sample(now, target);
            let block = nested.sample_block(now, target);
            assert_eq!(outer, shell.sample(now as u32, target).0);
            if now >= 900 { assert!(outer > 0. && outer < 0.25 && block > 0. && block < 0.25); }
            assert_eq!(outer, section.sample(now, target));
        }
        let mut last = (1.0, 1.0);
        for now in (4620..4880).step_by(10) {
            let current = (section.sample(now, false), nested.sample_block(now, false));
            assert!(current.0 <= last.0 && current.1 <= last.1);
            last = current;
        }
        assert_eq!(last, (0.0, 0.0));
        assert_eq!(PresentedReveal::default().sample(1500, true), 1.);
    }

    #[test]
    fn reveal_reverses_no_jump_and_plot_matches_windows() {
        let mut reveal = Reveal::default();
        assert_eq!(reveal.sample(1, false), 0.);
        reveal.sample(2, true);
        let half = reveal.sample(107, false);
        assert!(half > 0. && half < 1.);
        assert_eq!(reveal.sample(107, false), half);
        assert_eq!(reveal.sample(317, false), 0.);
        let p = halljoy_mouse_plot_v1(96, 420, 228, 1., 1.);
        assert_eq!(
            [p.cx, p.cy, p.radius, p.x, p.y],
            [210., 114., 78., 288., 36.]
        );
        let p = halljoy_mouse_plot_v1(192, 400, 456, -2., f32::NAN);
        assert!(p.x >= 0. && p.y == p.cy);
    }
    #[test]
    fn old_mouse_ini_and_setting_boundaries() {
        use crate::gamepad_profile::ProfileDocument;
        let mut d = ProfileDocument::default();
        d.set("Main", "MouseToStickEnabled", 1);
        d.set("Window", "MouseWheelStepPercent", -5);
        d.set("Window", "MouseWheelDecay", 1999);
        let a = Wheel::read(&d);
        assert_eq!(
            (a.visible, a.press_ms, a.step, a.decay),
            (true, 42, 1, 1000)
        );
        a.write(&mut d);
        assert_eq!(a, Wheel::read(&d));
        let count = crate::language::LANGUAGES.len() as u32;
        for i in 0..count {
            assert_eq!(halljoy_settings_language_v1(7, i), i);
        }
        assert_eq!(halljoy_settings_language_v1(3, count), 3);
    }
}

/// A clear click during capture cancels the recording and preserves the assignment.
/// Requests 0..2 capture, 3..5 clear, 6 change split mode.
#[repr(C)]
pub struct PauseEdit {
    pub capture: i32,
    pub clear: i32,
    pub split: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_pause_edit_v1(previous: i32, request: i32, split: bool) -> PauseEdit {
    let mut next = PauseEdit {
        capture: -1,
        clear: -1,
        split,
    };
    match request {
        0..=2 if previous != request => next.capture = request,
        3..=5 if previous != request - 3 => next.clear = request - 3,
        6 => next.split = !split,
        _ => {}
    }
    next
}
pub const PAUSE_KEYS: [&str; 3] = [
    "PauseShortcutToggle",
    "PauseShortcutPause",
    "PauseShortcutResume",
];
#[cfg(any(test, feature = "portable-hid-catalog"))]
impl Pause {
    pub fn read(doc: &crate::gamepad_profile::ProfileDocument) -> Option<Self> {
        let num = |key| doc.get("Window", key).and_then(|v| v.parse::<i32>().ok());
        if num(PAUSE_KEYS[0]).is_none() && num("PauseHotkeys").is_none() {
            return None;
        }
        Some(halljoy_pause_settings_v1(
            &PAUSE_KEYS.map(|key| num(key).unwrap_or(-1)),
            num("PauseSeparate").unwrap_or(0),
            num("PauseHotkeys").unwrap_or(0) as u32,
        ))
    }
    pub fn write(&self, doc: &mut crate::gamepad_profile::ProfileDocument) {
        for (name, code) in PAUSE_KEYS.into_iter().zip(self.keys) {
            doc.set("Window", name, code);
        }
        doc.set("Window", "PauseSeparate", self.split);
    }
}

/// Both hosts retain the original HID usage including bindings the active
/// host cannot register. Never silently replace a saved shortcut.
pub fn shortcut_text(code: u32) -> Option<String> {
    if code == 0 || !crate::input_shortcuts::valid(code) {
        return None;
    }
    let mut s = String::new();
    for (bit, prefix) in [(2, "Ctrl+"), (1, "Alt+"), (4, "Shift+"), (8, "Win+")] {
        if code & (bit << 8) != 0 {
            s.push_str(prefix);
        }
    }
    let key = code & 255;
    let name = match key {
        4..=29 => ((b'A' + key as u8 - 4) as char).to_string(),
        30..=38 => (key - 29).to_string(),
        39 => "0".into(),
        40 => "Enter".into(),
        42 => "Backspace".into(),
        43 => "Tab".into(),
        44 => "Space".into(),
        58..=69 => format!("F{}", key - 57),
        73..=82 => [
            "Insert",
            "Home",
            "PageUp",
            "Delete",
            "End",
            "PageDown",
            "ArrowRight",
            "ArrowLeft",
            "ArrowDown",
            "ArrowUp",
        ][(key - 73) as usize]
            .into(),
        104..=115 => format!("F{}", key - 91),
        _ => format!("HID{key}"),
    };
    s.push_str(&name);
    Some(s)
}
pub fn shortcut_code(text: &str) -> Option<u32> {
    let mut parts = text.split('+').peekable();
    let mut mods = 0;
    while let Some(k) = parts.next() {
        if parts.peek().is_some() {
            let bit = match k {
                "Ctrl" => 2,
                "Alt" => 1,
                "Shift" => 4,
                "Win" => 8,
                _ => return None,
            };
            if mods & bit != 0 {
                return None;
            }
            mods |= bit;
            continue;
        }
        let code = match k.as_bytes() {
            [b'A'..=b'Z'] => u32::from(k.as_bytes()[0] - b'A') + 4,
            [b'1'..=b'9'] => u32::from(k.as_bytes()[0] - b'1') + 30,
            [b'0'] => 39,
            _ if k.starts_with('F') => match k[1..].parse::<u32>().ok()? {
                n @ 1..=12 => 57 + n,
                n @ 13..=24 => 91 + n,
                _ => return None,
            },
            _ if k.starts_with("HID") => k[3..]
                .parse::<u32>()
                .ok()
                .filter(|n| (4..=231).contains(n))?,
            _ => match k {
                "Enter" => 40,
                "Backspace" => 42,
                "Tab" => 43,
                "Space" => 44,
                "Insert" => 73,
                "Home" => 74,
                "PageUp" => 75,
                "Delete" => 76,
                "End" => 77,
                "PageDown" => 78,
                "ArrowRight" => 79,
                "ArrowLeft" => 80,
                "ArrowDown" => 81,
                "ArrowUp" => 82,
                _ => return None,
            },
        };
        let packed = code | (mods << 8);
        return crate::input_shortcuts::valid(packed).then_some(packed);
    }
    None
}

#[test]
fn cancel_does_not_clear_and_shortcuts_round_trip() {
    for i in 0..3 {
        assert_eq!(halljoy_pause_edit_v1(i, 3 + i, false).clear, -1);
        assert_eq!(halljoy_pause_edit_v1(-1, 3 + i, false).clear, i);
        assert_eq!(halljoy_pause_edit_v1(i, i, false).capture, -1);
    }
    for packed in 1..4096 {
        if crate::input_shortcuts::valid(packed) {
            assert_eq!(shortcut_code(&shortcut_text(packed).unwrap()), Some(packed));
        }
    }
    assert_eq!(shortcut_code("Ctrl+P"), Some(0x213));
    assert_eq!(shortcut_code("Ctrl+Ctrl+X"), None);
    assert!(halljoy_pause_edit_v1(0, 6, false).split);
}

fn slider(id: i32, n: i32) -> u32 {
    let limit = halljoy_mouse_limits_v1(id);
    n.clamp(limit.min, limit.max) as u32
}

#[repr(C)]
#[derive(Default, Debug)]
pub struct MouseAction {
    pub value: bool,
    pub reset_motion: bool,
    pub relayout: bool,
    pub reveal: bool,
    pub save_window: bool,
    pub save_profile: bool,
    pub cancel_capture: bool,
}
/// Request one activation. Window preferences are independent of profile edits.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_mouse_action_v1(control: i32, current: bool) -> MouseAction {
    let value = !current;
    let window = matches!(control, 7805 | 7827);
    let profile = matches!(control, 7801 | 7823 | 7826);
    MouseAction {
        value: if window || profile { value } else { current },
        reset_motion: control == 7801,
        relayout: control == 7826,
        reveal: matches!(control, 7801 | 7805 | 7823),
        save_window: window,
        save_profile: profile,
        cancel_capture: matches!(control, 7805 | 7823) && !value,
    }
}
#[repr(C)]
#[derive(Default)]
pub struct GraphHeader {
    pub info: Rect,
    pub speed: Rect,
    pub next: i32,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_mouse_header_v1(
    dpi: u32,
    w: i32,
    info: i32,
    speed: i32,
    wrapped: i32,
) -> GraphHeader {
    let p = |v| scale(dpi, v);
    let w = w.max(1);
    let label = info + p(8);
    let wrap = label + speed > w;
    let h = if wrap { wrapped.max(p(18)) } else { p(18) };
    let (x, y) = if wrap { (0, h) } else { (label, 0) };
    GraphHeader {
        info: Rect::new(0, 0, if wrap { w } else { label }, h),
        speed: Rect::new(x, y, w, y + p(18)),
        next: y + p(18) + p(2),
    }
}

#[repr(C)]
#[derive(Default)]
pub struct MouseShortcutLayout {
    pub keep: Rect,
    pub text: Rect,
    pub label: Rect,
    pub set: Rect,
    pub clear: Rect,
    pub error: Rect,
    pub next: i32,
    pub inline: i32,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_mouse_shortcut_layout_v1(
    dpi: u32,
    width: i32,
    keep: i32,
    label: i32,
    wrap: i32,
    set: i32,
    clear: i32,
    error: i32,
) -> MouseShortcutLayout {
    let p = |v| scale(dpi, v);
    let width = width.max(1);
    let left = p(22).min(width / 4);
    let w = width - left;
    let h = p(28).max(keep + p(6));
    let top = (h - keep) / 2;
    let mut y = h + p(3);
    let clear_w = (clear + p(20)).min(w / 3);
    let gap = p(12).min(w / 5);
    let inline = label + gap + set + p(22) + gap + clear_w <= w;
    let label_h = if inline { p(28) } else { p(18).max(wrap) };
    let caption = Rect::new(
        left,
        y,
        if inline { left + label } else { width },
        y + label_h,
    );
    if !inline {
        y += label_h + p(2);
    }
    let x = if inline { left + label + gap } else { left };
    let right = (x + set + p(22)).min(width - clear_w - gap);
    let after = y + p(28) + p(4);
    MouseShortcutLayout {
        keep: Rect::new(left, 0, width, h),
        text: Rect::new((left + p(28)).min(width), top, width, top + keep),
        label: caption,
        set: Rect::new(x, y, right, y + p(28)),
        clear: Rect::new(right + gap, y, right + gap + clear_w, y + p(28)),
        error: Rect::new(left, after, width, after + error),
        next: after + if error > 0 { error + p(4) } else { 0 },
        inline: inline as i32,
    }
}
/// The MIDI card reserves its caption on a separate line and stacks Clear
/// below the capture field only when both controls cannot fit. Coordinates
/// are relative to the bottom of Block Bound Keys inside the card padding.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_midi_shortcut_layout_v1(
    dpi: u32, width: i32, keep: i32, label: i32, set: i32, clear: i32, error: i32,
) -> MouseShortcutLayout {
    let px = |n| scale(dpi, n);
    let width = width.max(1);
    let x = px(16).min(width - 1);
    let gap = px(8);
    let h = px(30).max(keep + px(6));
    let y = px(3);
    let top = y + (h - keep) / 2;
    let caption_y = y + h + gap;
    let set_y = caption_y + label + px(4);
    let clear_w = (clear + 2 * gap).max(px(62)).min(width - x);
    let field_w = (set + 2 * gap).max(px(116));
    let stack = field_w + gap + clear_w > width - x;
    let right = if stack { width } else { width - gap - clear_w };
    let clear_y = if stack { set_y + px(28) + gap } else { set_y };
    let after = clear_y + px(28);
    MouseShortcutLayout {
        keep: Rect::new(x, y, width, y + h),
        text: Rect::new((x + px(28)).min(width), top, width, top + keep),
        label: Rect::new(x, caption_y, width, caption_y + label),
        set: Rect::new(x, set_y, right, set_y + px(28)),
        clear: Rect::new(width - clear_w, clear_y, width, after),
        error: Rect::new(x, after + gap, width, after + gap + error),
        next: after + if error > 0 { gap + error } else { 0 },
        inline: 0,
    }
}

#[test]
fn block_controls_retarget_and_fit_wrapped_midi_labels() {
    let mut reveal = Reveal::default();
    assert_eq!(reveal.sample_block(0, false), 0.);
    assert_eq!(reveal.sample_block(10, true), 0.);
    assert_eq!(reveal.sample_block(95, true), 0.5);
    assert_eq!(reveal.sample_block(95, false), 0.5);
    assert_eq!(reveal.sample_block(180, false), 0.25);
    assert_eq!(reveal.sample_block(265, false), 0.);
    assert_eq!(reveal.sample_block(266, true), 0.);
    assert_eq!(reveal.sample_block(436, true), 1.);
    for dpi in [96, 120, 144, 168, 192, 240, 288] {
        let px = |n| scale(dpi, n);
        for width in [140, 212, 412, 660] {
            for error in [0, px(37)] {
                let plan = halljoy_midi_shortcut_layout_v1(
                    dpi, px(width), px(33), px(22), px(161), px(72), error);
                assert_eq!(plan.keep.left, px(16));
                assert!(plan.text.top >= plan.keep.top && plan.text.bottom <= plan.keep.bottom);
                assert_eq!(plan.keep.bottom + px(8), plan.label.top);
                assert_eq!(plan.label.bottom + px(4), plan.set.top);
                if width <= 212 {
                    assert_eq!(plan.set.bottom + px(8), plan.clear.top);
                } else {
                    assert_eq!(plan.set.right + px(8), plan.clear.left);
                    assert_eq!(plan.clear.top, plan.set.top);
                }
                assert_eq!(plan.next, if error == 0 { plan.clear.bottom } else { plan.error.bottom });
                for rect in [plan.keep, plan.text, plan.set, plan.clear, plan.label, plan.error] {
                    assert!(rect.left >= 0 && rect.right <= px(width) && rect.width() > 0);
                }
            }
        }
    }
}

#[test]
fn actions_wrap_and_preserve_scope() {
    let binding = halljoy_mouse_action_v1(7805, true);
    assert!(binding.cancel_capture && binding.save_window && !binding.save_profile);
    let enable = halljoy_mouse_action_v1(7801, false);
    assert!(enable.value && enable.reset_motion && enable.save_profile && !enable.save_window);
    let hold = halljoy_mouse_action_v1(7826, false);
    assert!(hold.value && hold.relayout && !hold.reset_motion);
    for dpi in [96, 120, 144, 192, 240] {
        for width in [140, 320, 520, 960] {
            let p = |v| scale(dpi, v);
            let g = halljoy_mouse_header_v1(dpi, p(width), p(335), p(162), p(46));
            assert!(g.info.right <= g.speed.left || g.info.bottom <= g.speed.top);
            let row = halljoy_mouse_shortcut_layout_v1(
                dpi,
                p(width),
                p(55),
                p(130),
                p(40),
                p(145),
                p(90),
                p(44),
            );
            assert!(row.set.right < row.clear.left && row.clear.right <= p(width));
            assert!(row.keep.bottom <= row.label.top && row.error.bottom <= row.next);
        }
    }
}
