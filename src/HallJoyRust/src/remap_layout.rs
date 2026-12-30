use crate::ui_scene::{Rect, scale};

const COLUMNS: i32 = 13;
const MAX_PADS: i32 = 4;
const COMPACT_COLUMNS: i32 = 7;

fn columns(dpi: u32, width: i32, size: i32, gap: i32) -> i32 {
    let available = width - scale(dpi, 12) - scale(dpi, 26);
    if COLUMNS * size + (COLUMNS - 1) * gap <= available { COLUMNS } else { COMPACT_COLUMNS }
}

fn note_rows(icons: i32, cols: i32) -> i32 {
    ((icons - MIDI_ACTIONS + cols - 1) / cols).max(2)
}
const MIDI_ACTIONS: i32 = 3;
const MIDI_PALETTE_TOP: i32 = 128;

#[repr(u32)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Item {
    #[default]
    None,
    Help,
    AddPad,
    AddMidi,
    BlockKeys,
    PadCard,
    PadTitle,
    PadPower,
    PadIcon,
    MidiCard,
    MidiTitle,
    MidiPower,
    MidiPreset,
    MidiSettings,
    MidiChannel,
    MidiOctave,
    MidiPort,
    MidiRefresh,
    MidiStatus,
    MidiPortLabel,
    MidiChannelLabel,
    MidiOctaveLabel,
    MidiFooter,
    MidiIcon,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hit {
    item: Item,
    index: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Header {
    help: Rect,
    add_pad: Rect,
    add_midi: Rect,
    block_keys: Rect,
    midi_title: i32,
    midi_preset: i32,
    midi_settings: i32,
    midi_refresh: i32,
    output_label: i32,
    notes_label: i32,
    range_label: i32,
    pad_title: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct HeaderMeasurements {
    pub help_height: i32,
    pub gamepad_button: i32,
    pub midi_button: i32,
    pub block_keys: i32,
    pub midi_title: i32,
    pub midi_preset: i32,
    pub midi_settings: i32,
    pub midi_refresh: i32,
    pub output_label: i32,
    pub notes_label: i32,
    pub range_label: i32,
    pub pad_title: i32,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_header(
    dpi: u32,
    width: i32,
    midi_available: bool,
    text: &HeaderMeasurements,
) -> Header {
    let px = |value| scale(dpi, value);
    let left = px(12);
    let right = (width - px(24)).max(left + 1);
    let available = right - left;
    let gap = px(10);
    let help = Rect::new(left, px(10), right, px(66).max(px(10) + text.help_height));
    let gamepad_min = text.gamepad_button + px(20);
    let midi_min = text.midi_button + px(20);
    let mut gamepad_width = px(210).max(gamepad_min);
    let mut midi_width = px(210).max(midi_min);
    if midi_available
        && gamepad_width + midi_width + gap > available
        && gamepad_min + midi_min + gap <= available
    {
        let spare = available - gamepad_min - midi_min - gap;
        gamepad_width = gamepad_min + spare / 2;
        midi_width = midi_min + spare - spare / 2;
    }
    let top = help.bottom + px(4);
    let height = px(28);
    let add_pad = Rect::new(left, top, left + gamepad_width.min(available), top + height);
    let mut bottom = add_pad.bottom;
    let mut add_midi = Rect::default();
    if midi_available {
        let width = midi_width.min(available);
        let x = add_pad.right + gap;
        add_midi = if x + width <= right {
            Rect::new(x, top, x + width, bottom)
        } else {
            let y = bottom + gap;
            bottom = y + height;
            Rect::new(left, y, left + width, bottom)
        };
    }
    let link_top = bottom + px(1);
    Header {
        help,
        add_pad,
        add_midi,
        block_keys: Rect::new(
            left,
            link_top,
            right.min(px(350).max(left + text.block_keys)),
            link_top + px(23),
        ),
        midi_title: text.midi_title + px(6),
        midi_preset: text.midi_preset + px(20),
        midi_settings: text.midi_settings + px(20),
        midi_refresh: text.midi_refresh + px(20),
        output_label: text.output_label + px(6),
        notes_label: text.notes_label + px(6),
        range_label: text.range_label + px(6),
        pad_title: text.pad_title,
    }
}

#[repr(C)]
struct MidiRows {
    title: Rect,
    power: Rect,
    preset: Rect,
    settings: Rect,
    port_label: Rect,
    port: Rect,
    refresh: Rect,
    channel_label: Rect,
    channel: Rect,
    octave_label: Rect,
    octave: Rect,
    header_rise: i32,
    label_rise: i32,
}

fn midi_rows(dpi: u32, width: i32, top: i32, text: &Header) -> MidiRows {
    let px = |value| scale(dpi, value);
    let left = px(12);
    let right = (width - px(24)).max(left);
    let gap = px(10);
    let row = |x: i32, y: i32, w: i32, h: i32| {
        Rect::new(x.min(right), top + y, (x + w).min(right), top + y + h)
    };
    let available = right - left;
    let title_w = text.midi_title.max(px(106));
    let power = row(left + title_w + px(4), 0, px(22), px(22));
    let preset_min = text.midi_preset.max(px(90));
    let settings_min = text.midi_settings.max(px(90));
    let extra_header = power.right + 2 * gap + preset_min + settings_min > right;
    let header_rise = if extra_header { px(30) } else { 0 };
    let actions_x = if extra_header {
        left
    } else {
        power.right + gap
    };
    let spare = (right - actions_x - gap - preset_min - settings_min).max(0);
    let preset = row(
        actions_x,
        header_rise,
        preset_min + spare.min(px(112)) / 2,
        px(24),
    );
    let settings = row(
        preset.right + gap,
        header_rise,
        settings_min + spare.min(px(112)) / 2,
        px(24),
    );

    let port_y = header_rise + px(52);
    let output_w = text.output_label.max(px(60));
    let refresh_w = text.midi_refresh.max(px(110)).min(available / 2);
    let refresh_x = (right.min(px(550)) - refresh_w).max(left);
    let port_x = left + output_w + px(2);
    let notes_y = header_rise + px(86);
    let notes_w = text.notes_label.max(px(60));
    let range_w = text.range_label.max(px(50));
    let wrap_range = notes_w + px(112) + range_w + px(116) + 2 * gap > available;
    let label_rise = if wrap_range { px(34) } else { 0 };
    let range_x = if wrap_range {
        left
    } else {
        left + notes_w + px(142)
    };
    MidiRows {
        title: row(left, 0, title_w, px(22)),
        power,
        preset,
        settings,
        port_label: row(left, port_y, output_w, px(28)),
        port: row(port_x, port_y, (refresh_x - gap - port_x).max(0), px(28)),
        refresh: row(refresh_x, port_y, refresh_w, px(28)),
        channel_label: row(left, notes_y, notes_w, px(28)),
        channel: row(left + notes_w + px(2), notes_y, px(130), px(28)),
        octave_label: row(range_x, notes_y + label_rise, range_w, px(28)),
        octave: row(
            range_x + range_w + px(2),
            notes_y + label_rise,
            px(164),
            px(28),
        ),
        header_rise,
        label_rise,
    }
}

#[repr(C)]
pub struct Layout {
    dpi: u32,
    width: i32,
    pub content_height: i32,
    pub icon_size: i32,
    pads: i32,
    gamepad_icons: i32,
    icons_per_pad: i32,
    midi_icons: i32,
    midi_state: u32,
    grid_x: i32,
    icon_stride: i32,
    pad_top: i32,
    pad_stride: i32,
    header: i32,
    midi_top: i32,
    midi_grid_y: i32,
    midi_bottom: i32,
    text_rows: Header,
    midi_rows: MidiRows,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_layout(
    dpi: u32,
    width: i32,
    height: i32,
    icon_size: i32,
    pads: i32,
    icons_per_pad: i32,
    gamepad_icons: i32,
    midi_icons: i32,
    midi_state: u32,
    text_rows: &Header,
) -> Layout {
    let px = |value| scale(dpi, value);
    let icon_size = px(icon_size).max(1);
    let gap = px(6);
    let pad_top = text_rows.block_keys.bottom + px(2);
    let header = px(22);
    // Fold the two rows together, keeping paired directions vertically aligned.
    // Only scale tiles down when even seven full-size columns cannot fit.
    let cols = columns(dpi, width, icon_size, gap);
    let room = width - px(12) - px(26) - (cols - 1) * gap;
    let icon_size = icon_size.min((room / cols).max(1));
    let rows = if cols == COLUMNS { 2 } else { 4 };
    let pad_stride = header + rows * icon_size + (rows - 1) * gap + px(16);
    let pads = pads.clamp(0, MAX_PADS);
    let midi_top = pad_top + pads * pad_stride;
    let midi_rows = midi_rows(dpi, width, midi_top, text_rows);
    let midi_extra = midi_rows.header_rise + midi_rows.label_rise;
    let notes_height = note_rows(midi_icons, cols) * (icon_size + gap) + icon_size;
    let extent = if midi_state == 2 {
        midi_top + px(MIDI_PALETTE_TOP + 38) + notes_height + midi_extra
    } else {
        midi_top
    };
    Layout {
        dpi,
        width,
        content_height: height.max(extent),
        icon_size,
        pads,
        gamepad_icons,
        icons_per_pad: icons_per_pad.max(1),
        midi_icons,
        midi_state,
        grid_x: px(12),
        icon_stride: icon_size + gap,
        pad_top,
        pad_stride,
        header,
        midi_top,
        midi_grid_y: midi_top + px(MIDI_PALETTE_TOP) + midi_extra,
        midi_bottom: midi_top + px(MIDI_PALETTE_TOP + 30) + notes_height + midi_extra,
        text_rows: *text_rows,
        midi_rows,
    }
}

impl Layout {
    fn columns(&self) -> i32 {
        columns(self.dpi, self.width, self.icon_size, self.icon_stride - self.icon_size)
    }

    fn pad_cell(&self, local: i32) -> (i32, i32) {
        let cols = self.columns();
        let col = local % COLUMNS;
        (local / COLUMNS + 2 * (col / cols), col % cols)
    }

    fn grid_rect(&self, row: i32, col: i32, top: i32) -> Rect {
        let x = self.grid_x + col * self.icon_stride;
        let y = top + row * self.icon_stride;
        Rect::new(x, y, x + self.icon_size, y + self.icon_size)
    }

    fn grid_at(&self, x: i32, y: i32, top: i32) -> Option<(i32, i32)> {
        let dx = x - self.grid_x;
        let dy = y - top;
        if dx < 0
            || dy < 0
            || dx % self.icon_stride >= self.icon_size
            || dy % self.icon_stride >= self.icon_size
        {
            return None;
        }
        let col = dx / self.icon_stride;
        (col < self.columns()).then_some((dy / self.icon_stride, col))
    }

    pub fn rect(&self, item: Item, index: i32) -> Rect {
        let px = |value| scale(self.dpi, value);
        let pad_y = self.pad_top + index * self.pad_stride;
        match item {
            Item::None => Rect::default(),
            Item::Help => self.text_rows.help,
            Item::AddPad => self.text_rows.add_pad,
            Item::AddMidi => self.text_rows.add_midi,
            Item::BlockKeys => self.text_rows.block_keys,
            Item::PadCard => Rect::new(
                px(8),
                pad_y - px(2),
                self.width - px(22),
                pad_y + self.pad_stride - px(16) + px(6),
            ),
            Item::PadTitle | Item::PadPower => {
                // Keep the original position when the localized title fits. Reserve
                // the button first so an unusually long title cannot cover it.
                let side = px(22);
                let end = (self.width - px(26) - side).max(self.grid_x);
                let power = (self.grid_x + self.text_rows.pad_title + px(2))
                    .max(px(80))
                    .min(end);
                if item == Item::PadPower {
                    Rect::new(power, pad_y, power + side, pad_y + self.header)
                } else {
                    Rect::new(
                        self.grid_x,
                        pad_y,
                        (power - px(2)).max(self.grid_x),
                        pad_y + self.header,
                    )
                }
            }
            Item::PadIcon => {
                let local = index % self.icons_per_pad;
                let top = self.pad_top + index / self.icons_per_pad * self.pad_stride + self.header;
                let (row, col) = self.pad_cell(local);
                self.grid_rect(row, col, top)
            }
            Item::MidiCard => Rect::new(
                px(8),
                self.midi_top - px(2),
                self.width - px(22),
                self.midi_bottom,
            ),
            Item::MidiTitle => self.midi_rows.title,
            Item::MidiPower => self.midi_rows.power,
            Item::MidiPreset => self.midi_rows.preset,
            Item::MidiSettings => self.midi_rows.settings,
            Item::MidiChannel => self.midi_rows.channel,
            Item::MidiOctave => self.midi_rows.octave,
            Item::MidiPort => self.midi_rows.port,
            Item::MidiRefresh => self.midi_rows.refresh,
            Item::MidiStatus => Rect::new(
                self.grid_x,
                self.midi_top + px(27) + self.midi_rows.header_rise,
                self.width - px(30),
                self.midi_top + px(48) + self.midi_rows.header_rise,
            ),
            Item::MidiPortLabel => self.midi_rows.port_label,
            Item::MidiChannelLabel => self.midi_rows.channel_label,
            Item::MidiOctaveLabel => self.midi_rows.octave_label,
            Item::MidiFooter => Rect::new(
                self.grid_x,
                self.midi_bottom - px(25),
                self.width - px(30),
                self.midi_bottom - px(3),
            ),
            Item::MidiIcon => {
                let notes = (self.midi_icons - MIDI_ACTIONS).max(0);
                let (row, col) = if index < notes {
                    (index / self.columns(), index % self.columns())
                } else {
                    (note_rows(self.midi_icons, self.columns()), index - notes)
                };
                self.grid_rect(row, col, self.midi_grid_y)
            }
        }
    }

    fn hit(&self, x: i32, y: i32) -> Hit {
        let inside = |item, index| self.rect(item, index).contains(x, y);
        let hit = |item, index| Hit { item, index };
        if inside(Item::BlockKeys, 0) {
            return hit(Item::BlockKeys, 0);
        }
        if self.pads < MAX_PADS && inside(Item::AddPad, 0) {
            return hit(Item::AddPad, 0);
        }
        if self.midi_state == 1 && inside(Item::AddMidi, 0) {
            return hit(Item::AddMidi, 0);
        }
        if self.midi_state == 2 && y >= self.midi_top {
            for item in [
                Item::MidiPower,
                Item::MidiPreset,
                Item::MidiSettings,
                Item::MidiChannel,
                Item::MidiOctave,
                Item::MidiPort,
                Item::MidiRefresh,
            ] {
                if inside(item, 0) {
                    return hit(item, 0);
                }
            }
            if let Some((row, col)) = self.grid_at(x, y, self.midi_grid_y) {
                let notes = (self.midi_icons - MIDI_ACTIONS).max(0);
                let rows = note_rows(self.midi_icons, self.columns());
                if row == rows && col < MIDI_ACTIONS && notes + col < self.midi_icons {
                    return hit(Item::MidiIcon, notes + col);
                }
                let index = row * self.columns() + col;
                if row < rows && index < notes {
                    return hit(Item::MidiIcon, index);
                }
            }
        }
        if y >= self.pad_top {
            let pad = (y - self.pad_top) / self.pad_stride;
            if pad < self.pads {
                if inside(Item::PadPower, pad) {
                    return hit(Item::PadPower, pad);
                }
                let top = self.pad_top + pad * self.pad_stride + self.header;
                if let Some((row, col)) = self.grid_at(x, y, top) {
                    let column = (row / 2) * self.columns() + col;
                    if column >= COLUMNS {
                        return Hit::default();
                    }
                    let local = (row % 2) * COLUMNS + column;
                    let index = pad * self.icons_per_pad + local;
                    if local < self.icons_per_pad && index < self.gamepad_icons {
                        return hit(Item::PadIcon, index);
                    }
                }
            }
        }
        Hit::default()
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_rect(layout: &Layout, item: u32, index: i32) -> Rect {
    const ITEMS: [Item; 24] = [
        Item::None,
        Item::Help,
        Item::AddPad,
        Item::AddMidi,
        Item::BlockKeys,
        Item::PadCard,
        Item::PadTitle,
        Item::PadPower,
        Item::PadIcon,
        Item::MidiCard,
        Item::MidiTitle,
        Item::MidiPower,
        Item::MidiPreset,
        Item::MidiSettings,
        Item::MidiChannel,
        Item::MidiOctave,
        Item::MidiPort,
        Item::MidiRefresh,
        Item::MidiStatus,
        Item::MidiPortLabel,
        Item::MidiChannelLabel,
        Item::MidiOctaveLabel,
        Item::MidiFooter,
        Item::MidiIcon,
    ];
    layout.rect(ITEMS.get(item as usize).copied().unwrap_or_default(), index)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_hit(layout: &Layout, x: i32, y: i32) -> Hit {
    layout.hit(x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(dpi: u32) -> Header {
        let px = |value| scale(dpi, value);
        let rect = |x, y, r, b| Rect::new(px(x), px(y), px(r), px(b));
        Header {
            help: rect(12, 10, 610, 66),
            add_pad: rect(12, 70, 222, 98),
            add_midi: rect(232, 70, 442, 98),
            block_keys: rect(12, 99, 350, 122),
            midi_title: 0,
            midi_preset: 0,
            midi_settings: 0,
            midi_refresh: 0,
            output_label: 0,
            notes_label: 0,
            range_label: 0,
            pad_title: 0,
        }
    }

    #[test]
    fn translated_gamepad_headers_keep_the_number_and_remove_button_separate() {
        for dpi in [96, 120, 144, 192, 240] {
            let px = |value| scale(dpi, value);
            for (width, measured) in [(640, 50), (640, 100), (240, 450)] {
                let metrics = HeaderMeasurements {
                    pad_title: px(measured),
                    ..Default::default()
                };
                let rows = halljoy_remap_header(dpi, px(width), true, &metrics);
                let layout =
                    halljoy_remap_layout(dpi, px(width), px(300), 43, 4, 25, 100, 0, 0, &rows);
                for pad in 0..4 {
                    let title = layout.rect(Item::PadTitle, pad);
                    let button = layout.rect(Item::PadPower, pad);
                    let card = layout.rect(Item::PadCard, pad);
                    if measured <= 100 {
                        assert!(title.right - title.left >= px(measured));
                    }
                    if measured == 50 {
                        assert_eq!(button.left, px(80));
                    }
                    assert!(title.right < button.left && button.right < card.right);
                    assert_eq!(button.right - button.left, px(22));
                    assert_eq!(
                        layout.hit(button.left, button.top),
                        Hit {
                            item: Item::PadPower,
                            index: pad
                        }
                    );
                    assert_ne!(layout.hit(title.right - 1, title.top).item, Item::PadPower);
                }
            }
        }
    }

    #[test]
    fn narrow_cards_fold_paired_controls_and_keep_all_targets_inside() {
        for dpi in [96, 120, 144, 168, 192, 240] {
            let px = |value| scale(dpi, value);
            let wide = px(12) + 13 * px(43) + 12 * px(6) + px(26);
            for width in [px(240), px(446), wide - 1, wide, px(850)] {
                let layout = halljoy_remap_layout(dpi, width, 0, 43, 4, 25, 100, 28, 2, &header(dpi));
                let mut bottom = 0;
                for pad in 0..4 {
                    let card = layout.rect(Item::PadCard, pad);
                    assert!(card.top >= bottom);
                    bottom = card.bottom;
                    let mut rows = std::collections::BTreeSet::new();
                    for local in 0..25 {
                        let index = pad * 25 + local;
                        let r = layout.rect(Item::PadIcon, index);
                        rows.insert(r.top);
                        assert!(card.contains(r.left, r.top) && card.contains(r.right, r.bottom));
                        assert_eq!(layout.hit(r.right - 1, r.bottom - 1), Hit { item: Item::PadIcon, index });
                        if local >= 13 {
                            let above = layout.rect(Item::PadIcon, index - 13);
                            assert_eq!(r.left, above.left);
                            assert_eq!(r.top, above.bottom + px(6));
                        }
                    }
                    assert_eq!(rows.len(), if width < wide { 4 } else { 2 });
                }
                let midi = layout.rect(Item::MidiCard, 0);
                assert!(midi.top >= bottom);
                for index in 0..28 {
                    let r = layout.rect(Item::MidiIcon, index);
                    assert!(midi.contains(r.right, r.bottom));
                    assert_eq!(layout.hit(r.left, r.top), Hit { item: Item::MidiIcon, index });
                }
            }
        }
    }

    #[test]
    fn gamepad_icons_use_the_same_geometry_for_paint_and_pointer() {
        for dpi in [96, 120, 144, 168, 192] {
            for pads in 0..=4 {
                let layout = halljoy_remap_layout(
                    dpi,
                    620,
                    340,
                    43,
                    pads,
                    25,
                    pads * 25,
                    0,
                    0,
                    &header(dpi),
                );
                let add = layout.rect(Item::AddPad, 0);
                assert_eq!(
                    layout.hit(add.left, add.top).item,
                    if pads < 4 { Item::AddPad } else { Item::None }
                );
                assert_eq!(layout.hit(scale(dpi, 250), scale(dpi, 80)).item, Item::None);
                for index in 0..pads * 25 {
                    let r = layout.rect(Item::PadIcon, index);
                    assert_eq!(
                        layout.hit(r.left, r.top),
                        Hit {
                            item: Item::PadIcon,
                            index
                        }
                    );
                    assert_eq!(layout.hit(r.right, r.bottom).item, Item::None);
                }
                for index in 0..pads {
                    let r = layout.rect(Item::PadPower, index);
                    assert_eq!(
                        layout.hit(r.right - 1, r.bottom - 1),
                        Hit {
                            item: Item::PadPower,
                            index
                        }
                    );
                }
            }
        }
    }

    #[test]
    fn midi_has_dedicated_action_row_even_when_the_range_is_truncated() {
        for midi_icons in [3, 11, 16, 28] {
            let layout =
                halljoy_remap_layout(144, 580, 200, 43, 2, 25, 50, midi_icons, 2, &header(144));
            for item in [
                Item::MidiPower,
                Item::MidiPreset,
                Item::MidiSettings,
                Item::MidiChannel,
                Item::MidiOctave,
                Item::MidiPort,
                Item::MidiRefresh,
            ] {
                let r = layout.rect(item, 0);
                assert_eq!(layout.hit(r.left, r.top), Hit { item, index: 0 });
            }
            for index in 0..midi_icons {
                let r = layout.rect(Item::MidiIcon, index);
                assert_eq!(
                    layout.hit(r.left, r.top),
                    Hit {
                        item: Item::MidiIcon,
                        index
                    }
                );
            }
            let empty = layout.grid_rect(note_rows(midi_icons, layout.columns()), 3, layout.midi_grid_y);
            assert_eq!(layout.hit(empty.left, empty.top).item, Item::None);
            assert!(layout.content_height > layout.rect(Item::MidiFooter, 0).bottom);
        }
        let available = halljoy_remap_layout(96, 610, 540, 43, 0, 25, 0, 0, 1, &header(96));
        assert_eq!(available.hit(250, 80).item, Item::AddMidi);
        assert_eq!(available.content_height, 540);
    }
}
