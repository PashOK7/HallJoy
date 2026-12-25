use tiny_skia::{Path, PathBuilder, Pixmap, Rect};

use crate::ui_raster::{ellipse_arc, fill, quarter_arc, rounded_rect, stroke};

use crate::ui_text::Typeface;

#[path = "remap_labeled_icons.rs"]
mod labeled;

pub const GAMEPAD_PALETTE: [usize; 25] = [
    13, 12, 21, 23, 19, 3, 0, 7, 4, 8, 9, 17, 18, 10, 11, 22, 24, 20, 2, 1, 6, 5, 14, 15, 16,
];

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_gamepad_palette_action_v1(index: usize) -> u32 {
    GAMEPAD_PALETTE
        .get(index)
        .map_or(u32::MAX, |&action| action as u32)
}

const ACCENTS: [[u8; 3]; 4] = [
    [255, 212, 92],
    [96, 178, 255],
    [90, 255, 144],
    [255, 111, 135],
];

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum DpadDirection {
    Up,
    Down,
    Left,
    Right,
}

impl DpadDirection {
    pub fn from_action(action: usize) -> Option<Self> {
        // Keep these aligned with BindAction and ProfileDocument action indices.
        [Self::Up, Self::Down, Self::Left, Self::Right]
            .get(action.checked_sub(21)?)
            .copied()
    }
}

fn cross(left: f32, top: f32, side: f32) -> Option<Path> {
    let cx = left + side * 0.5;
    let cy = top + side * 0.5;
    let right = left + side;
    let bottom = top + side;
    let half = side * 0.15;
    let outer = side * 0.30 * 0.20;
    let inner = side * 0.08;
    let mut path = PathBuilder::new();
    path.move_to(cx - half, top + outer);

    quarter_arc(&mut path, cx - half + outer, top + outer, outer, 180, true);
    quarter_arc(&mut path, cx + half - outer, top + outer, outer, 270, true);
    quarter_arc(
        &mut path,
        cx + half + inner,
        cy - half - inner,
        inner,
        180,
        false,
    );

    quarter_arc(
        &mut path,
        right - outer,
        cy - half + outer,
        outer,
        270,
        true,
    );
    quarter_arc(&mut path, right - outer, cy + half - outer, outer, 0, true);
    quarter_arc(
        &mut path,
        cx + half + inner,
        cy + half + inner,
        inner,
        270,
        false,
    );

    quarter_arc(&mut path, cx + half - outer, bottom - outer, outer, 0, true);
    quarter_arc(
        &mut path,
        cx - half + outer,
        bottom - outer,
        outer,
        90,
        true,
    );
    quarter_arc(
        &mut path,
        cx - half - inner,
        cy + half + inner,
        inner,
        0,
        false,
    );

    quarter_arc(&mut path, left + outer, cy + half - outer, outer, 90, true);
    quarter_arc(&mut path, left + outer, cy - half + outer, outer, 180, true);
    quarter_arc(
        &mut path,
        cx - half - inner,
        cy - half - inner,
        inner,
        90,
        false,
    );

    path.close();
    path.finish()
}

fn accent(style: usize) -> [u8; 3] {
    ACCENTS
        .get(style.saturating_sub(1))
        .copied()
        .unwrap_or(ACCENTS[0])
}

pub fn card_accent(style: usize) -> [u8; 3] {
    if style == 0 {
        [128, 136, 150]
    } else {
        accent(style)
    }
}

pub fn power_glyph(width: u32, height: u32, dpi: u32, rgb: [u8; 3]) -> Option<Pixmap> {
    let size = icon_size(width, height, 0.0)?;
    let mut image = Pixmap::new(width, height)?;
    let center = [width as f32 * 0.5, height as f32 * 0.5];
    let radius = (size * 0.38).max(4.0);
    let angle = -48.0_f32;
    let (sin, cos) = angle.to_radians().sin_cos();
    let mut path = PathBuilder::new();
    path.move_to(center[0] + radius * cos, center[1] + radius * sin);
    ellipse_arc(&mut path, center, [radius; 2], angle, 276.0);
    path.move_to(center[0], center[1] - radius * 1.03);
    path.line_to(center[0], center[1] - radius * 0.18);
    let rgba = [rgb[0], rgb[1], rgb[2], 248];
    stroke(
        &mut image.as_mut(),
        &path.finish()?,
        rgba,
        crate::ui_scene::scale(dpi, 2).max(2) as f32,
    );
    Some(image)
}

fn icon_size(width: u32, height: u32, padding: f32) -> Option<f32> {
    (padding.is_finite() && (3..=512).contains(&width) && (3..=512).contains(&height))
        .then_some(width.min(height) as f32)
}

/// Rasterize the original Remap D-pad geometry into a transparent premultiplied RGBA image.
fn dpad(
    width: u32,
    height: u32,
    direction: DpadDirection,
    style: usize,
    pressed: bool,
    padding: f32,
) -> Option<Pixmap> {
    let size = icon_size(width, height, padding)?;
    let pad = (size * padding.clamp(0.04, 0.30)).round().max(1.0);
    let left = (width as f32 - size) * 0.5 + pad;
    let top = (height as f32 - size) * 0.5 + pad;
    let side = size - 2.0 * pad;
    let depth = (side * 0.5) * 0.55;
    let path = cross(left, top, side)?;
    let highlight = match direction {
        DpadDirection::Up => Rect::from_xywh(left, top, side, depth),
        DpadDirection::Down => Rect::from_xywh(left, top + side - depth, side, depth),
        DpadDirection::Left => Rect::from_xywh(left, top, depth, side),
        DpadDirection::Right => Rect::from_xywh(left + side - depth, top, depth, side),
    }?;
    let [r, g, b] = accent(style);
    let bright = |c: u8| c.saturating_add(if pressed { 8 } else { 0 });
    let border = (size * 0.055).round().max(1.0);
    let mut image = Pixmap::new(width, height)?;
    let target = &mut image.as_mut();
    fill(target, &path, [124, 132, 141, 255], None);
    fill(
        target,
        &path,
        [bright(r), bright(g), bright(b), 255],
        Some(highlight),
    );
    stroke(target, &path, [140, 140, 140, 255], border);
    Some(image)
}

#[derive(Clone, Copy)]
pub enum GamepadIcon {
    Dpad(DpadDirection),
    Labeled(usize),
    Midi(crate::midi_palette::Binding),
    Menu,
    View,
    Guide,
}

impl GamepadIcon {
    pub fn from_action(action: usize) -> Option<Self> {
        match action {
            crate::remap_edit::MIDI_BASE.. => crate::midi_palette::Binding::from_action(action).map(Self::Midi),
            16 => Some(Self::View),
            17 => Some(Self::Menu),
            18 => Some(Self::Guide),
            0..=15 | 19 | 20 => Some(Self::Labeled(action)),
            _ => DpadDirection::from_action(action).map(Self::Dpad),
        }
    }

    pub fn rasterize(
        self,
        width: u32,
        height: u32,
        style: usize,
        pressed: bool,
        padding: f32,
        font: Option<&Typeface<'_>>,
    ) -> Option<Pixmap> {
        if let Self::Dpad(direction) = self {
            return dpad(width, height, direction, style, pressed, padding);
        }
        let size = icon_size(width, height, padding)?;
        let mut image = Pixmap::new(width, height)?;
        let mut target = image.as_mut();
        let cx = width as f32 * 0.5;
        let cy = height as f32 * 0.5;
        let accent = accent(style);
        match self {
            Self::Dpad(_) => unreachable!(),
            Self::Midi(binding) => {
                let inset = (width as f32 * padding.clamp(0.0, 0.4)).round().max(1.0);
                let bounds = Rect::from_ltrb(inset, inset, width as f32 - inset, height as f32 - inset)?;
                let tile = rounded_rect(bounds, 10.0)?;
                let [r, g, b] = binding.rgb(pressed);
                fill(&mut target, &tile, [r, g, b, 255], None);
                stroke(&mut target, &tile, [70, 70, 70, 255], 2.0);
                let em = size * if binding.control() { 0.22 } else { 0.29 };
                let glyphs = font?.centered_label(&binding.label(), bounds, em)?;
                fill(&mut target, &glyphs, [20, 20, 20, 255], None);
            }
            Self::Labeled(action) => {
                labeled::draw(&mut target, action, style, pressed, padding, font?)?
            }
            Self::Menu | Self::View => {
                let pad = (size * padding.clamp(0.04, 0.30)).round().max(1.0);
                let content = size - 2.0 * pad;
                let [w, h] = [content * 0.95, content * 0.60];
                let [x, y] = [cx - w * 0.5, cy - h * 0.5];
                let border = (size * 0.055).round().max(1.0);
                let tile = rounded_rect(
                    Rect::from_xywh(x, y, w, h)?,
                    (h * 0.10).clamp(2.0, 12.0).round(),
                )?;
                fill(&mut target, &tile, [220, 220, 220, 255], None);
                let frame = if style == 0 { [160, 160, 160] } else { accent };
                stroke(
                    &mut target,
                    &tile,
                    [frame[0], frame[1], frame[2], 255],
                    border,
                );
                let ink = [45, 45, 45, 255];
                if matches!(self, Self::Menu) {
                    for dy in [-0.22, 0.0, 0.22] {
                        let y = cy + h * dy;
                        let mut line = PathBuilder::new();
                        line.move_to(x + w * 0.22, y);
                        line.line_to(x + w * 0.78, y);
                        stroke(&mut target, &line.finish()?, ink, border);
                    }
                } else {
                    for (left, top) in [(0.28, 0.10), (0.42, 0.22)] {
                        let rect = Rect::from_xywh(x + w * left, y + h * top, w * 0.42, h * 0.60)?;
                        let path = rounded_rect(rect, (h * 0.18).clamp(2.0, 8.0).round())?;
                        stroke(&mut target, &path, ink, border);
                    }
                }
            }
            Self::Guide => {
                let pad = (size * padding.clamp(0.06, 0.22)).round().max(1.0);
                let d = size - pad * 2.0;
                let circle =
                    PathBuilder::from_oval(Rect::from_xywh(cx - d * 0.5, cy - d * 0.5, d, d)?)?;
                fill(&mut target, &circle, [124, 132, 141, 255], None);
                stroke(
                    &mut target,
                    &circle,
                    [100, 106, 114, 235],
                    (size * 0.06).round().max(1.0),
                );

                let [w, h] = [d * 0.54, d * 0.34];
                let [x, y] = [cx - w * 0.5, cy - d * 0.15 + d * 0.05];
                let overhang = w * 0.10;
                let mut roof = PathBuilder::new();
                roof.move_to(x - overhang, y);
                roof.line_to(cx, y - d * 0.26);
                roof.line_to(x + w + overhang, y);
                roof.close();
                let body = rounded_rect(Rect::from_xywh(x, y, w, h)?, (h * 0.18).clamp(2.0, 8.0))?;
                let color = [accent[0], accent[1], accent[2], 255];
                for path in [roof.finish()?, body] {
                    fill(&mut target, &path, color, None);
                    stroke(&mut target, &path, [60, 60, 60, 240], (d * 0.055).max(1.2));
                }
                let door = Rect::from_xywh(cx - w * 0.125, y + h * 0.4, w * 0.25, h * 0.60)?;
                fill(
                    &mut target,
                    &PathBuilder::from_rect(door),
                    [25, 25, 25, 255],
                    None,
                );
            }
        }
        Some(image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_view_and_guide_keep_their_distinct_glyphs() {
        let render = |action, style| {
            GamepadIcon::from_action(action)
                .unwrap()
                .rasterize(50, 50, style, false, 0.135, None)
                .unwrap()
        };
        let menu = render(17, 0);
        let view = render(16, 0);
        let guide = render(18, 2);
        let center = menu.pixel(25, 25).unwrap();
        assert_eq!([center.red(), center.green(), center.blue()], [45, 45, 45]);
        assert_ne!(menu.data(), view.data());
        assert!(guide.pixels().iter().any(|pixel| {
            [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()] == [96, 178, 255, 255]
        }));
        for image in [menu, view, guide] {
            assert_eq!(image.pixel(0, 0).unwrap().alpha(), 0);
        }
    }

    #[test]
    fn dpad_keeps_the_windows_cross_active_arm_and_multi_pad_colors() {
        for (index, point) in [
            (21, (25, 10)),
            (22, (25, 39)),
            (23, (10, 25)),
            (24, (39, 25)),
        ] {
            let direction = DpadDirection::from_action(index).unwrap();
            let image = dpad(50, 50, direction, 2, false, 0.135).unwrap();
            let pixel = image.pixel(point.0, point.1).unwrap();
            assert_eq!(
                [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()],
                [96, 178, 255, 255]
            );
            let center = image.pixel(25, 25).unwrap();
            assert_eq!(
                [center.red(), center.green(), center.blue(), center.alpha()],
                [124, 132, 141, 255]
            );
            assert_eq!(image.pixel(7, 7).unwrap().alpha(), 0);
        }
        let pressed = dpad(50, 50, DpadDirection::Up, 3, true, 0.135).unwrap();
        let top = pressed.pixel(25, 10).unwrap();
        assert_eq!([top.red(), top.green(), top.blue()], [98, 255, 152]);
    }
}
