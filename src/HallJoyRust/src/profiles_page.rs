//! Profiles page geometry shared by both hosts (physical pixels, relative to content).
use crate::ui_scene::{Rect, scale};
#[repr(C)]
#[derive(Default)]
pub struct Header {
    pub bar: Rect,
    pub status: Rect,
    pub resume: Rect,
    pub undo: Rect,
    pub left: i32,
    pub right: i32,
    pub top: i32,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_profiles_header_v1(
    dpi: u32,
    w: i32,
    status: i32,
    resume: i32,
    undo: i32,
) -> Header {
    let s = |v| scale(dpi, v);
    let w = w.max(1);
    let full = w + 2 * s(16);
    let left = if full >= s(640) {
        (full * 32 / 100).clamp(s(200), s(280))
    } else {
        w
    };
    let right = if left == w { 0 } else { left + s(28) };
    let gap = s(8);
    let undo = (undo + s(18)).max(s(150)).min(w);
    let back = if resume < 0 {
        0
    } else {
        (resume + s(18)).max(s(170)).min(w)
    };
    let buttons = undo + if back > 0 { back + gap } else { 0 };
    let wrap = status + s(12) + buttons + gap > w;
    let y = if wrap { s(34) } else { 0 };
    let x = (w - buttons).max(0);
    let u = if buttons > w { y + s(30) + gap } else { y };
    let bottom = u + s(30);
    Header {
        bar: Rect::new(0, 0, w, bottom),
        status: Rect::new(
            s(12).min(w),
            0,
            (if wrap { w - s(6) } else { x - gap }).max(s(12).min(w)),
            s(30),
        ),
        resume: if back > 0 {
            Rect::new(x, y, x + back, y + s(30))
        } else {
            Rect::default()
        },
        undo: Rect::new(w - undo, u, w, bottom),
        left,
        right,
        top: bottom + s(12),
    }
}
#[repr(C)]
#[derive(Default)]
pub struct Buttons {
    pub button: [Rect; 5],
    pub enabled: u32,
    pub bottom: i32,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_profiles_buttons_v1(
    dpi: u32,
    w: i32,
    measured: &[i32; 5],
    count: u32,
    flags: u32,
) -> Buttons {
    let s = |v| scale(dpi, v);
    let n = count.clamp(1, 5) as i32;
    let w = w.max(1);
    let gap = s(8);
    let mut out = Buttons::default();
    let mut x = 0;
    let mut y = 0;
    let preferred = ((w - (n - 1) * gap) / n).min(if n == 5 {
        s(112)
    } else if flags & 8 != 0 {
        s(170)
    } else {
        w
    });
    for i in 0..n as usize {
        let width = (measured[i] + s(18)).max(preferred).min(w);
        if x > 0 && x + width > w {
            x = 0;
            y += s(30) + gap;
        }
        out.button[i] = Rect::new(x, y, x + width, y + s(30));
        let allowed = n != 5
            || match i {
                0 => flags & 1 == 0,
                2 => flags & 2 == 0,
                4 => flags & 3 == 0,
                _ => true,
            };
        if allowed && flags & 4 == 0 {
            out.enabled |= 1 << i
        }
        x += width + gap;
    }
    out.bottom = y + s(30);
    out
}
#[repr(C)]
#[derive(Default)]
pub struct RuleRow {
    pub row: Rect,
    pub icon: Rect,
    pub text: Rect,
    pub title: Rect,
    pub remove: Rect,
    pub next: i32,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_profiles_rule_v1(dpi: u32, w: i32, caption: i32) -> RuleRow {
    let s = |v| scale(dpi, v);
    let w = w.max(1);
    let button = (caption + s(18)).max(s(128)).min((w - s(58)).max(1));
    let stack = w < button + s(194);
    let y = if stack { s(46) } else { s(10) };
    let right = (w - s(48)).max(1);
    let left = (right - button).max(0);
    let h = y + s(38);
    RuleRow {
        row: Rect::new(0, 0, w, h),
        icon: Rect::new(s(10), s(10), s(38), s(38)),
        text: Rect::new(
            s(48),
            s(6),
            if stack { w - s(10) } else { left - s(8) },
            s(42),
        ),
        title: Rect::new(left, y, right, y + s(28)),
        remove: Rect::new(w - s(40), y, w - s(10), y + s(28)),
        next: h + s(6),
    }
}
#[repr(C)]
#[derive(Default)]
pub struct Pair {
    pub label: Rect,
    pub field: Rect,
    pub clear: Rect,
    pub height: i32,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_profiles_pair_v1(
    dpi: u32,
    w: i32,
    label: i32,
    clear: i32,
    choice: i32,
) -> Pair {
    let s = |v| scale(dpi, v);
    let w = w.max(1);
    let h = s(30);
    let gap = s(8);
    let split = if clear < 0 {
        0
    } else {
        (clear + s(18)).max(s(80)).min(w / 2)
    };
    let field = if split == 0 {
        (choice + s(34)).max(s(280)).min(w)
    } else {
        s(154)
    };
    let reserve = if label <= 0 {
        0
    } else {
        s(200).max(label + gap)
    };
    let stack = reserve > 0 && reserve + field + split + if split > 0 { gap } else { 0 } > w;
    let x = if stack { 0 } else { reserve };
    let y = if stack { s(26) } else { 0 };
    Pair {
        label: if reserve == 0 {
            Rect::default()
        } else {
            Rect::new(
                0,
                0,
                if stack { w } else { x },
                if stack { s(24) } else { h },
            )
        },
        field: Rect::new(
            x,
            y,
            if split == 0 {
                (x + field).min(w)
            } else {
                (w - split - gap).max(x + 1)
            },
            y + h,
        ),
        clear: if split == 0 {
            Rect::default()
        } else {
            Rect::new(w - split, y, w, y + h)
        },
        height: y + h,
    }
}
#[test]
fn narrow_profiles_and_disabled_actions() {
    for dpi in [96, 120, 144, 192, 240] {
        for width in [190, 350, 607, 608, 1100] {
            let w = scale(dpi, width);
            let header = halljoy_profiles_header_v1(dpi, w, 420, 210, 120);
            assert_eq!(header.right == 0, width < 608);
            assert!(
                header.resume.bottom <= header.undo.top || header.resume.right <= header.undo.left
            );
            let b = halljoy_profiles_buttons_v1(dpi, w, &[111, 90, 120, 160, 50], 5, 3);
            assert_eq!(b.enabled, 10);
            for pair in b.button.windows(2) {
                assert!(pair[0].right <= pair[1].left || pair[0].bottom <= pair[1].top);
            }
            let r = halljoy_profiles_rule_v1(dpi, w, 140);
            assert!(r.text.bottom <= r.title.top || r.text.right <= r.title.left);
            let pair = halljoy_profiles_pair_v1(dpi, w, 240, 150, 0);
            assert!(pair.field.right <= pair.clear.left);
        }
    }
}
/// 0 disables automatic selection, 1 enables it, 2 releases the editing hold.
/// A resume shortcut never changes the persisted auto preference.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_profiles_mode_v1(enabled: bool, editing: bool, resume: bool) -> u32 {
    if resume || enabled && editing {
        2
    } else {
        u32::from(!enabled)
    }
}
#[test]
fn selector_saves_only_explicit_mode_changes() {
    for (enabled, editing, action) in [
        (false, false, 1),
        (true, false, 0),
        (true, true, 2),
        (false, true, 1),
    ] {
        assert_eq!(halljoy_profiles_mode_v1(enabled, editing, false), action);
        assert_eq!(halljoy_profiles_mode_v1(enabled, editing, true), 2);
    }
}
