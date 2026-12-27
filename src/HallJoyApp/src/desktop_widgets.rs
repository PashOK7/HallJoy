//! Labels and controls use the same proportional font atlas as the navigation strip.
//! Text entry stays with the platform host for selection, clipboard and IME.
use super::*;
pub(super) const TEXT: Color32 = color32(halljoy_mapping::ui_palette::TEXT);
pub(super) const MUTED: Color32 = color32(halljoy_mapping::ui_palette::MUTED);
pub(super) fn measure(ui: &egui::Ui, text: &str) -> f32 {
    caption_width(ui.painter(), text, 14.) as f32 / ui.ctx().pixels_per_point()
}
pub(super) fn caption(ui: &egui::Ui, rect: Rect, text: &str) {
    paint_caption(ui.painter(), rect, text, 14., TEXT, LEFT_CAPTION);
}
pub(super) fn label(ui: &mut egui::Ui, text: impl AsRef<str>) {
    ink_label(ui, text, TEXT);
}
pub(super) fn ink_label(ui: &mut egui::Ui, text: impl AsRef<str>, ink: Color32) {
    let text = text.as_ref();
    let width = measure(ui, text);
    let limit = ui.max_rect().width().max(1.);
    if width > limit || text.contains('\n') {
        let paragraph=lettering::Paragraph::new(ui.painter(),text,ink,limit);
        let (_,rect)=ui.allocate_space(paragraph.size());
        paragraph.paint(ui.painter(),rect.min,ink);
    } else {
        let (_, rect) = ui.allocate_space(Vec2::new(width + 1., 20.));
        paint_caption(ui.painter(), rect, text, 14., ink, LEFT_CAPTION);
    }
}
pub(super) fn row(ui: &mut egui::Ui, height: f32) -> Rect {
    let (_, r) = ui.allocate_space(Vec2::new(ui.available_width(), height));
    r
}
// Page snapshots cannot accept input. They retain the normal paint state.
pub(super) fn paint_enabled(ui: &egui::Ui) -> bool {
    ui.is_enabled() || (ui.opacity() == 1. && ui.layer_id().order == egui::Order::Background
        && (0..Tab::ALL.len()).any(|i| ui.layer_id() == viewport::capture_layer(i)))
}

pub(super) fn button(ui: &egui::Ui, rect: Rect, id: &str, label: &str, enabled: bool) -> bool {
    let draw_enabled = enabled && paint_enabled(ui);
    let enabled = enabled && ui.is_enabled();
    let response = ui.interact(
        rect,
        ui.id().with(id),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    if ui.is_rect_visible(rect) {
        paint_remap_texture(
            ui.painter(),
            rect,
            GamepadTexture::Button {
                hot: enabled && response.hovered(),
                pressed: enabled && response.is_pointer_button_down_on(),
                enabled: draw_enabled,
            },
        );
        paint_caption(
            ui.painter(),
            rect.shrink2(Vec2::new(4., 0.)),
            label,
            14.,
            if draw_enabled { TEXT } else { MUTED },
            CENTER_CAPTION,
        );
    }
    enabled && response.clicked()
}
pub(super) fn stick(ui: &mut egui::Ui, axes: [f32; 2]) {
    let [x, y] = axes;
    let width = ui.available_width().min(420.);
    let (_, outer) = ui.allocate_space(Vec2::new(width, 228.));
    if !ui.is_rect_visible(outer) {
        return;
    }
    let painter = ui.painter();
    let pixel = 1. / ui.ctx().pixels_per_point();
    painter.rect(
        outer,
        10.,
        PANEL,
        Stroke::new(pixel, BORDER),
        egui::StrokeKind::Inside,
    );
    let title = Rect::from_min_size(outer.min + Vec2::new(10., 4.), Vec2::new(width - 20., 20.));
    paint_caption(
        painter,
        title,
        tr("Mouse-to-stick preview"),
        14.,
        MUTED,
        LEFT_CAPTION,
    );
    let px = |x: f32| (x / pixel).round() as i32;
    let plot = settings_ui::halljoy_mouse_plot_v1(
        px(96.) as u32, px(outer.width()), px(outer.height()), x, y,
    );
    let center = outer.min + Vec2::new(plot.cx, plot.cy) * pixel;
    let radius = plot.radius * pixel;
    let grid = Rect::from_center_size(center, Vec2::splat(radius * 2.));
    let line = Stroke::new(pixel, Color32::from_rgba_unmultiplied(70, 70, 70, 150));
    painter.rect_stroke(grid, 0., line, egui::StrokeKind::Middle);
    painter.line_segment([grid.left_center(), grid.right_center()], line);
    painter.line_segment([grid.center_top(), grid.center_bottom()], line);
    let blue = Color32::from_rgba_unmultiplied(90, 180, 255, 235);
    let dot = outer.min + Vec2::new(plot.x, plot.y) * pixel;
    painter.line_segment([center, dot], Stroke::new(1.8 * pixel, blue));
    painter.circle_filled(center, 3. * pixel, TEXT);
    painter.circle_filled(dot, 4. * pixel, blue);
    let value = tr("Stick output: X %.2f  Y %.2f")
        .replacen("%.2f", &format!("{x:.2}"), 1)
        .replace("%.2f", &format!("{y:.2}"));
    let bounds = Rect::from_min_size(
        pos(outer.left() + 10., outer.bottom() - 26.),
        Vec2::new(width - 20., 16.),
    );
    paint_caption(painter, bounds, &value, 14., MUTED, LEFT_CAPTION);
}

pub(super) struct CommunityText {
    body: &'static str,
    wrapped: Option<std::sync::Arc<egui::Galley>>,
    body_height: f32,
}

impl CommunityText {
    pub(super) fn layout(ui: &egui::Ui, page: &SettingsPage, width: i32) -> Self {
        let body = tr("Get help, share feedback and follow updates.");
        let wrapped = (caption_width(ui.painter(), body, 14.) > width).then(|| {
            ui.painter().layout(body.to_owned(), egui::FontId::proportional(14.), MUTED,
                width.max(1) as f32 / page.pixels)
        });
        let body_height = wrapped.as_ref().map_or(16., |lines| lines.size().y);
        Self { body, wrapped, body_height }
    }

    pub(super) fn height(&self) -> f32 { 16. + 6. + self.body_height }
}

pub(super) fn community(ui: &mut egui::Ui, page:&SettingsPage, plan:&settings_ui::Global, text: CommunityText) {
    let title = tr("HallJoy on Discord");
    let join = tr("Join Discord");
    let outer = page.at(plan.community);
    let button = page.at(plan.join);
    let stacked = button.left() < outer.left() + 20.;
    let text_w = plan.text_width as f32 / page.pixels;
    let text_h = text.height();
    let h = outer.height();
    let pp = 1. / ui.ctx().pixels_per_point();
    ui.painter().rect(
        outer,
        7.,
        BACKGROUND,
        Stroke::new(pp, Color32::from_rgb(66, 73, 96)),
        egui::StrokeKind::Inside,
    );
    let area = Rect::from_min_size(
        outer.min + Vec2::new(14., if stacked { 12. } else { (h - text_h) / 2. }),
        Vec2::new(text_w, 16.),
    );
    caption(ui, area, title);
    let at = area.left_bottom() + Vec2::new(0., 6.);
    if let Some(lines) = text.wrapped {
        ui.painter().galley(at, lines, MUTED);
    } else {
        let body = Rect::from_min_size(at, Vec2::new(text_w, text.body_height));
        paint_caption(ui.painter(), body, text.body, 14., MUTED, LEFT_CAPTION);
    }
    let response = ui
        .interact(button, ui.id().with("community"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let fill = if response.is_pointer_button_down_on() {
        Color32::from_rgb(60, 67, 132)
    } else if response.hovered() {
        Color32::from_rgb(85, 94, 181)
    } else {
        Color32::from_rgb(70, 78, 154)
    };
    themes::keep_original(ui, |painter| {
        painter.rect(
            button,
            4.,
            fill,
            Stroke::new(pp, Color32::from_rgb(111, 122, 214)),
            egui::StrokeKind::Inside,
        );
        paint_caption(
            painter,
            button,
            join,
            14.,
            Color32::from_rgb(245, 246, 255),
            CENTER_CAPTION,
        );
    });
    if response.clicked() {
        links::invite(ui.ctx());
    }
}

pub(super) fn fixed_button(ui: &mut egui::Ui, key: &str, minimum: f32, height: f32) -> bool {
    let title = tr(key);
    let w = (measure(ui, title) + 20.)
        .max(minimum)
        .min(ui.max_rect().width());
    let (_, bounds) = ui.allocate_space(Vec2::new(w, height));
    button(ui, bounds, key, title, true)
}

#[test]
fn transition_preserves_paint_without_enabling_input() {
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            assert!(paint_enabled(ui));
            let inactive = ui.new_child(egui::UiBuilder::new().disabled());
            assert!(!paint_enabled(&inactive));
            let mut capture = ui.new_child(egui::UiBuilder::new()
                .layer_id(viewport::capture_layer(0)).disabled());
            capture.set_opacity(1.);
            assert!(!capture.is_enabled());
            assert!(paint_enabled(&capture));
        });
    });
}
