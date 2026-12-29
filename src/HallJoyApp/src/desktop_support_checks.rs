//! Verify the actual localized caption metrics and notice policy before
//! startup. This check creates no OS window and accesses no input device.
use super::{caption_width, egui, locale};
use halljoy_mapping::{
    language::LANGUAGES,
    support_advisory::{self as advice, Proof, flags},
    support_banner_layout::{Kind, Metrics, layout_with_save},
    ui_scene::{Rect, scale},
};
use std::io;

pub(crate) fn check() -> io::Result<()> {
    halljoy_mapping::qualification::check_hero()?;
    let tk = halljoy_mapping::rongyuan::wired_profile(4226, 0x3151, 0x5030).and_then(|p| p.layout);
    let known = flags(0, (0x3151, 0x5030), tk, Proof::Stream(4226));
    let shared = flags(0, (0x3151, 0x5030), tk, Proof::Stream(3590));
    let limited = flags(26, (0x28e9, 0x3265), None, Proof::Standard);
    if tk.is_none()
        || known != 0
        || shared != advice::RongYuanStream
        || limited != advice::Mad68DualLimited
        || advice::notice(limited | shared).is_none_or(|n| n.severity != advice::Severity::Limited)
        || flags(38, (0x3434, 0xe30), None, Proof::StockTravel) != advice::KeychronStock
        || flags(38, (0x3434, 0xe30), None, Proof::Standard) != 0
        || flags(41, (0x19f5, 0x6130), None, Proof::Standard) != advice::NuPhy
        || flags(44, (0x19f5, 0x6130), None, Proof::Standard) != 0
    {
        return Err(io::Error::other(
            "native support identity or notice priority",
        ));
    }
    let ctx = egui::Context::default();
    // Exercise both the instant first frame and the faces selected after
    // discovery. Loading the files alone would leave the fallback active.
    super::fonts::initialize(&ctx);
    check_sizes(&ctx, false)?;
    locale::faces::install_fonts(&ctx);
    check_sizes(&ctx, true)
}

fn check_sizes(ctx: &egui::Context, installed: bool) -> io::Result<()> {
    let result = (0..LANGUAGES.len()).try_for_each(|index| {
        locale::use_language(index);
        check_language(ctx, installed, index)
    });
    locale::use_language(0);
    result
}

fn check_language(ctx: &egui::Context, installed: bool, index: usize) -> io::Result<()> {
    let mut active = None;
    locale::faces::apply(ctx, index, &mut active);
    for dpi in [96u32, 120, 144, 192] {
        let mut input = egui::RawInput::default();
        input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(dpi as f32 / 96.);
        let mut check = Ok(());
        let _ = ctx.run(input, |ctx| {
            if installed {
                super::fonts::begin_frame(ctx);
            }
            // Activate the exact word font selected for this frame before measuring.
            locale::faces::apply(ctx, index, &mut active);
            check = buttons(&ctx.layer_painter(egui::LayerId::background()), dpi, index);
        });
        check?;
    }
    Ok(())
}

fn buttons(painter: &egui::Painter, dpi: u32, index: usize) -> io::Result<()> {
    let text = |key| caption_width(painter, locale::tr(key), 16.);
    let [join, copy, log, save, mode, prompt] = [
        "Join Discord",
        "Copy link",
        "Open log",
        "Save log as...",
        "Analog mode",
        "Want to help add support for your analogue keyboard?",
    ]
    .map(text);
    let empty = |r: Rect| r.width() <= 0 || r.height() <= 0;
    for width in [300, 420, 820, 1100].map(|w| scale(dpi, w)) {
        for kind in [Kind::Prompt, Kind::Details, Kind::LogOnly, Kind::ModeAndLog] {
            // The invitation and the hardware review can be closed.
            let dismissible = matches!(kind, Kind::Prompt | Kind::Details);
            let export = matches!(kind, Kind::Details | Kind::LogOnly);
            let (plan, save_rect) = layout_with_save(
                &Metrics {
                    width,
                    dpi,
                    kind,
                    dismissible,
                    show_close: dismissible,
                    show_log: true,
                    join,
                    copy,
                    log,
                    mode,
                    prompt,
                },
                export.then_some(save),
                |title, _| scale(dpi, if title { 28 } else { 20 }),
            );
            let invite = matches!(kind, Kind::Prompt | Kind::Details);
            if empty(plan.close) == dismissible
                || [plan.title, plan.body, plan.qr].iter().any(|r| !empty(plan.close.intersect(*r)))
            {
                return Err(io::Error::other(format!(
                    "support banner close button, language {index}, DPI {dpi}, width {width}, kind {}",
                    kind as u32
                )));
            }
            let mut occupied = vec![plan.close, plan.qr];
            for (rect, required, caption, inset) in [
                (plan.join, invite, join, 24),
                (plan.copy, invite, copy, 24),
                (plan.log, true, log, 24),
                (save_rect, export, save, 24),
                (plan.mode, kind == Kind::ModeAndLog, mode, 38),
            ] {
                if plan.title.bottom > plan.body.top
                    || empty(rect) == required
                    || required
                        && (rect.width() < caption + scale(dpi, inset)
                            || rect.left < 0
                            || rect.right > width
                            || rect.top < 0
                            || rect.bottom >= plan.height
                            || occupied.iter().any(|other| !empty(rect.intersect(*other))))
                {
                    return Err(io::Error::other(format!(
                        "support banner language {index}, DPI {dpi}, width {width}, kind {}, caption {caption}, bounds {rect:?}",
                        kind as u32
                    )));
                }
                if required {
                    occupied.push(rect);
                }
            }
        }
    }
    Ok(())
}

#[test]
fn native_support_and_translated_actions_fit() {
    check().unwrap();
}
