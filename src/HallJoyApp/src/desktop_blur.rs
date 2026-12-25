//! Directional blur of the final composited page strip. The kernel, subpixel
//! offsets, exposure and intermediate sizes are shared across desktop and mobile.
//! There is no blur pass at rest or over the preview, tabs and popups.
use super::egui;
use std::sync::Arc;

#[cfg(not(windows))]
#[path = "desktop_blur_gl.rs"]
pub(crate) mod gl;

pub(super) fn paint(ui: &egui::Ui, bounds: egui::Rect, sigma_px: f32) {
    if !bounds.is_positive() || !sigma_px.is_finite() || sigma_px < 0.5 {
        return;
    }
    let blur = Blur::new(sigma_px);
    #[cfg(windows)]
    let callback = Arc::new(blur);
    #[cfg(not(windows))]
    let callback = Arc::new(gl::callback(blur));
    ui.painter_at(bounds).add(egui::PaintCallback {
        rect: bounds,
        callback,
    });
}

// The first two vectors contain the UV extent / horizontal clamping range
// and the central coefficient / pair count. The other eight hold symmetric
// linear-filtered taps. GLSL vec4[] and D3D constant buffers use this same
// layout. Coordinates refer to texel centres, including the two hard borders.
pub(super) const VECTORS: usize = 10;
pub(super) type Constants = [[f32; 4]; VECTORS];

#[derive(Clone, Copy, Debug, Default)]
struct Kernel {
    center: f32,
    count: usize,
    taps: [[f32; 2]; VECTORS - 2],
}

impl Kernel {
    fn gaussian(sigma: f32) -> Self {
        let mut k = Self {
            center: 1.,
            ..Self::default()
        };
        let radius = (sigma * 3.).ceil() as usize;
        let gaussian = |x: usize| (-0.5 * (x as f32 / sigma).powi(2)).exp();
        let mut sum = 1.;
        for x in (1..=radius).step_by(2) {
            let a = gaussian(x);
            let b = if x < radius { gaussian(x + 1) } else { 0. };
            let weight = a + b;
            // A bilinear lookup between two neighbours integrates their
            // exact Gaussian weights. Only the horizontal coordinate moves.
            k.taps[k.count] = [x as f32 + b / weight, weight];
            k.count += 1;
            sum += 2. * weight;
        }
        k.center /= sum;
        for pair in &mut k.taps[..k.count] {
            pair[1] /= sum;
        }
        k
    }
    fn average(factor: u32) -> Self {
        if factor <= 2 {
            // A two-pixel box is a single sample at their shared edge.
            return Self {
                center: 1.,
                ..Self::default()
            };
        }
        let mut k = Self::default();
        for i in 0..factor / 4 {
            k.taps[i as usize] = [(i * 2 + 1) as f32, 2. / factor as f32];
            k.count += 1;
        }
        k
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Blur {
    factor: u32,
    gaussian: Kernel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pass {
    Reduce,
    Filter,
    Resolve,
}

impl Blur {
    pub(super) fn new(sigma_px: f32) -> Self {
        let sigma = sigma_px.clamp(0.5, 48.);
        // At high speed, narrow ONLY the horizontal axis. Account for the
        // variance of the box and linear reconstruction when choosing sigma.
        let mut factor = 1u32;
        while sigma > 5. * factor as f32 {
            factor *= 2;
        }
        let variance = (factor * factor - 1) as f32 * 0.25;
        Self {
            factor,
            gaussian: Kernel::gaussian((sigma * sigma - variance).sqrt() / factor as f32),
        }
    }
    /// Recover the physical width of the actual filter from its tap weights,
    /// including the fractional texel contribution and the two resampling passes.
    #[cfg(any(windows, test))]
    pub(super) fn measured_sigma(self) -> f32 {
        let mut variance = 0.;
        for [dx, w] in self.gaussian.taps {
            variance += 2. * w * (dx * dx + dx.fract() * (1. - dx.fract()));
        }
        let f = self.factor as f32;
        (variance * f * f + (f * f - 1.) * 0.25).sqrt()
    }
    pub(super) fn reduced_width(self, width: u32) -> u32 {
        width.div_ceil(self.factor)
    }
    pub(super) fn passes(self) -> &'static [Pass] {
        if self.factor == 1 {
            &[Pass::Filter]
        } else {
            &[Pass::Reduce, Pass::Filter, Pass::Resolve]
        }
    }
    pub(super) fn constants(
        self,
        pass: Pass,
        [width, height]: [u32; 2],
        [tw, th]: [u32; 2],
    ) -> Constants {
        let small = self.reduced_width(width);
        let (kernel, active, span) = match pass {
            Pass::Reduce => (
                Kernel::average(self.factor),
                width,
                (small * self.factor) as f32,
            ),
            Pass::Filter => (self.gaussian, small, small as f32),
            Pass::Resolve => (Kernel::average(1), small, width as f32 / self.factor as f32),
        };
        let inv = 1. / tw as f32;
        let mut c = [[0.; 4]; VECTORS];
        c[0] = [
            span * inv,
            height as f32 / th as f32,
            0.5 * inv,
            (active as f32 - 0.5) * inv,
        ];
        c[1] = [kernel.center, kernel.count as f32, 0., 0.];
        for (dst, [offset, weight]) in c[2..].iter_mut().zip(kernel.taps) {
            *dst = [offset * inv, weight, 0., 0.];
        }
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_brightness_and_shutter_width_at_all_speeds() {
        for n in 5..=480 {
            let sigma = n as f32 / 10.;
            let b = Blur::new(sigma);
            let reconstructed = b.measured_sigma();
            assert!(
                (reconstructed - sigma).abs() < 0.04 * sigma + 0.03,
                "{sigma} {reconstructed}"
            );
            for &pass in b.passes() {
                let c = b.constants(pass, [935, 517], [1024, 576]);
                let sum = c[1][0] + 2. * c[2..].iter().map(|p| p[1]).sum::<f32>();
                assert!((sum - 1.).abs() < 1e-5 && c[1][1] <= 8.);
            }
        }
    }
}

// Render a step in the same clip used by the page camera. Sample the full
// boundary and the rows immediately outside, plus a sharp foreground control.
#[cfg(all(test, any(windows, target_os = "linux")))]
pub(crate) mod fixture {
    use super::egui::{Color32, Rect, Ui, pos2};
    pub const WIDTH: u32 = 538;
    pub const HEIGHT: u32 = 165;
    pub const SIGMAS: [f32; 10] = [0., 0.5, 2., 5., 5.1, 10., 11., 22., 48., 0.];
    pub fn draw(ui: &Ui, sigma: f32) {
        let r = |l, t, r, b| Rect::from_min_max(pos2(l, t), pos2(r, b));
        let p = ui.painter();
        p.rect_filled(r(0., 0., WIDTH as f32, HEIGHT as f32), 0., Color32::RED);
        p.rect_filled(r(12., 0., 268., HEIGHT as f32), 0., Color32::BLACK);
        p.rect_filled(r(268., 0., 513., HEIGHT as f32), 0., Color32::WHITE);
        super::paint(ui, r(12., 14., 513., 142.), sigma);
        p.rect_filled(r(265., 52., 274., 61.), 0., Color32::GREEN);
    }
    pub fn verify(sigma: f32, pixel: impl Fn(u32, u32) -> [u8; 4]) {
        assert_eq!(pixel(266, 56), [0, 255, 0, 255]);
        for x in 0..WIDTH {
            let sharp = match x {
                12..268 => [0, 0, 0, 255],
                268..513 => [255; 4],
                _ => [255, 0, 0, 255],
            };
            for y in [13, 142] {
                assert_eq!(pixel(x, y), sharp, "outside ({x},{y})");
            }
            let actual = pixel(x, 75);
            for y in [14, 141] {
                assert_eq!(
                    pixel(x, y),
                    actual,
                    "vertical leakage ({x},{y}) at sigma {sigma}"
                );
            }
            if sigma == 0. || !(12..513).contains(&x) {
                assert_eq!(actual, sharp, "{x} at sigma {sigma}");
            } else {
                let [r, g, b, a] = actual;
                assert_eq!((r, g, a), (b, b, 255));
                if x > 12 {
                    assert!(
                        r >= pixel(x - 1, 75)[0],
                        "non-monotone at {x} sigma {sigma}"
                    );
                }
                // Independent direct convolution, without the render kernel's
                // bilinear-pair packing or horizontal prefilter.
                let radius = (sigma * 3.).ceil() as i32;
                let (mut value, mut sum) = (0., 0.);
                for dx in -radius..=radius {
                    let k = (-0.5 * (dx as f32 / sigma).powi(2)).exp();
                    sum += k;
                    if (x as i32) + dx >= 268 {
                        value += k;
                    }
                }
                let expected = value / sum * 255.;
                let tolerance = if sigma <= 5. { 1.5 } else { 5. };
                assert!(
                    (r as f32 - expected).abs() <= tolerance,
                    "{x} sigma={sigma}: got {r}, expected {expected}"
                );
            }
        }
    }
}
