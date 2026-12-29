//! Apply the selected theme to finished frames.
//!
//! Widgets keep drawing the original colors. Shapes and shared images are
//! translated once, just before they reach the renderer, so tabs, popups and
//! the layout editor change together. Classic frames pass through untouched.
use super::*;
use egui::Shape;
use halljoy_mapping::ui_themes::{self, THEMES};
use std::cell::Cell;
use std::sync::Arc;

thread_local! {
    // Each desktop owns its UI thread, like the interface language.
    static CURRENT: Cell<usize> = const { Cell::new(0) };
}

/// Images that contain final interface colors. Font masks are tinted by their
/// shapes; color pickers and application icons must keep their own colors.
const IMAGES: [&str; 6] = [
    "HallJoy control",
    "HallJoy slider",
    "HallJoy layout grid",
    "HallJoy response gradient",
    "HallJoy mouse contour",
    "HallJoy mouse glow",
];

/// Keep the colors of a shape in every theme: user colors and the QR code.
pub(super) fn original(shape: Shape) -> Shape {
    Shape::Vec(vec![Shape::Noop, shape])
}

/// Paint a brand element with its own colors in every theme.
pub(super) fn keep_original(ui: &egui::Ui, paint: impl FnOnce(&egui::Painter)) {
    let layer = ui.layer_id();
    let next = |ui: &egui::Ui| ui.ctx().graphics_mut(|g| g.entry(layer).next_idx().0);
    let start = next(ui);
    paint(ui.painter());
    let end = next(ui);
    ui.ctx().graphics_mut(|g| {
        for i in start..end {
            g.entry(layer).mutate_shape(egui::layers::ShapeIdx(i), |clipped| {
                clipped.shape = original(std::mem::replace(&mut clipped.shape, Shape::Noop));
            });
        }
    });
}

/// Replace the white check mark where the accent color is too bright for it.
pub(super) fn check_mark(plan: &mut halljoy_mapping::page_controls::PaintPlan) {
    if THEMES[CURRENT.get()].dark_mark() { plan.set_mark(halljoy_mapping::ui_palette::WINDOW); }
}

fn translate(theme: usize, color: Color32) -> Color32 {
    if color == Color32::TRANSPARENT || color == Color32::PLACEHOLDER { return color; }
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    let [r, g, b] = THEMES[theme].color([r, g, b]);
    // A zero alpha is an additive color. Keep it additive.
    if a == 0 { color } else { Color32::from_rgba_unmultiplied(r, g, b, a) }
}

fn recolor(theme: usize, shape: &mut Shape) {
    match shape {
        Shape::Vec(group) => {
            if !matches!(group.first(), Some(Shape::Noop)) {
                for shape in group { recolor(theme, shape); }
            }
        }
        // White tints show an image as it is. Its pixels are already final.
        Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default()
            && mesh.vertices.iter().all(|v| v.color.r() == v.color.a()
                && v.color.g() == v.color.a() && v.color.b() == v.color.a()) => {}
        _ => egui::epaint::shape_transform::adjust_colors(shape, move |color| *color = translate(theme, *color)),
    }
}

struct Recolor {
    textures: Arc<egui::mutex::RwLock<egui::epaint::TextureManager>>,
}

impl egui::Plugin for Recolor {
    fn debug_name(&self) -> &'static str {
        "HallJoy theme"
    }

    fn output_hook(&mut self, output: &mut egui::FullOutput) {
        let theme = CURRENT.get();
        if theme == 0 { return; }
        for clipped in &mut output.shapes { recolor(theme, &mut clipped.shape); }
        for (id, delta) in &mut output.textures_delta.set {
            let known = self.textures.read().meta(*id)
                .is_some_and(|meta| IMAGES.contains(&meta.name.as_str()));
            if !known { continue; }
            let egui::ImageData::Color(image) = &mut delta.image;
            // Neighbouring pixels usually repeat.
            let mut last = (Color32::TRANSPARENT, Color32::TRANSPARENT);
            for pixel in &mut Arc::make_mut(image).pixels {
                if *pixel != last.0 { last = (*pixel, translate(theme, *pixel)); }
                *pixel = last.1;
            }
        }
    }
}

pub(super) fn install(ctx: &egui::Context) {
    ctx.add_plugin(Recolor { textures: ctx.tex_manager() });
}

/// Selected theme and the entry hovered in the open list.
#[derive(Default)]
pub(super) struct Choice {
    pub(super) saved: usize,
    preview: Option<usize>,
}

impl Choice {
    pub(super) fn read(global: &ProfileDocument) -> Self {
        Self { saved: ui_themes::find(global.get("Window", "Theme")), preview: None }
    }
}

/// Sample colors at the right edge of a list row, the same in every theme.
fn swatches(ui: &egui::Ui, row: Rect, theme: &ui_themes::Theme) {
    const RADIUS: f32 = 5.;
    for (i, [r, g, b]) in theme.samples().into_iter().rev().enumerate() {
        let center = pos(row.right() - 14. - i as f32 * 14., row.center().y);
        let dot = Shape::circle_filled(center, RADIUS, Color32::from_rgb(r, g, b));
        let ring = Shape::circle_stroke(center, RADIUS, Stroke::new(1.0_f32, Color32::from_gray(128)));
        ui.painter().add(original(Shape::Vec(vec![dot, ring])));
    }
}

impl App {
    /// Switch between frames, so that shapes and cached images always match.
    pub(super) fn apply_theme(&mut self, ctx: &egui::Context) {
        let theme = self.theme.preview.take().unwrap_or(self.theme.saved);
        if CURRENT.replace(theme) == theme { return; }
        fonts::forget_controls(ctx);
        ctx.data_mut(|data| {
            data.remove_by_type::<egui::TextureHandle>();
            data.remove_by_type::<fields::Track>();
        });
        if let Some(edit) = &mut self.edit { edit.forget_grid(); }
        self.pages.clear();
        ctx.request_repaint();
    }

    pub(super) fn change_theme(&mut self, index: usize) -> io::Result<()> {
        let theme = THEMES.get(index).ok_or_else(|| invalid("Unknown theme"))?;
        if self.theme.saved != index {
            self.edit_preferences(|global| global.set("Window", "Theme", theme.id))?;
            self.theme.saved = index;
        }
        Ok(())
    }

    /// The list is a ring: the last theme is followed by the first one.
    pub(super) fn step_theme(&mut self, forward: bool) -> io::Result<()> {
        let step = if forward { 1 } else { THEMES.len() - 1 };
        self.change_theme((self.theme.saved + step) % THEMES.len())
    }

    pub(super) fn theme_control(&mut self, ui: &mut egui::Ui) {
        let (_, title) = ui.allocate_space(Vec2::new(ui.available_width(), 20.));
        widgets::caption(ui, title, tr("Theme"));
        ui.add_space(5.);
        const STEP: f32 = 30.;
        const GAP: f32 = 6.;
        let (_, row) = ui.allocate_space(Vec2::new(ui.available_width().min(340.), 26.));
        let face = row.shrink2(Vec2::new(STEP + GAP, 0.));
        let left = Rect::from_min_max(row.min, pos(row.left() + STEP, row.bottom()));
        let right = Rect::from_min_max(pos(row.right() - STEP, row.top()), row.max);
        for (rect, id, label, forward) in [
            (left, "previous-theme", "<", false), (right, "next-theme", ">", true),
        ] {
            if widgets::button(ui, rect, id, label, true) {
                let result = self.step_theme(forward);
                self.result(result);
            }
        }
        let response = combo_face(ui, face, "theme", THEMES[self.theme.saved].name);
        combo_popup(&response, face.width(), |ui, height| {
            egui::ScrollArea::vertical().max_height(height * 10.).show(ui, |ui| {
                for (i, theme) in THEMES.iter().enumerate() {
                    let item = combo_item(ui, height, self.theme.saved == i, theme.name);
                    swatches(ui, item.rect, theme);
                    if response.clicked() && self.theme.saved == i {
                        item.scroll_to_me(Some(egui::Align::Center));
                    }
                    // Hovering shows the theme and saves nothing.
                    if item.hovered() {
                        self.theme.preview = Some(i);
                        ui.ctx().request_repaint();
                    }
                    if item.clicked() {
                        let result = self.change_theme(i);
                        self.result(result);
                        ui.close();
                    }
                }
            });
        });
        ui.add_space(16.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(theme: usize, paint: impl Fn(&egui::Painter)) -> egui::FullOutput {
        let ctx = egui::Context::default();
        install(&ctx);
        CURRENT.set(theme);
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            paint(&ctx.layer_painter(egui::LayerId::background()));
        });
        CURRENT.set(0);
        output
    }

    fn fills(output: &egui::FullOutput) -> Vec<Color32> {
        fn visit(shape: &Shape, out: &mut Vec<Color32>) {
            match shape {
                Shape::Vec(group) => group.iter().for_each(|s| visit(s, out)),
                Shape::Rect(rect) => out.push(rect.fill),
                Shape::Mesh(mesh) => out.push(mesh.vertices[0].color),
                _ => {}
            }
        }
        let mut out = vec![];
        for clipped in &output.shapes { visit(&clipped.shape, &mut out); }
        out
    }

    #[test]
    fn frames_follow_the_theme_but_user_colors_and_image_tints_do_not() {
        let light = ui_themes::find(Some("light"));
        let area = Rect::from_min_size(Pos2::ZERO, Vec2::splat(10.));
        let paint = |p: &egui::Painter| {
            p.rect_filled(area, 0., BACKGROUND);
            p.add(original(Shape::rect_filled(area, 0., BACKGROUND)));
            for name in ["HallJoy control", "HallJoy overlay palette"] {
                let texture = p.ctx().load_texture(name, egui::ColorImage::filled([2, 2], BACKGROUND), Default::default());
                p.image(texture.id(), area, area, Color32::WHITE.gamma_multiply(0.5));
                p.ctx().data_mut(|data| data.insert_temp(egui::Id::new(name), texture));
            }
        };
        let [classic, themed] = [0, light].map(|theme| frame(theme, paint));
        let half = Color32::WHITE.gamma_multiply(0.5);
        assert_eq!(fills(&classic), [BACKGROUND, BACKGROUND, half, half]);
        assert_eq!(fills(&themed), [Color32::WHITE, BACKGROUND, half, half]);
        let images = |output: &egui::FullOutput| output.textures_delta.set.iter()
            .filter(|(id, _)| *id != egui::TextureId::default())
            .map(|(_, delta)| { let egui::ImageData::Color(image) = &delta.image; image.pixels[0] })
            .collect::<Vec<_>>();
        assert_eq!(images(&classic), [BACKGROUND, BACKGROUND]);
        assert_eq!(images(&themed), [Color32::WHITE, BACKGROUND]);
    }
}
