use std::mem::{self, MaybeUninit};
use std::slice;

#[path = "overlay_editor.rs"]
pub mod editor;

struct Hue {
    mix: f64,
    full_shift: u32,
    mixed_shift: u32,
    empty_shift: u32,
}

impl Hue {
    fn new(degrees: f64) -> Self {
        let sector = (degrees % 360.0) / 60.0;
        let mix = 1.0 - ((sector % 2.0) - 1.0).abs();
        let (full_shift, mixed_shift, empty_shift) = match sector as u32 {
            0 => (16, 8, 0),
            1 => (8, 16, 0),
            2 => (8, 0, 16),
            3 => (0, 8, 16),
            4 => (0, 16, 8),
            _ => (16, 0, 8),
        };
        Self {
            mix,
            full_shift,
            mixed_shift,
            empty_shift,
        }
    }

    fn pixel(&self, chroma: f64, offset: f64) -> u32 {
        0xff00_0000
            | (channel(chroma + offset) << self.full_shift)
            | (channel(chroma * self.mix + offset) << self.mixed_shift)
            | (channel(offset) << self.empty_shift)
    }
}

fn channel(value: f64) -> u32 {
    // All channels are in [0, 1]. Keep the same half-up rounding as lround.
    let scaled = value * 255.0;
    let whole = scaled as u32;
    whole + u32::from(scaled - f64::from(whole) >= 0.5)
}

fn draw_saturation_value(pixels: &mut [MaybeUninit<u32>], width: usize, height: usize, hue: Hue) {
    let saturation_range = width.saturating_sub(1).max(1) as f64;
    let value_range = height.saturating_sub(1).max(1) as f64;
    for (y, row) in pixels.chunks_exact_mut(width).enumerate() {
        let value = 1.0 - y as f64 / value_range;
        for (x, pixel) in row.iter_mut().enumerate() {
            let chroma = value * (x as f64 / saturation_range);
            pixel.write(hue.pixel(chroma, value - chroma));
        }
    }
}

fn draw_hue(pixels: &mut [MaybeUninit<u32>], width: usize, height: usize) {
    let hue_range = height.saturating_sub(1).max(1) as f64;
    for (y, row) in pixels.chunks_exact_mut(width).enumerate() {
        row.fill(MaybeUninit::new(
            Hue::new(y as f64 / hue_range * 360.0).pixel(1.0, 0.0),
        ));
    }
}

// hue_degrees is 0..=360 for the saturation/value field, or -1 for the hue strip.
//
// # Safety
// pixels must point to count writable u32 pixels in a single allocation,
// with no aliases used during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_overlay_palette_draw_v1(
    pixels: *mut MaybeUninit<u32>,
    count: usize,
    width: u32,
    height: u32,
    hue_degrees: i32,
) -> u32 {
    let (width, height) = (width as usize, height as usize);
    let Some(required) = width.checked_mul(height) else {
        return 0;
    };
    if required == 0
        || required > count
        || required > isize::MAX as usize / mem::size_of::<u32>()
        || pixels.is_null()
        || !(-1..=360).contains(&hue_degrees)
    {
        return 0;
    }

    let pixels = unsafe { slice::from_raw_parts_mut(pixels, required) };
    if hue_degrees == -1 {
        draw_hue(pixels, width, height);
    } else {
        draw_saturation_value(pixels, width, height, Hue::new(f64::from(hue_degrees)));
    }
    1
}
