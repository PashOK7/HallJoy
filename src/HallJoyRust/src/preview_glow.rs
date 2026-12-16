use std::sync::OnceLock;

use tiny_skia::{FillRule, Paint, Pixmap, Transform};

use crate::mouse_preview;

pub(crate) const HALO: i32 = 8;
const SCALE: u32 = 2;
pub const CASE_RADIUS: u32 = 5;
pub const KEYBOARD_GLOW: u32 = 1;
pub const MOUSE_GLOW: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GlowState {
    from: [f32; 2],
    started: u32,
    target: u32,
}

#[repr(C)]
#[derive(Debug)]
pub struct GlowFrame {
    pub keyboard: f32,
    pub mouse: f32,
    pub animating: u32,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_preview_glow_sample_v1(state: &GlowState, now: u32) -> GlowFrame {
    let elapsed = now.wrapping_sub(state.started);
    let mut animating = false;
    let [keyboard, mouse] = [KEYBOARD_GLOW, MOUSE_GLOW].map(|surface| {
        let entering = state.target == surface;
        let to = f32::from(u8::from(entering));
        let from = state.from[(surface - 1) as usize];
        let duration = if entering { 180 } else { 220 };
        if from == to || elapsed >= duration {
            return to;
        }
        animating = true;
        let t = elapsed as f32 / duration as f32;
        from + (to - from) * (t * t * (3.0 - 2.0 * t))
    });
    GlowFrame {
        keyboard,
        mouse,
        animating: animating.into(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_preview_glow_select_v1(
    state: &mut GlowState,
    target: u32,
    now: u32,
) -> bool {
    if state.target == target {
        return false;
    }
    let from = halljoy_preview_glow_sample_v1(state, now);
    *state = GlowState {
        from: [from.keyboard, from.mouse],
        started: now,
        target,
    };
    true
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct TextureInfo {
    pub width: u32,
    pub height: u32,
    pub padding: u32,
    pub slice: u32,
}

fn pixel(distance: f32, halo: [u8; 3], core: [u8; 3]) -> [u8; 4] {
    if distance <= -3.0 || distance >= HALO as f32 {
        return [0; 4];
    }
    // A soft halo outside, a much narrower reflection inside, and a bright rim.
    let spread = if distance < 0.0 { 0.85 } else { 2.7 };
    let soft =
        (-0.5 * (distance / spread).powi(2)).exp() * (1.0 - (distance - 6.0).clamp(0.0, 2.0) * 0.5);
    let rim = (-0.5 * (distance / 0.64).powi(2)).exp();
    let alpha = (0.50 * soft + 0.43 * rim).min(1.0);
    let channel = |i: usize| {
        let base = f32::from(halo[i]);
        ((base + (f32::from(core[i]) - base) * rim) * alpha).round() as u8
    };
    [
        channel(2),
        channel(1),
        channel(0),
        (alpha * 255.0).round() as u8,
    ]
}

const PAD: u32 = HALO as u32 * SCALE;
const CASE_SLICE: u32 = PAD + CASE_RADIUS * SCALE;
const CASE_DIMENSION: u32 = 2 * CASE_SLICE + 4 * SCALE;
const CASE_INFO: TextureInfo = TextureInfo {
    width: CASE_DIMENSION,
    height: CASE_DIMENSION,
    padding: PAD,
    slice: CASE_SLICE,
};
const MOUSE_INFO: TextureInfo = TextureInfo {
    width: mouse_preview::WIDTH as u32 * SCALE + 2 * PAD,
    height: mouse_preview::HEIGHT as u32 * SCALE + 2 * PAD,
    padding: PAD,
    slice: 0,
};

fn case_texture() -> Vec<u8> {
    let center = CASE_DIMENSION as f32 * 0.5;
    let corner = center - CASE_SLICE as f32;
    (0..CASE_DIMENSION)
        .flat_map(|y| {
            (0..CASE_DIMENSION).flat_map(move |x| {
                let dx = (x as f32 + 0.5 - center).abs() - corner;
                let dy = (y as f32 + 0.5 - center).abs() - corner;
                let d = (dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0)) / SCALE as f32
                    - CASE_RADIUS as f32;
                pixel(d, [255, 104, 13], [255, 180, 85])
            })
        })
        .collect()
}

// The silhouette mask needs a distance only within the padded glow. A pair
// of chamfer sweeps avoids scanning neighboring pixels for every output pixel.
fn edge_distances(mask: &[u8], width: usize, height: usize) -> Vec<u16> {
    const FAR: u16 = 512;
    let stride = width as isize;
    let mut distance = vec![FAR; width * height];
    for y in 1..height - 1 {
        for x in 1..width - 1 {
            let i = y * width + x;
            let alpha = mask[i];
            let inside = alpha >= 128;
            if alpha > 0 && alpha < 255 {
                distance[i] =
                    (f32::from(alpha).mul_add(1.0 / 255.0, -0.5).abs() * 16.0).round() as u16;
            } else if [i - 1, i + 1, i - width, i + width]
                .iter()
                .any(|&neighbor| (mask[neighbor] >= 128) != inside)
            {
                distance[i] = 8;
            }
        }
    }
    let spread = |distance: &mut [u16], i: usize, sign: isize| {
        let before = |offset, weight| distance[(i as isize + sign * offset) as usize] + weight;
        let d = distance[i]
            .min(before(-1, 16))
            .min(before(-stride, 16))
            .min(before(-stride - 1, 23))
            .min(before(-stride + 1, 23));
        distance[i] = d;
    };
    for y in 1..height - 1 {
        for x in 1..width - 1 {
            spread(&mut distance, y * width + x, 1);
        }
    }
    for y in (1..height - 1).rev() {
        for x in (1..width - 1).rev() {
            spread(&mut distance, y * width + x, -1);
        }
    }
    distance
}

fn mouse_texture() -> Option<Vec<u8>> {
    let info = MOUSE_INFO;
    let mut mask = Pixmap::new(info.width, info.height)?;
    let mut paint = Paint::default();
    paint.set_color_rgba8(255, 255, 255, 255);
    let scale = SCALE as f32;
    let pad = PAD as f32;
    mask.fill_path(
        &mouse_preview::shell_outline()?,
        &paint,
        FillRule::Winding,
        Transform::from_row(scale, 0.0, 0.0, scale, pad, pad),
        None,
    );
    let alpha: Vec<_> = mask.pixels().iter().map(|p| p.alpha()).collect();
    let distances = edge_distances(&alpha, info.width as usize, info.height as usize);
    let lookup = |sign: f32| {
        (0..(16 * PAD))
            .map(|distance| {
                let d = sign * distance as f32 / (16.0 * scale);
                pixel(d, [18, 123, 255], [101, 193, 255])
            })
            .collect::<Vec<_>>()
    };
    let outside = lookup(1.0);
    let inside = lookup(-1.0);
    Some(
        alpha
            .into_iter()
            .zip(distances)
            .flat_map(|(alpha, distance)| {
                let table = if alpha >= 128 { &inside } else { &outside };
                table.get(distance as usize).copied().unwrap_or([0; 4])
            })
            .collect(),
    )
}

/// Shared premultiplied BGRA source for the corners and edges of the keyboard case.
pub fn keyboard_case_glow() -> (TextureInfo, &'static [u8]) {
    static PIXELS: OnceLock<Vec<u8>> = OnceLock::new();
    (CASE_INFO, PIXELS.get_or_init(case_texture))
}

pub fn mouse_glow() -> Option<(TextureInfo, &'static [u8])> {
    static PIXELS: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    Some((MOUSE_INFO, PIXELS.get_or_init(mouse_texture).as_deref()?))
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_preview_glow_bgra_v1(mouse: bool, info: &mut TextureInfo) -> *const u8 {
    if mouse {
        *info = MOUSE_INFO;
        mouse_glow().map_or(std::ptr::null(), |(_, pixels)| pixels.as_ptr())
    } else {
        let (case, pixels) = keyboard_case_glow();
        *info = case;
        pixels.as_ptr()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_retargets_both_layers_without_a_flash_or_idle_animation() {
        let mut state = GlowState::default();
        assert_eq!(halljoy_preview_glow_sample_v1(&state, 0).animating, 0);
        assert!(halljoy_preview_glow_select_v1(&mut state, 1, 1000));
        let partial = halljoy_preview_glow_sample_v1(&state, 1080);
        assert!(partial.keyboard > 0.0 && partial.keyboard < 1.0);
        assert_eq!(partial.mouse, 0.0);
        assert!(halljoy_preview_glow_select_v1(&mut state, MOUSE_GLOW, 1080));
        assert_eq!(
            halljoy_preview_glow_sample_v1(&state, 1080).keyboard,
            partial.keyboard
        );
        let cross = halljoy_preview_glow_sample_v1(&state, 1160);
        assert!(cross.keyboard < partial.keyboard && cross.mouse > 0.0 && cross.animating != 0);
        assert!(halljoy_preview_glow_select_v1(&mut state, 0, 1160));
        assert_eq!(
            halljoy_preview_glow_sample_v1(&state, 1160).mouse,
            cross.mouse
        );
        let hidden = halljoy_preview_glow_sample_v1(&state, 1380);
        assert_eq!(
            (hidden.keyboard, hidden.mouse, hidden.animating),
            (0.0, 0.0, 0)
        );
    }

    #[test]
    fn textures_follow_the_edges_and_the_halo_extends_further_outside() {
        let case = case_texture();
        let stride = CASE_INFO.width as usize;
        assert_eq!(case.len(), stride * stride * 4);
        let row = stride / 2;
        let alpha = |x: usize| case[(row * stride + x) * 4 + 3];
        assert!(alpha(PAD as usize - 4) > alpha(PAD as usize + 3));
        assert!(alpha(PAD as usize - 1) > alpha(PAD as usize - 4));
        assert_eq!(alpha(row), 0);

        let mouse = mouse_texture().unwrap();
        let stride = MOUSE_INFO.width as usize;
        assert_eq!(mouse.len(), stride * MOUSE_INFO.height as usize * 4);
        let row = MOUSE_INFO.height as usize / 2;
        let line = &mouse[row * stride * 4..(row + 1) * stride * 4];
        let edge = (0..stride / 2).max_by_key(|x| line[x * 4 + 3]).unwrap();
        assert!(edge > 4);
        assert!(line[(edge - 4) * 4 + 3] > line[(edge + 4) * 4 + 3]);
        assert_eq!(line[stride / 2 * 4 + 3], 0);
        assert!(
            mouse
                .chunks_exact(4)
                .all(|p| p[..3].iter().all(|&component| component <= p[3]))
        );
    }
}
