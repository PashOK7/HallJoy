//! No Fontconfig processes, filesystem reads, or waits for the discovery
//! worker on the window thread. Switch both faces at one frame boundary.
use super::{Captions, Entries, egui};
use halljoy_mapping::ui_text::Typeface;
use std::{cell::Cell, path::PathBuf, sync::OnceLock};

struct Installed {
    regular: Option<Vec<u8>>,
    bold: Option<Vec<u8>>,
}

const PRIMARY: &str = "halljoy-desktop";
static INSTALLED: OnceLock<Installed> = OnceLock::new();
thread_local! {
    static USE_INSTALLED: Cell<bool> = const { Cell::new(false) };
}

fn read_first(candidates: impl Iterator<Item = PathBuf>) -> Option<Vec<u8>> {
    for path in candidates {
        let Ok(file) = std::fs::File::open(path) else {
            continue;
        };
        // A mistaken match must not read an unbounded file into the desktop.
        let Ok(meta) = file.metadata() else { continue };
        const LIMIT: u64 = 32 * 1024 * 1024;
        if !meta.is_file() || meta.len() > LIMIT {
            continue;
        }
        use std::io::Read;
        let mut bytes = Vec::with_capacity(meta.len() as usize);
        if file.take(LIMIT + 1).read_to_end(&mut bytes).is_ok()
            && bytes.len() as u64 <= LIMIT
            && Typeface::from_bytes(&bytes).is_some()
        {
            return Some(bytes);
        }
    }
    None
}

#[cfg(target_os = "macos")]
#[path = "../../HallJoyMac/src/fonts.rs"]
pub(super) mod apple;

#[cfg(target_os = "macos")]
fn find(bold: bool) -> Option<Vec<u8>> {
    let names = if bold {
        ["SegoeUI-Bold", "Arial-BoldMT"]
    } else {
        ["SegoeUI", "ArialMT"]
    };
    read_first(names.into_iter().filter_map(apple::font_file))
}

#[cfg(target_os = "android")]
fn find(bold: bool) -> Option<Vec<u8>> {
    let names = if bold {
        [
            "segoeuib.ttf",
            "SegoeUI-Bold.ttf",
            "Roboto-Bold.ttf",
            "Roboto-Medium.ttf",
            "Roboto-Regular.ttf",
        ]
    } else {
        [
            "segoeui.ttf",
            "SegoeUI.ttf",
            "Roboto-Regular.ttf",
            "NotoSans-Regular.ttf",
            "RobotoStatic-Regular.ttf",
        ]
    };
    read_first(
        names
            .into_iter()
            .map(|name| PathBuf::from("/system/fonts").join(name)),
    )
}

#[cfg(windows)]
fn find(bold: bool) -> Option<Vec<u8>> {
    read_first(crate::os::desktop::ui_fonts(bold))
}

#[cfg(target_os = "linux")]
fn find(bold: bool) -> Option<Vec<u8>> {
    let (query, alternatives) = if bold {
        (
            "Segoe UI:style=Bold",
            [
                "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
                "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
            ],
        )
    } else {
        (
            "Segoe UI,Liberation Sans,DejaVu Sans:style=Regular",
            [
                "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            ],
        )
    };
    let found = std::process::Command::new("fc-match")
        .args(["--format=%{file}", query])
        .output()
        .ok()
        .filter(|value| value.status.success())
        .and_then(|value| String::from_utf8(value.stdout).ok())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    read_first(found.into_iter().chain(alternatives.map(PathBuf::from)))
}

// Only the font worker calls this. OnceLock::get on the window thread never
// waits for this initializer, even if a font directory is slow or offline.
pub(super) fn discover() -> Option<&'static [u8]> {
    INSTALLED
        .get_or_init(|| Installed {
            regular: find(false),
            bold: find(true),
        })
        .regular
        .as_deref()
}

// Original Microsoft Selawik 1.01, SIL OFL 1.1. See ../fonts/README.md.
// Own the bytes in one named allocation. A const slice let separate codegen
// units embed the same 44 KiB for the atlas and the mask renderer.
static SELAWIK: [u8; include_bytes!("../fonts/selawk.ttf").len()] =
    *include_bytes!("../fonts/selawk.ttf");

/// The keyboard uses the glyph atlas to batch all of its labels. Its Latin
/// primary must agree with the separate masks used by compact controls.
/// Keep any system substitute immediately after Selawik for missing scripts.
pub(super) fn proportional_fonts(system: Option<&'static [u8]>) -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    let mut prepend = |name: &str, data: &'static [u8]| {
        fonts.font_data.insert(
            name.to_owned(),
            std::sync::Arc::new(egui::FontData::from_static(data)),
        );
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, name.to_owned());
    };
    if let Some(bytes) = system {
        prepend(PRIMARY, bytes);
        if Typeface::from_bytes(bytes).is_some_and(|font| font.matches_face("Segoe UI", false)) {
            return fonts;
        }
    }
    prepend("halljoy-selawik", &SELAWIK);
    fonts
}

/// Center a one-line Latin key caption on the same baseline as the original
/// Windows painter. egui rounds the line height and baseline independently
/// to physical pixels. A fixed offset fails on odd heights or fractional DPI.
fn key_origin(galley: &egui::Galley, center: egui::Pos2, em: f32, pixels: f32) -> egui::Pos2 {
    use egui::emath::GuiRounding;
    use halljoy_mapping::ui_text::{DESKTOP_ASCENT, DESKTOP_DESCENT};

    let mut origin = egui::Align2::CENTER_CENTER
        .anchor_size(center, galley.size())
        .min;
    if galley.rows.len() == 1
        && let Some(first) = galley.rows[0].glyphs.first()
        && galley.text().is_ascii()
    {
        let ascent = (em * DESKTOP_ASCENT).round_ui();
        let descent = (em * DESKTOP_DESCENT).round_ui();
        let height = ascent - descent;
        // Segoe UI retains the exact position returned by the normal painter.
        if first.font_height != height || first.font_ascent != ascent {
            let row = height.round_to_pixels(pixels);
            let baseline = (ascent + (row - height)).round_to_pixels(pixels);
            // Snap the reference top before adding the integral-pixel
            // translation. Combining these first loses ties at 125% DPI.
            let top = (center.y - 0.5 * row.round_ui()).round_to_pixels(pixels);
            origin.y = top + (baseline - first.pos.y);
        }
    }
    origin
}

pub(super) fn paint_key_label(
    painter: &egui::Painter,
    rect: egui::Rect,
    text: &str,
    em: f32,
    pixels: f32,
) {
    let color = egui::Color32::from_gray(235);
    let galley = painter.layout_no_wrap(text.to_owned(), egui::FontId::proportional(em), color);
    let origin = key_origin(&galley, rect.center(), em, pixels);
    painter.with_clip_rect(rect).galley(origin, galley, color);
}

// These masks are usable immediately, before the first OS font lookup.
fn fallback(bold: bool) -> Option<&'static Typeface<'static>> {
    static REGULAR: OnceLock<Option<Typeface<'static>>> = OnceLock::new();
    static BOLD: OnceLock<Option<Typeface<'static>>> = OnceLock::new();
    if bold {
        BOLD.get_or_init(|| Typeface::from_bytes(include_bytes!("../fonts/selawkb.ttf")))
            .as_ref()
    } else {
        REGULAR
            .get_or_init(|| {
                Typeface::from_bytes(&SELAWIK)
                    .map(Typeface::with_desktop_line_box)
                    .map(Typeface::with_desktop_spacing)
            })
            .as_ref()
    }
}

struct CaptionFace {
    font: Typeface<'static>,
    reference: bool,
}

impl CaptionFace {
    fn from_bytes(bytes: &'static [u8]) -> Option<Self> {
        let font = Typeface::from_bytes(bytes)?.with_desktop_spacing();
        Some(Self {
            reference: font.matches_face("Segoe UI", false),
            font,
        })
    }

    fn for_text(&self, text: &str) -> &Typeface<'static> {
        if self.reference {
            return &self.font;
        }
        // Keep a translated label in one face. Selawik covers the English
        // controls. Localized text outside its repertoire keeps OS fallback.
        if let Some(substitute) = fallback(false)
            && (text.is_ascii() || substitute.covers_caption(text))
        {
            return substitute;
        }
        &self.font
    }
}

pub(super) fn caption_font(text: &str) -> Option<&'static Typeface<'static>> {
    static FACE: OnceLock<Option<CaptionFace>> = OnceLock::new();
    if USE_INSTALLED.get()
        && let Some(face) =
            FACE.get_or_init(|| CaptionFace::from_bytes(INSTALLED.get()?.regular.as_deref()?))
    {
        return Some(face.for_text(text));
    }
    fallback(false)
}

pub(super) fn gamepad_icon_font() -> Option<&'static Typeface<'static>> {
    static FACE: OnceLock<Option<Typeface<'static>>> = OnceLock::new();
    if USE_INSTALLED.get()
        && let Some(font) = FACE.get_or_init(|| {
            Typeface::from_bytes(INSTALLED.get()?.bold.as_deref()?)
                .filter(|font| font.matches_face("Segoe UI", true))
        })
    {
        return Some(font);
    }
    fallback(true)
}

pub(super) fn texture_cache(animated: bool) -> egui::Id {
    egui::Id::new(("halljoy-gamepad-textures", animated))
}
pub(super) fn caption_cache() -> egui::Id {
    egui::Id::new("halljoy-caption-masks")
}

fn activate(ctx: &egui::Context, ready: bool) {
    if !ready || USE_INSTALLED.replace(true) {
        return;
    }
    ctx.data_mut(|data| data.remove::<Captions>(caption_cache()));
    forget_controls(ctx);
}

/// Drop control images whose final pixels are out of date.
pub(super) fn forget_controls(ctx: &egui::Context) {
    ctx.data_mut(|data| {
        for animated in [false, true] {
            data.remove::<Entries>(texture_cache(animated));
        }
    });
}

pub(super) fn initialize(ctx: &egui::Context) {
    // A restarted activity may reuse a UI thread with a new atlas.
    USE_INSTALLED.set(false);
    ctx.set_fonts(proportional_fonts(None));
}

pub(super) fn begin_frame(ctx: &egui::Context) {
    if USE_INSTALLED.get() {
        return;
    }
    if let Some(installed) = INSTALLED.get() {
        begin_with(ctx, installed);
    }
}

fn begin_with(ctx: &egui::Context, installed: &Installed) {
    // Discovery completes before the regional lookups. Even then, set_fonts
    // takes effect at the start of the next pass. Switch cached masks only
    // when the keyboard can use the same face. No atlas lookup after handoff.
    let ready = if installed.regular.is_some() {
        ctx.fonts(|fonts| fonts.definitions().font_data.contains_key(PRIMARY))
    } else {
        installed.bold.is_some()
    };
    activate(ctx, ready);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_faces_keep_the_reference_line_and_all_control_labels() {
        let regular = fallback(false).unwrap();
        let bold = fallback(true).unwrap();
        assert!(regular.matches_face("Selawik", false));
        assert!(bold.matches_face("Selawik", true));
        assert!(!regular.matches_face("Selawik", true));
        assert!(!bold.matches_face("Segoe UI", true));
        assert!(regular.covers_caption("LMB RMB X1 X2 W+ W- MMB Esc Home End Ctrl Alt Shift"));
        assert!(bold.covers_caption("ABXY L R LT RT LB RB"));
        for (height, em) in [(40, 13.), (32, 16.), (50, 24.), (72, 32.)] {
            let mask = regular
                .caption_mask("E", [48, height], em, super::super::FIT_CAPTION)
                .unwrap();
            let bottom = mask
                .data()
                .chunks_exact(48 * 4)
                .rposition(|row| row.iter().any(|&v| v != 0))
                .unwrap()
                + 1;
            let baseline = ((height as f32 + 1696. / 2048. * em) * 0.5).round();
            assert_eq!(bottom as f32, baseline, "{height} {em}");
        }
        assert_eq!(regular.fitted_caption_em("I", [40, 12], 16.), Some(9.));
    }

    #[test]
    fn a_substituted_system_face_is_used_only_for_missing_scripts() {
        let unrelated = CaptionFace::from_bytes(include_bytes!("../fonts/selawkb.ttf")).unwrap();
        assert!(!unrelated.reference);
        assert!(std::ptr::eq(
            unrelated.for_text("LMB"),
            fallback(false).unwrap()
        ));
        assert!(std::ptr::eq(
            unrelated.for_text("Клавиша L"),
            &unrelated.font
        ));
        let reference = CaptionFace {
            reference: true,
            ..unrelated
        };
        assert!(std::ptr::eq(reference.for_text("Ctrl"), &reference.font));
    }

    #[cfg(windows)]
    #[test]
    fn other_segoe_weights_are_not_regular_or_bold_substitutes() {
        let Some(root) = std::env::var_os("WINDIR") else {
            return;
        };
        let dir = std::path::Path::new(&root).join("Fonts");
        let mut rejected = 0;
        for file in ["segoeuil.ttf", "segoeuisl.ttf", "seguisb.ttf", "seguibl.ttf"] {
            let Ok(bytes) = std::fs::read(dir.join(file)) else {
                continue;
            };
            let face = Typeface::from_bytes(&bytes).unwrap();
            assert!(!face.matches_face("Segoe UI", false), "{file}");
            assert!(!face.matches_face("Segoe UI", true), "{file}");
            rejected += 1;
        }
        println!("SEGOE_WEIGHT_CHECK rejected={rejected}");
    }

    #[cfg(windows)]
    #[test]
    fn installed_reference_keeps_its_original_metrics_and_pixels() {
        use super::super::FIT_CAPTION;
        let Some(bytes) = find(false) else { return };
        let face = Typeface::from_bytes(&bytes).unwrap();
        if !face.matches_face("Segoe UI", false) {
            return;
        }
        let expected = face.with_desktop_spacing();
        discover();
        let selected =
            CaptionFace::from_bytes(INSTALLED.get().unwrap().regular.as_deref().unwrap()).unwrap();
        assert!(selected.reference);
        for text in ["LMB", "Ctrl", "Alt", "Применить"] {
            let next = selected.for_text(text);
            for size in [[14, 11], [54, 25], [128, 40]] {
                let em = expected.fitted_caption_em(text, size, 16.).unwrap();
                assert_eq!(Some(em), next.fitted_caption_em(text, size, 16.));
                assert_eq!(
                    expected
                        .caption_mask(text, size, em, FIT_CAPTION)
                        .unwrap()
                        .data(),
                    next.caption_mask(text, size, em, FIT_CAPTION)
                        .unwrap()
                        .data()
                );
            }
        }
        if let Some(bold) = INSTALLED.get().unwrap().bold.as_deref() {
            assert!(
                Typeface::from_bytes(bold)
                    .unwrap()
                    .matches_face("Segoe UI", true)
            );
        }
    }

    #[test]
    fn atlas_keeps_the_same_substitute_before_and_after_font_discovery() {
        let primary = egui::FontFamily::Proportional;
        let first = proportional_fonts(None);
        assert_eq!(first.families[&primary][0], "halljoy-selawik");
        let later = proportional_fonts(Some(include_bytes!("../fonts/selawkb.ttf")));
        assert_eq!(
            &later.families[&primary][..2],
            &["halljoy-selawik", "halljoy-desktop"]
        );
        let ctx = egui::Context::default();
        for stage in [first, later] {
            ctx.set_fonts(stage);
            let _ = ctx.run(Default::default(), |ctx| {
                let galley = ctx.debug_painter().layout_no_wrap(
                    "Esc".to_owned(),
                    egui::FontId::proportional(13.),
                    egui::Color32::WHITE,
                );
                let origin = key_origin(&galley, egui::pos2(51., 34.), 13., 1.);
                // At 1x the reference line is 17px high. Its top is snapped
                // to 26 (34 - 17/2), and its baseline sits 14px below that.
                assert_eq!(origin.y + galley.rows[0].glyphs[0].pos.y, 40.);
            });
        }
    }

    #[cfg(windows)]
    #[test]
    fn key_atlas_matches_native_baselines_at_fractional_scale() {
        use egui::emath::GuiRounding;
        let Some(bytes) = discover() else { return };
        if !Typeface::from_bytes(bytes)
            .unwrap()
            .matches_face("Segoe UI", false)
        {
            return;
        }
        let installed = proportional_fonts(Some(bytes));
        assert_eq!(
            installed.families[&egui::FontFamily::Proportional][0],
            "halljoy-desktop"
        );
        let native = egui::Context::default();
        native.set_fonts(installed);
        let substitute = egui::Context::default();
        substitute.set_fonts(proportional_fonts(None));
        for pixels in [1., 1.25, 1.5, 1.75, 2., 2.5] {
            let positions = |ctx: &egui::Context, original| {
                let mut out = Vec::new();
                let mut input = egui::RawInput::default();
                input
                    .viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(pixels);
                let _ = ctx.run(input, |ctx| {
                    assert_eq!(ctx.pixels_per_point(), pixels);
                    out.clear();
                    for px in 6..=34 {
                        let em = px as f32 / pixels;
                        let galley = ctx.debug_painter().layout_no_wrap(
                            "Esc".to_owned(),
                            egui::FontId::proportional(em),
                            egui::Color32::WHITE,
                        );
                        for y in [34.0, 34.5] {
                            let center = egui::pos2(51., y / pixels);
                            let normal = egui::Align2::CENTER_CENTER
                                .anchor_size(center, galley.size())
                                .min;
                            let origin = key_origin(&galley, center, em, pixels);
                            if original {
                                assert_eq!(normal, origin);
                            }
                            let baseline =
                                origin.y.round_to_pixels(pixels) + galley.rows[0].glyphs[0].pos.y;
                            out.push(((baseline * pixels).round() as i32, galley.size().x));
                        }
                    }
                });
                out
            };
            let target = positions(&native, true);
            let actual = positions(&substitute, false);
            assert_eq!(target.len(), 58);
            for (i, (a, b)) in target.iter().zip(actual).enumerate() {
                assert_eq!(*a, b, "scale {pixels}, em {}px, half {}", i / 2 + 6, i % 2);
            }
        }
    }

    #[test]
    fn caption_and_icon_handoff_uses_the_active_atlas() {
        let ctx = egui::Context::default();
        USE_INSTALLED.set(true);
        initialize(&ctx);
        assert!(!USE_INSTALLED.get());
        let mut observations = Vec::new();
        // Simulate the OS returning a usable face before the separate CJK
        // lookup finishes. set_fonts queues the replacement for the next pass.
        let installed = Installed {
            regular: Some(SELAWIK.to_vec()),
            bold: None,
        };
        for frame in 0..3 {
            let _ = ctx.run(Default::default(), |ctx| {
                if frame == 1 {
                    ctx.set_fonts(proportional_fonts(Some(&SELAWIK)));
                }
                begin_with(ctx, &installed);
                let current = ctx.fonts(|fonts| {
                    fonts.definitions().font_data.contains_key("halljoy-desktop")
                });
                observations.push((current, USE_INSTALLED.get()));
            });
        }
        USE_INSTALLED.set(false);
        assert_eq!(observations, [(false, false), (false, false), (true, true)]);
    }

    #[test]
    fn font_handoff_discards_temporary_masks_once() {
        let ctx = egui::Context::default();
        USE_INSTALLED.set(false);
        assert!(caption_font("LMB").is_some() && gamepad_icon_font().is_some());
        let mark = || {
            ctx.data_mut(|data| {
                data.insert_temp(caption_cache(), Captions::default());
                for a in [true, false] {
                    data.insert_temp(texture_cache(a), Entries::default());
                }
            })
        };
        let check = |present| {
            ctx.data(|data| {
                assert_eq!(
                    data.get_temp::<Captions>(caption_cache()).is_some(),
                    present
                );
                for a in [true, false] {
                    assert_eq!(
                        data.get_temp::<Entries>(texture_cache(a)).is_some(),
                        present
                    );
                }
            })
        };
        mark();
        activate(&ctx, false);
        check(true);
        activate(&ctx, true);
        check(false);
        mark();
        activate(&ctx, true);
        check(true);
        USE_INSTALLED.set(false);
    }
}
