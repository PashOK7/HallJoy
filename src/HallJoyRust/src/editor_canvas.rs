//! Layout editor camera and pixel coverage shared by both desktop hosts.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub scale: f32,
    pub x: f32,
    pub y: f32,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_editor_fit(width: f32, height: f32, w: f32, h: f32) -> View {
    let scale = ((w - 32.) / width.max(1.))
        .min((h - 32.) / height.max(1.))
        .clamp(0.05, 64.);
    View {
        scale,
        x: (w - width * scale) / 2.,
        y: (h - height * scale) / 2.,
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_editor_zoom(v: View, x: f32, y: f32, factor: f32) -> View {
    if !v.scale.is_finite() || v.scale <= 0. || !factor.is_finite() {
        return v;
    }
    let scale = (v.scale * factor).clamp(0.05, 64.);
    View {
        scale,
        x: x - (x - v.x) * scale / v.scale,
        y: y - (y - v.y) * scale / v.scale,
    }
}
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub major: i32,
    pub minor: f32,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_editor_grid_style(scale: f32) -> Grid {
    let mut major = 5;
    while major < 3125 && (major as f32) * scale < 4. {
        major *= 5;
    }
    Grid {
        major,
        minor: ((scale - 1.5) / 1.5).clamp(0., 1.),
    }
}
fn axis(length: usize, origin: f32, scale: f32, g: Grid) -> Vec<u8> {
    let mut weights = vec![0f32; length];
    let mut draw = |stride: i32, thickness: f32, alpha: f32| {
        let spacing = stride as f32 * scale;
        let first = ((-1. - origin) / spacing).ceil() as i32;
        let last = ((length as f32 + 1. - origin) / spacing).floor() as i32;
        for i in first..=last {
            if stride == 1 && i % g.major == 0 {
                continue;
            }
            let center = origin + i as f32 * spacing;
            let lo = center - thickness / 2.;
            let hi = center + thickness / 2.;
            let start = lo.floor().max(0.) as usize;
            let end = (hi.floor() as i32).min(length as i32 - 1);
            for j in start as i32..=end {
                let x = j as f32;
                let amount = (hi.min(x + 1.) - lo.max(x)).max(0.) * alpha;
                let old = &mut weights[j as usize];
                *old = 1. - (1. - *old) * (1. - amount);
            }
        }
    };
    if g.minor > 0. {
        draw(1, 0.7, (36. * g.minor).round() / 255.)
    }
    draw(g.major, 1.1, 85. / 255.);
    weights
        .into_iter()
        .map(|value| (value * 255.).round() as u8)
        .collect()
}
fn color(x: u8, y: u8) -> u32 {
    let a = 1. - (1. - x as f32 / 255.) * (1. - y as f32 / 255.);
    let rg = (28. + 72. * a + 0.5) as u32;
    let b = (30. + 80. * a + 0.5) as u32;
    0xff000000 | (rg << 16) | (rg << 8) | b
}
pub fn raster(pixels: &mut [u32], width: usize, height: usize, v: View, g: Grid) -> bool {
    if !(1..=32768).contains(&width)
        || !(1..=32768).contains(&height)
        || width * height > pixels.len()
        || !(0.01..=512.).contains(&v.scale)
        || !(2..=3125).contains(&g.major)
        || !(0.0..=1.0).contains(&g.minor)
        || !v.x.is_finite()
        || !v.y.is_finite()
    {
        return false;
    }
    let x = axis(width, v.x, v.scale, g);
    let y = axis(height, v.y, v.scale, g);
    // Reuse completed scanlines at equal coverage. Subpixel bands repeat often.
    let mut first = [None; 256];
    for (row, &a) in y.iter().enumerate() {
        let offset = row * width;
        if let Some(source) = first[a as usize] {
            pixels.copy_within(source..source + width, offset);
        } else {
            first[a as usize] = Some(offset);
            for (dst, &b) in pixels[offset..offset + width].iter_mut().zip(&x) {
                *dst = color(b, a);
            }
        }
    }
    true
}
/// # Safety
/// Caller supplies count writable u32 pixels, exclusively held until return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_editor_grid(
    pixels: *mut u32,
    count: usize,
    w: i32,
    h: i32,
    v: View,
    g: Grid,
) -> u32 {
    if pixels.is_null()
        || !pixels.is_aligned()
        || !(1..=32768).contains(&w)
        || !(1..=32768).contains(&h)
    {
        return 0;
    }
    let n = w as usize * h as usize;
    if count < n || n > isize::MAX as usize / 4 {
        return 0;
    }
    // SAFETY: checked the dimensions and capacity against the caller's contract.
    raster(
        unsafe { std::slice::from_raw_parts_mut(pixels, n) },
        w as usize,
        h as usize,
        v,
        g,
    ) as u32
}
#[cfg(test)]
mod tests {
    use super::*;
    // Golden hashes computed from the original Windows EditorGrid::Get.
    #[test]
    fn matches_windows_grid_pixels() {
        for (w, h, scale, x, y, major, minor, expected) in [
            (64, 48, 2., -3., -7., 5, 0.4, 3872506170890562816u64),
            (251, 187, 0.625, 9.25, 16.125, 25, 0., 14348009818511302425),
            (487, 502, 3.75, -311.1, 151.25, 5, 1., 1492818531239456020),
            (701, 218, 1.975, 23.17, -90., 5, 0.33, 7138001074225057348),
        ] {
            let mut pixels = vec![0; w * h];
            assert!(raster(
                &mut pixels,
                w,
                h,
                View { scale, x, y },
                Grid { major, minor }
            ));
            assert_eq!(
                pixels
                    .iter()
                    .fold(0u64, |sum, &v| sum.wrapping_mul(31).wrapping_add(v as u64)),
                expected
            );
        }
    }
    #[test]
    fn coverage_tracks_pan_and_clips_partial_lines() {
        let v = View {
            x: -3.,
            y: -7.,
            scale: 2.,
        };
        let g = Grid {
            major: 5,
            minor: 0.4,
        };
        let mut a = [0; 64 * 48];
        let mut b = a;
        assert!(raster(&mut a, 64, 48, v, g));
        assert!(raster(&mut b, 64, 48, View { x: -2., ..v }, g));
        for (row, shifted) in a.chunks(64).zip(b.chunks(64)) {
            assert_eq!(&row[..63], &shifted[1..]);
        }
        assert!(a.iter().all(|pixel| pixel >> 24 == 255));
        assert!(!raster(&mut a, 65, 48, v, g));
        assert!(!raster(
            &mut a,
            64,
            48,
            View {
                scale: f32::NAN,
                ..v
            },
            g
        ));
    }
    #[test]
    fn zoom_keeps_pivot_in_model_space() {
        let v = halljoy_editor_fit(110., 80., 510., 380.);
        for factor in [0.0001, 1.15, 500.] {
            let next = halljoy_editor_zoom(v, 80., 30., factor);
            assert!(((80. - v.x) / v.scale - (80. - next.x) / next.scale).abs() < 0.001);
            assert!(((30. - v.y) / v.scale - (30. - next.y) / next.scale).abs() < 0.001);
        }
    }
}
