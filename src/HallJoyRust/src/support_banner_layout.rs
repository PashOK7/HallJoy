//! Geometry of the support notice shared by desktop adapters.

use crate::ui_scene::{Rect, scale};

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Kind {
    Prompt,
    Details,
    LogOnly,
    ModeAndLog,
}

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Metrics {
    pub width: i32,
    pub dpi: u32,
    pub kind: Kind,
    pub dismissible: bool,
    pub show_close: bool,
    pub show_log: bool,
    pub join: i32,
    pub copy: i32,
    pub log: i32,
    pub mode: i32,
    pub prompt: i32,
}

#[repr(C)]
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Layout {
    pub title: Rect,
    pub body: Rect,
    pub join: Rect,
    pub copy: Rect,
    pub log: Rect,
    pub qr: Rect,
    pub mode: Rect,
    pub close: Rect,
    pub height: i32,
}

pub fn layout(metrics: &Metrics, wrapped_height: impl FnMut(bool, i32) -> i32) -> Layout {
    layout_with_save(metrics, None, wrapped_height).0
}

// Keep the original C ABI and geometry for callers without a Save As action.
pub fn layout_with_save(
    metrics: &Metrics, save_caption: Option<i32>, mut wrapped_height: impl FnMut(bool, i32) -> i32,
) -> (Layout, Rect) {
    let px = |value| scale(metrics.dpi, value);
    let width = metrics.width;
    let pad = px(16);
    let gap = px(10);
    let qr_size = px(94);
    let button_height = px(32);
    let close_width = if metrics.dismissible { px(34) } else { 0 };
    let prompt = metrics.kind == Kind::Prompt;
    let invite = prompt || metrics.kind == Kind::Details;
    let join = px(112).max(metrics.join + px(24));
    let copy = px(88).max(metrics.copy + px(24));
    let log = if metrics.show_log {
        px(96).max(metrics.log + px(24))
    } else {
        0
    };
    let save = save_caption.filter(|_| metrics.show_log && !prompt)
        .map_or(0, |caption| px(96).max(caption + px(24)));
    let mode = px(220).max(metrics.mode + px(38));
    let qr_right = width - close_width - px(10);
    let show_qr = invite && qr_right - qr_size - 2 * pad >= join.max(copy).max(log).max(save);
    let text_edge = if show_qr {
        qr_right - qr_size
    } else {
        width - close_width
    };
    let text_right = (text_edge - pad).max(pad + 1);
    let title_bottom = px(9) + wrapped_height(true, text_right - pad) + px(4);
    let gaps = if metrics.show_log { 3 * gap } else { 2 * gap };
    let inline = prompt && pad + metrics.prompt + gaps + join + copy + log <= text_right;
    let mut x = if inline {
        pad + metrics.prompt + gap
    } else {
        pad
    };
    let body;
    let mut y;
    if prompt {
        let body_top = px(if inline { 51 } else { 39 }).max(title_bottom);
        let height = if inline {
            button_height
        } else {
            px(21).max(wrapped_height(false, text_right - pad))
        };
        body = Rect::new(
            pad,
            body_top,
            if inline { x - gap } else { text_right },
            body_top + height,
        );
        y = if inline {
            body_top
        } else {
            px(62).max(body.bottom + px(2))
        };
    } else {
        let body_top = title_bottom + px(if invite { 4 } else { 8 });
        body = Rect::new(
            pad,
            body_top,
            text_right,
            px(108).max(body_top + wrapped_height(false, text_right - pad)),
        );
        y = px(114).max(body.bottom + px(6));
    }
    let mut result = Layout {
        title: Rect::new(pad, px(9), text_right, title_bottom),
        body,
        ..Layout::default()
    };
    if metrics.show_close {
        result.close = Rect::new(width - px(34), px(10), width - px(6), px(38));
    }
    let mut place = |size: i32| {
        if x != pad && x + size > text_right {
            x = pad;
            y += button_height + gap;
        }
        let bounds = Rect::new(x, y, (x + size).min(text_right), y + button_height);
        x = bounds.right + gap;
        bounds
    };
    if invite {
        result.join = place(join);
        result.copy = place(copy);
    }
    if metrics.kind == Kind::ModeAndLog {
        result.mode = place(mode);
    }
    if metrics.show_log {
        result.log = place(log);
    }
    let save_rect = if save > 0 { place(save) } else { Rect::default() };
    let bottom = result
        .body
        .bottom
        .max(save_rect.bottom)
        .max(result.log.bottom)
        .max(result.copy.bottom)
        .max(result.mode.bottom);
    result.height = px(if prompt { 100 } else { 154 }).max(bottom + px(6));
    if show_qr {
        let top = (result.height - qr_size) / 2;
        result.qr = Rect::new(qr_right - qr_size, top, qr_right, top + qr_size);
    }
    (result, save_rect)
}

#[cfg(windows)]
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_support_banner_layout_v1(
    metrics: &Metrics,
    measure: extern "C" fn(*mut std::ffi::c_void, bool, i32) -> i32,
    context: *mut std::ffi::c_void,
) -> Layout {
    layout(metrics, |heading, width| measure(context, heading, width))
}

pub const DISCORD_INVITE: &str = "https://discord.gg/X5QsZJdN5a";
const QR_ROWS: [&[u8; 29]; 29] = [
    b"11111110100001110001101111111",
    b"10000010101011001000001000001",
    b"10111010010110001011001011101",
    b"10111010111100110000101011101",
    b"10111010011000101010001011101",
    b"10000010001001011101101000001",
    b"11111110101010101010101111111",
    b"00000000101010011100000000000",
    b"10110111001001010011101001011",
    b"01110000011011110111011110001",
    b"10101011001001001000111010110",
    b"01111100100110001001010000001",
    b"10011110001100110101100001100",
    b"11000001101100101100011000111",
    b"10011111000101011011101110111",
    b"01110001001000101011111010010",
    b"10110010101100111111110011010",
    b"00110101011000101100000101110",
    b"10011010011001111100100110100",
    b"00011101101011100101000110100",
    b"01111010010111101101111111100",
    b"00000000101110011000100011111",
    b"11111110110100110111101011010",
    b"10000010111011110010100011011",
    b"10111010001010000100111110101",
    b"10111010111111000101000111010",
    b"10111010100100001000000100101",
    b"10000010000011110000101011010",
    b"11111110111010000101101000010",
];

pub fn qr_cells(tile: Rect) -> impl Iterator<Item = Rect> {
    let edge = move |module| ((module + 4) * tile.width() + 18) / 37;
    QR_ROWS.iter().enumerate().flat_map(move |(y, row)| {
        (0..29).filter(move |&x| row[x] == b'1').map(move |x| {
            let (x, y) = (x as i32, y as i32);
            Rect::new(
                tile.left + edge(x),
                tile.top + edge(y),
                tile.left + edge(x + 1),
                tile.top + edge(y + 1),
            )
        })
    })
}

/// Whether the close button is available, and if not, how long until it is.
#[cfg(feature = "portable-hid-catalog")]
pub fn close_state(elapsed: std::time::Duration, dismissible: bool)
    -> (bool, Option<std::time::Duration>) {
    if !dismissible { return (false, None); }
    let delay = std::time::Duration::from_secs(crate::support_advisory::DISMISS_DELAY_SECS);
    let left = delay.saturating_sub(elapsed);
    (left.is_zero(), (!left.is_zero()).then_some(left))
}

#[cfg(feature = "portable-hid-catalog")]
#[test]
fn close_button_appears_after_a_minute_and_never_on_warnings() {
    use crate::support_advisory::{KeyboardBusy, dismissible};
    let ms = std::time::Duration::from_millis;
    assert_eq!(close_state(ms(59_999), dismissible(0, false, false)), (false, Some(ms(1))));
    for elapsed in [60_000, 60_001, 75_000] {
        assert_eq!(close_state(ms(elapsed), dismissible(0, false, false)), (true, None));
        assert_eq!(close_state(ms(elapsed), dismissible(KeyboardBusy, true, false)), (false, None));
        assert_eq!(close_state(ms(elapsed), dismissible(0, false, true)), (false, None));
    }
}
