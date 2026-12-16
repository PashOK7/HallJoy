//! Geometry of the original gamepad tester and its calibrated report bars.

use crate::ui_scene::{Rect, scale};

#[repr(C)]
pub struct TesterLayout {
    pub analog: Rect,
    pub pads: [Rect; 4],
    pub midi: Rect,
    pub content_height: i32,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_tester_layout_v1(
    width: i32,
    height: i32,
    dpi: u32,
    pad_count: i32,
    toolbar: i32,
    analog_height: i32,
    midi_height: i32,
) -> TesterLayout {
    let px = |value| scale(dpi, value);
    let margin = px(12);
    let gap = px(12);
    let pads = pad_count.clamp(0, 4);
    let cols = if width < px(470) { 1 } else { pads.clamp(1, 2) };
    let rows = (pads + cols - 1) / cols;
    let analog_gap = if analog_height > 0 && (rows > 0 || midi_height > 0) {
        gap
    } else {
        0
    };
    let midi_gap = if rows > 0 && midi_height > 0 { gap } else { 0 };
    let analog_top = toolbar + margin;
    let pad_top = analog_top + analog_height + analog_gap;
    let available_width = (width - 2 * margin - gap * (cols - 1)).max(1);
    let available_height = (height
        - toolbar
        - 2 * margin
        - analog_height
        - analog_gap
        - midi_height
        - midi_gap
        - gap * (rows - 1).max(0))
    .max(px(156) * rows);
    let card_width = (available_width / cols).max(1);
    let card_height = if rows > 0 {
        (available_height / rows).max(1)
    } else {
        0
    };
    let pads_height = rows * card_height + gap * (rows - 1).max(0);
    let midi_top = pad_top + pads_height + midi_gap;
    let mut pad_bounds = [Rect::default(); 4];
    for (index, bounds) in pad_bounds[..pads as usize].iter_mut().enumerate() {
        let index = index as i32;
        let x = margin + (index % cols) * (card_width + gap);
        let y = pad_top + (index / cols) * (card_height + gap);
        *bounds = Rect::new(x, y, x + card_width, y + card_height);
    }
    TesterLayout {
        analog: Rect::new(
            margin,
            analog_top,
            width - margin,
            analog_top + analog_height,
        ),
        pads: pad_bounds,
        midi: Rect::new(margin, midi_top, width - margin, midi_top + midi_height),
        content_height: midi_top + midi_height + margin,
    }
}

#[repr(C)]
pub struct CardLayout {
    pub x: i32,
    pub text_y: [i32; 5],
    pub bars: [Rect; 6],
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_tester_card_v1(card: &Rect, dpi: u32) -> CardLayout {
    let px = |value| scale(dpi, value);
    let x = card.left + px(10);
    let y = card.top + px(8);
    let line = px(16);
    let gap = px(6);
    let bar_height = px(14);
    let trigger_height = px(12);
    let bar_gap = px(8);
    let half = (((card.width() - px(20)).max(40) - bar_gap) / 2).max(16);
    let mut text = [y; 5];
    let mut bars = [Rect::default(); 6];
    text[1] = y + line + px(2);
    for row in 0..3 {
        let height = if row < 2 { bar_height } else { trigger_height };
        let top = text[row + 1] + line;
        for side in 0..2 {
            let left = x + side as i32 * (half + bar_gap);
            bars[2 * row + side] = Rect::new(left, top, left + half, top + height);
        }
        text[row + 2] = top + height + gap;
    }
    CardLayout {
        x,
        text_y: text,
        bars,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_tester_axis_fill_v1(bar: &Rect, value: i16) -> Rect {
    let mid = (bar.left + bar.right) / 2;
    let span = if value < 0 {
        (mid - bar.left - 1).max(0)
    } else {
        (bar.right - mid - 1).max(0)
    };
    let range = if value < 0 { 32768.0 } else { 32767.0 };
    let amount = (span as f32 * (f32::from(value) / range)).round() as i32;
    Rect::new(
        mid + amount.min(0),
        bar.top + 1,
        mid + amount.max(0),
        bar.bottom - 1,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_tester_trigger_fill_v1(bar: &Rect, value: u8) -> Rect {
    let filled = ((bar.width() - 2) as f32 * (f32::from(value) / 255.0)).round() as i32;
    Rect::new(
        bar.left + 1,
        bar.top + 1,
        bar.left + 1 + filled,
        bar.bottom - 1,
    )
}

const BUTTON_NAMES: [&str; crate::BUTTON_COUNT] = [
    "A", "B", "X", "Y", "LB", "RB", "Back", "Start", "Guide", "LS", "RS", "DU", "DD", "DL", "DR",
];

pub fn button_names(mask: u64) -> String {
    let mut names = String::new();
    if mask == 0 {
        return names;
    }
    names.reserve(48);
    for (bit, name) in BUTTON_NAMES.iter().enumerate() {
        if mask & (1 << bit) != 0 {
            if !names.is_empty() {
                names.push(' ');
            }
            names.push_str(name);
        }
    }
    names
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_tester_xusb_names_v1(buttons: u16, text: &mut [u16; 64]) {
    let mut mask = 0;
    for (bit, flag) in crate::vigem_delivery::XUSB_BUTTONS.iter().enumerate() {
        if buttons & flag != 0 {
            mask |= 1 << bit;
        }
    }
    let names = button_names(mask);
    let len = names.len().min(text.len() - 1);
    for (out, byte) in text.iter_mut().zip(names.bytes()) {
        *out = u16::from(byte);
    }
    text[len] = 0;
}

// Preserve the Windows note order (channel, then pitch) without scanning all
// 2048 addresses on the native-depth path. Only the first eight are displayed.
pub const VISIBLE_NOTES: usize = 8;

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct HeldNote {
    pub address: u16,
    pub velocity: u8,
    pub pressure: u8,
    pub velocity_fill: u8,
    pub pressure_fill: u8,
    pub sent: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct HeldNotes {
    pub rows: [HeldNote; VISIBLE_NOTES],
    pub count: u32,
}

impl HeldNotes {
    pub fn visible(&self) -> &[HeldNote] {
        &self.rows[..(self.count as usize).min(VISIBLE_NOTES)]
    }
    pub fn push(&mut self, address: u16, velocity: u8, pressure: u8, sent: bool) {
        if velocity == 0 || address >= 2048 {
            return;
        }
        let pos = self.visible().partition_point(|row| row.address < address);
        self.count += 1;
        if pos == VISIBLE_NOTES {
            return;
        }
        let end = (self.count as usize).min(VISIBLE_NOTES);
        self.rows.copy_within(pos..end - 1, pos + 1);
        let bar = |v: u8| ((u32::from(v.min(127)) * 255 + 63) / 127) as u8;
        self.rows[pos] = HeldNote {
            address,
            velocity,
            pressure,
            velocity_fill: bar(velocity),
            pressure_fill: bar(pressure),
            sent: sent as u8,
        };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_tester_notes_v1(
    generated: &[[u8; 2]; 2048],
    sent: &[[u8; 2]; 2048],
    active: u32,
) -> HeldNotes {
    let mut notes = HeldNotes::default();
    if active != 0 {
        for (i, &[velocity, pressure]) in generated.iter().enumerate() {
            if velocity == 0 {
                continue;
            }
            notes.push(i as u16, velocity, pressure, sent[i][0] != 0);
            if notes.count >= active.min(VISIBLE_NOTES as u32) {
                break;
            }
        }
        notes.count = active;
    }
    notes
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct NoteRow {
    pub label: Rect,
    pub velocity: Rect,
    pub pressure: Rect,
    pub values: Rect,
}

#[repr(C)]
pub struct MidiCard {
    pub lines: [Rect; 9],
    pub rows: [NoteRow; VISIBLE_NOTES],
    pub footer: Rect,
    pub height: i32,
}

// Also used during measurement, before the enclosing card has a height.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_tester_midi_v1(card: &Rect, dpi: u32, active: u32) -> MidiCard {
    let px = |n| scale(dpi, n);
    let x = card.left + px(10);
    let right = (card.right - px(10)).max(x);
    let mut y = card.top + px(8);
    let lines = std::array::from_fn(|_| {
        let line = Rect::new(x, y, right, y + px(18));
        y += px(20);
        line
    });
    y += px(6);
    let stacked = right - x < px(360);
    let left = if stacked { x } else { x + px(180) };
    let gap = px(8).min(right - left);
    let mid = left + (right - left - gap) / 2;
    let mut rows = [NoteRow::default(); VISIBLE_NOTES];
    let shown = (active as usize).min(VISIBLE_NOTES);
    for row in &mut rows[..shown] {
        let label_right = if stacked { right } else { left - px(2) };
        row.label = Rect::new(x, y, label_right, y + px(18));
        if stacked {
            y += px(20);
        }
        row.velocity = Rect::new(left, y, mid, y + px(14));
        row.pressure = Rect::new(mid + gap, y, right, y + px(14));
        row.values = Rect::new(left, y + px(15), right, y + px(32));
        y += px(36);
    }
    let footer = Rect::new(x, y, right, y + px(18));
    let height = px(236 + shown.max(1) as i32 * (if stacked && shown > 0 { 56 } else { 36 }))
        .max(footer.bottom - card.top + px(8));
    MidiCard {
        lines,
        rows,
        footer,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_follow_original_columns_and_allow_scrolling_when_they_wrap() {
        let wide = halljoy_tester_layout_v1(800, 460, 96, 4, 0, 48, 0);
        assert_eq!(wide.analog, Rect::new(12, 12, 788, 60));
        assert_eq!(wide.pads[0], Rect::new(12, 72, 394, 254));
        assert_eq!(wide.pads[3], Rect::new(406, 266, 788, 448));
        assert_eq!(wide.content_height, 460);
        let card = halljoy_tester_card_v1(&wide.pads[0], 96);
        assert_eq!(card.text_y, [80, 98, 134, 170, 204]);
        assert_eq!(card.bars[0], Rect::new(22, 114, 199, 128));
        assert_eq!(card.bars[5], Rect::new(207, 186, 384, 198));

        let narrow = halljoy_tester_layout_v1(460, 300, 96, 2, 0, 0, 0);
        assert_eq!(narrow.pads[1], Rect::new(12, 180, 448, 336));
        assert_eq!(narrow.content_height, 348);
        let analog = halljoy_tester_layout_v1(460, 300, 96, 0, 0, 48, 0);
        assert_eq!(analog.content_height, analog.analog.bottom + 12);
    }

    #[test]
    fn both_axis_extremes_stay_inside_the_frame() {
        for width in [100, 101] {
            let bar = Rect::new(12, 4, 12 + width, 18);
            let low = halljoy_tester_axis_fill_v1(&bar, i16::MIN);
            let high = halljoy_tester_axis_fill_v1(&bar, i16::MAX);
            assert_eq!(low.left, bar.left + 1);
            assert_eq!(low.right, high.left);
            assert_eq!(high.right, bar.right - 1);
        }
    }

    #[test]
    fn xusb_and_linux_button_names_match() {
        let mut wide = [0u16; 64];
        for (i, flag) in crate::vigem_delivery::XUSB_BUTTONS.into_iter().enumerate() {
            halljoy_tester_xusb_names_v1(flag, &mut wide);
            let end = wide.iter().position(|v| *v == 0).unwrap();
            assert_eq!(
                String::from_utf16(&wide[..end]).unwrap(),
                button_names(1 << i)
            );
        }
        assert_eq!(button_names(0), "");
        assert_eq!(
            button_names(u64::MAX),
            "A B X Y LB RB Back Start Guide LS RS DU DD DL DR"
        );
    }

    #[test]
    fn held_rows_match_windows_and_keep_channel_order() {
        let mut generated = [[0u8; 2]; 2048];
        let mut sent = generated;
        let mut notes = HeldNotes::default();
        for i in [2047usize, 128, 42, 71, 5, 6, 8, 7, 0, 60] {
            generated[i] = [127, 64];
            if i == 42 {
                sent[i] = [96, 0];
            }
            notes.push(i as u16, 127, 64, i == 42);
        }
        assert_eq!(notes, halljoy_tester_notes_v1(&generated, &sent, 10));
        assert_eq!(notes.rows.map(|n| n.address), [0, 5, 6, 7, 8, 42, 60, 71]);
        assert_eq!((notes.rows[5].sent, notes.rows[0].sent), (1, 0));
        assert_eq!(
            (notes.rows[5].velocity_fill, notes.rows[5].pressure_fill),
            (255, 129)
        );
        assert!(
            halljoy_tester_notes_v1(&generated, &sent, 0)
                .visible()
                .is_empty()
        );
    }

    #[test]
    fn midi_rows_stay_inside_card_at_fractional_scale_even_without_pads() {
        for dpi in [96, 120, 144, 168, 192] {
            for width in [245, 420, 970] {
                for active in [0, 1, 7, 8, 9, 2048] {
                    let width = scale(dpi, width);
                    let height = halljoy_tester_midi_v1(
                        &Rect::new(0, 0, width - 2 * scale(dpi, 12), 0),
                        dpi,
                        active,
                    )
                    .height;
                    let layout = halljoy_tester_layout_v1(width, 300, dpi, 0, 0, 86, height);
                    let card = halljoy_tester_midi_v1(&layout.midi, dpi, active);
                    assert_eq!(layout.content_height, layout.midi.bottom + scale(dpi, 12));
                    assert!(card.footer.bottom <= layout.midi.bottom);
                    for row in card.rows.iter().take((active as usize).min(8)) {
                        assert!(
                            row.label.right <= row.velocity.left
                                || row.label.bottom <= row.velocity.top
                        );
                        assert!(
                            row.velocity.right < row.pressure.left
                                && row.pressure.right <= layout.midi.right
                        );
                        assert!(row.values.bottom <= card.footer.top);
                    }
                }
            }
        }
    }
}
