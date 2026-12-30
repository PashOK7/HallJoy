//! Choosing a brand only filters the catalog. Input Overlay puts the region
//! in the model row and offers its compact presets in a separate selector.
use super::*;

#[path = "desktop_layout_actions.rs"]
mod actions;
pub(super) use actions::Menu;
#[path = "desktop_layout_preview.rs"]
pub(super) mod preview;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Action {
    Select(String),
    Create { name: String, brand: String },
    Delete(String),
}

struct Editor { locked: Option<usize> }

struct Model {
    title: String,
    brand: String,
    variants: Vec<usize>,
    search: String,
}

// Normalize once when browsing a brand. Keep meaningful punctuation (e.g. K2+).
fn search_key(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace() && !matches!(c, '-' | '_' | '‐' | '‑'))
        .flat_map(char::to_lowercase).collect()
}
fn split(item: &Layout) -> (&str, &str) {
    if !matches!(item.brand.as_str(), "Custom" | "Other")
        && let Some((name, variant @ ("ANSI" | "ISO" | "JIS" | "ABNT2"))) =
            item.label.rsplit_once(' ')
        && !name.is_empty()
    {
        return (name, variant);
    }
    (&item.label, "")
}
fn brand_caption(brand: &str) -> &str {
    match brand {
        "All" => tr("All brands"),
        "Custom" => tr("Custom layouts"),
        "Other" => tr("Other brands"),
        "" => tr("Choose brand"),
        name => name,
    }
}

// Compare digit runs as strings. Model numbers and custom labels can
// exceed the machine integer range. Sort the menu only, never preset IDs.
pub(super) fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    fn number(input: &[u8]) -> (&[u8], &[u8]) {
        let n = input.iter().take_while(|c| c.is_ascii_digit()).count();
        let (digits, rest) = input.split_at(n);
        let zeros = digits.iter().take_while(|c| **c == b'0').count();
        (&digits[zeros..], rest)
    }
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    while let (Some(x), Some(y)) = (a.first(), b.first()) {
        let order = if x.is_ascii_digit() && y.is_ascii_digit() {
            let (left, next_a) = number(a);
            let (right, next_b) = number(b);
            (a, b) = (next_a, next_b);
            left.len().cmp(&right.len()).then_with(|| left.cmp(right))
        } else {
            (a, b) = (&a[1..], &b[1..]);
            x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase())
        };
        if !order.is_eq() { return order; }
    }
    a.len().cmp(&b.len())
}

#[derive(Default)]
pub(super) struct Picker {
    keyboard_only: bool,
    selected: Option<String>,
    total: usize,
    browsing: String,
    brands: Vec<String>,
    rows: Vec<Model>,
    search: String,
    brand_search: String,
    menu: actions::Menu,
}
impl Picker {
    fn refresh(&mut self, catalog: &Catalog, current: Option<usize>) {
        let active = current.map(|i| &catalog.items[i]);
        if self.total == catalog.items.len()
            && self.selected.as_deref() == active.map(|l| l.name.as_str())
        {
            return;
        }
        self.total = catalog.items.len();
        self.selected = active.map(|l| l.name.clone());
        self.brands = catalog.items.iter()
            .filter(|l| !self.keyboard_only || !layout_catalog::custom(l))
            .filter(|l| !matches!(l.brand.as_str(), "All" | "Custom" | "Other" | ""))
            .map(|l| l.brand.clone()).collect();
        self.brands.sort_by_cached_key(|b| b.to_lowercase());
        self.brands.dedup();
        self.brands.insert(0, "All".into());
        for group in ["Other", "Custom"] {
            if !self.keyboard_only || catalog.items.iter().any(|l| l.brand == group
                && !layout_catalog::custom(l) && !crate::layouts::GAME_LAYOUTS.contains(&l.name.as_str())) {
                self.brands.push(group.into());
            }
        }
        let brand = if (active.is_some() && self.browsing == "All") || (self.keyboard_only && active.is_none()) {
            "All"
        } else {
            active.map_or("", |l| &l.brand)
        };
        self.browse(catalog, brand.to_owned());
    }
    fn browse(&mut self, catalog: &Catalog, brand: String) {
        self.search.clear();
        self.menu = Default::default();
        self.browsing = brand;
        self.rows.clear();
        if self.browsing.is_empty() {
            return;
        }
        let all = self.browsing == "All";
        for (index, item) in catalog.items.iter().enumerate() {
            if !all && item.brand != self.browsing {
                continue;
            }
            let (label, variant) = if self.keyboard_only {
                if layout_catalog::custom(item) || crate::layouts::GAME_LAYOUTS.iter().any(|id| id.eq_ignore_ascii_case(&item.name)) {
                    continue;
                }
                (item.label.as_str(), "")
            } else {
                split(item)
            };
            let title = if all {
                label
            } else {
                label
                    .strip_prefix(&item.brand)
                    .and_then(|tail| tail.strip_prefix(' '))
                    .unwrap_or(label)
            };
            if !variant.is_empty()
                && let Some(row) = self.rows.iter_mut().find(|row| {
                    row.title == title
                        && row.brand == item.brand
                        && row.variants.iter().all(|&i| {
                            let v = split(&catalog.items[i]).1;
                            !v.is_empty() && v != variant
                        })
                })
            {
                row.variants.push(index);
                row.search.push('\n');
                row.search.push_str(&search_key(&item.label));
            } else {
                self.rows.push(Model {
                    brand: item.brand.clone(),
                    title: title.to_owned(),
                    variants: vec![index],
                    search: search_key(&item.label),
                });
            }
        }
        for row in &mut self.rows {
            row.variants.sort_by_key(|&i| split(&catalog.items[i]).1);
        }
        self.rows.sort_by(|a, b| natural(&a.title, &b.title));
    }

    fn search_field(&mut self, ui: &mut egui::Ui, typing: &mut Vec<egui::Id>, opening: bool) -> bool {
        // Like PremiumCombo, begin a fresh type search on each open. Do
        // not steal focus on later frames or carry undo into a new query.
        let id = ui.id().with("model-search");
        if opening {
            self.search.clear();
            egui::text_edit::TextEditState::default().store(ui.ctx(), id);
        }
        let field = fields::text_field(ui, typing, id, &mut self.search,
            tr("Find a keyboard layout"), 230.);
        if opening { field.request_focus(); }
        let reset = opening || field.changed();
        if reset { self.menu = Default::default(); }
        reset
    }

    pub(super) fn has_variants(&mut self, catalog: &Catalog, index: usize) -> bool {
        self.refresh(catalog, Some(index));
        self.rows.iter().any(|r| r.variants.len() > 1 && r.variants.contains(&index))
    }
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        typing: &mut Vec<egui::Id>,
        catalog: &Catalog,
        active: Option<usize>,
        keyboard_only: bool,
    ) -> Option<String> {
        if self.keyboard_only != keyboard_only {
            *self = Self { keyboard_only, ..Default::default() };
        }
        match self.show_inner(ui, typing, catalog, active, None) {
            Some(Action::Select(name)) => Some(name),
            _ => None,
        }
    }

    pub(super) fn editor(
        &mut self, ui: &mut egui::Ui, typing: &mut Vec<egui::Id>, catalog: &Catalog,
        active: usize, locked: Option<usize>,
    ) -> Option<Action> {
        self.show_inner(ui, typing, catalog, Some(active), Some(Editor { locked }))
    }

    fn show_inner(
        &mut self, ui: &mut egui::Ui, typing: &mut Vec<egui::Id>, catalog: &Catalog,
        active: Option<usize>, editor: Option<Editor>,
    ) -> Option<Action> {
        self.refresh(catalog, active);
        let deletable = |index| catalog.items.len() > 1 && editor.as_ref().is_some_and(|e| e.locked != Some(index));
        let model = self
            .rows
            .iter()
            .position(|row| active.is_some_and(|i| row.variants.contains(&i)));
        let variants = model.map_or(&[][..], |row| self.rows[row].variants.as_slice());
        let width = ui.available_width();
        let has_variant = variants.len() > 1;
        let page = SettingsPage::new(ui);
        let mut plan = settings_ui::Global::default();
        settings_ui::halljoy_global_layout_v1(&settings_ui::GlobalMetrics {
            width: page.width, dpi: page.dpi, variants: has_variant as i32, ..Default::default()
        }, &mut plan);
        let brand_width = page.at(plan.brand).width();
        let model_width = page.at(plan.model).width();
        let variant_width = page.at(plan.variant).width();
        let model_y = (plan.model.top - plan.brand.top) as f32 / page.pixels;
        let (_, area) = ui.allocate_space(Vec2::new(width, model_y + 52.));
        let group = |name: &str, x: f32, y: f32, w: f32| {
            let p = area.min + Vec2::new(x, y);
            widgets::caption(ui, Rect::from_min_size(p, Vec2::new(w, 20.)), tr(name));
            Rect::from_min_size(p + Vec2::new(0., 26.), Vec2::new(w, 26.))
        };
        let id = if self.keyboard_only { "overlay-brand" } else { "layout-brand" };
        let brand = combo_face(ui, group("Brand", 0., 0., brand_width), id, brand_caption(&self.browsing));
        let mut browse = None;
        combo_popup(&brand, brand_width.max(230.), |ui, h| {
            let id = ui.id().with("brand-search");
            if brand.clicked() {
                self.brand_search.clear();
                egui::text_edit::TextEditState::default().store(ui.ctx(), id);
            }
            let (_, rect) = ui.allocate_space(Vec2::new(ui.available_width(), 28.));
            let center = rect.left_center() + Vec2::new(11., -1.);
            let stroke = Stroke::new(1.4, widgets::MUTED);
            ui.painter().circle_stroke(center, 4.5, stroke);
            ui.painter().line_segment([center + Vec2::splat(3.), center + Vec2::splat(7.)], stroke);
            let mut field = rect;
            field.min.x += 24.;
            let search = fields::editor(ui, id, field, &mut self.brand_search, tr("Brand"), false);
            typing.push(id);
            if brand.clicked() { search.request_focus(); }
            let query = search_key(&self.brand_search);
            let brands: Vec<_> = self.brands.iter().filter(|b| query.is_empty()
                || search_key(brand_caption(b)).contains(&query)
                || search_key(b).contains(&query)).collect();
            let mut list = egui::ScrollArea::vertical().max_height(h * 10.);
            if brand.clicked() || search.changed() { list = list.vertical_scroll_offset(0.); }
            list.show_rows(
                ui,
                h,
                brands.len(),
                |ui, visible| {
                    for index in visible {
                        let b = brands[index];
                        if combo_item(
                            ui,
                            h,
                            b == &self.browsing,
                            brand_caption(b),
                        )
                        .clicked()
                        {
                            browse = Some(b.clone());
                            ui.close();
                        }
                    }
                },
            );
        });
        let mut change = None;
        let mut open = false;
        {
            let (x, y) = (plan.model.left as f32 / page.pixels, model_y);
            let face = combo_face(
                ui,
                group("Model", x, y, model_width),
                "layout-choice",
                model.map_or_else(|| tr("Choose model"), |row| self.rows[row].title.as_str()),
            );
            combo_popup(&face, model_width.max(245.), |ui, h| {
                open = true;
                let reset = self.search_field(ui, typing, face.clicked());
                let query = search_key(&self.search);
                let rows: Vec<_> = self
                    .rows
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.search.contains(&query))
                    .collect();
                let mut hovered = None;
                let mut list = egui::ScrollArea::vertical().max_height(preview::list_height(ui, h * 10.));
                if reset { list = list.vertical_scroll_offset(0.); }
                let count = rows.len() + usize::from(editor.is_some());
                list.show_rows(ui, h, count, |ui, visible| {
                    for index in visible {
                        let action = if let Some(&(idx, row)) = rows.get(index) {
                            let prev = active.map(|i| split(&catalog.items[i]).1);
                            let i = row.variants.iter().copied().find(|&i| {
                                Some(i) == active || Some(split(&catalog.items[i]).1) == prev
                            }).unwrap_or(row.variants[0]);
                            self.menu.item(ui, h, model == Some(idx), &row.title, &catalog.items[i].name,
                                row.variants.len() == 1 && deletable(i), false, || hovered = Some(&catalog.items[i]))
                        } else {
                            self.menu.create(ui, h, typing, &self.browsing)
                        };
                        if action.is_some() {
                            change = action;
                            ui.close();
                            break;
                        }
                    }
                });
                if change.is_none() { preview::show(ui, hovered); }
            });
            if has_variant && let (Some(i), Some(row)) = (active, model) {
                let variants = &self.rows[row].variants;
                let face = combo_face(
                    ui,
                    group("Variant", width - variant_width, y, variant_width),
                    "layout-variant",
                    split(&catalog.items[i]).1,
                );
                let popup_width = if editor.is_some() { variant_width.max(220.) } else { variant_width };
                combo_popup(&face, popup_width, |ui, h| {
                    open = true;
                    if face.clicked() { self.menu = Default::default(); }
                    let mut hovered = None;
                    for &v in variants {
                        let item = &catalog.items[v];
                        let action = self.menu.item(ui, h, i == v, split(item).1, &item.name,
                            deletable(v), false, || hovered = Some(item));
                        if action.is_some() {
                            change = action;
                            ui.close();
                            break;
                        }
                    }
                    if change.is_none() { preview::show(ui, hovered); }
                });
            }
        }
        if !open || change.is_some() { self.menu = Default::default(); }
        if let Some(b) = browse {
            self.browse(catalog, b);
        }
        change
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn model_search_focus_is_requested_only_when_opened_and_reopening_resets_it() {
        let mut picker = Picker::default();
        let ctx = egui::Context::default();
        let draw = |picker: &mut Picker, opening: bool, blur: bool| {
            let mut typing = Vec::new();
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let id = ui.id().with("model-search");
                    if blur { ui.memory_mut(|m| m.surrender_focus(id)); }
                    picker.search_field(ui, &mut typing, opening);
                    assert_eq!(typing.last(), Some(&id));
                    assert_eq!(ui.memory(|m| m.has_focus(id)), opening || !blur);
                });
            });
        };
        draw(&mut picker, true, false);
        picker.search.push_str("K4");
        draw(&mut picker, false, false);
        draw(&mut picker, false, true);
        assert_eq!(picker.search, "K4");
        draw(&mut picker, true, true);
        assert!(picker.search.is_empty());
    }
    #[test]
    fn overlay_models_include_regions_once_and_exclude_quick_presets() {
        let catalog = Catalog { items: Catalog::stock().collect(), warnings: vec![] };
        let mut picker = Picker { keyboard_only: true, ..Default::default() };
        picker.refresh(&catalog, None);
        assert_eq!(picker.browsing, "All");
        assert_eq!(picker.rows.len() + crate::layouts::GAME_LAYOUTS.len(), catalog.items.len());
        assert!(picker.rows.iter().all(|row| row.variants.len() == 1));
        for row in &picker.rows {
            let item = &catalog.items[row.variants[0]];
            assert_eq!(row.title, item.label);
            assert!(!crate::layouts::GAME_LAYOUTS.contains(&item.name.as_str()));
        }
        picker.browse(&catalog, "Other".to_owned());
        picker.refresh(&catalog, None);
        assert_eq!(picker.browsing, "Other");
        assert!(picker.rows.iter().any(|row| row.title.contains("Generic")));
    }
    #[test]
    fn brand_popup_filters_immediately_and_resets_without_changing_the_model() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let catalog = Catalog { items: Catalog::stock().collect(), warnings: vec![] };
        for keyboard in [false, true] {
            let mut picker = Picker::default();
            let ctx = egui::Context::default();
            let draw = |picker: &mut Picker, events| {
                let mut id = egui::Id::NULL;
                let _ = ctx.run(RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(840., 480.))),
                    events, ..Default::default()
                }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        id = ui.id().with(if keyboard { "overlay-brand" } else { "layout-brand" });
                        assert_eq!(picker.show(ui, &mut vec![], &catalog, Some(0), keyboard), None);
                    });
                });
                id
            };
            let click = |picker: &mut Picker, at| {
                draw(picker, vec![Event::PointerMoved(at)]);
                for pressed in [true, false] {
                    draw(picker, vec![Event::PointerButton {
                        pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
                    }]);
                }
                draw(picker, vec![]);
                draw(picker, vec![]);
            };
            let face = draw(&mut picker, vec![]);
            let anchor = ctx.read_response(face).unwrap().rect;
            click(&mut picker, anchor.center());
            draw(&mut picker, vec![Event::Text("KEY-chRon".into())]);
            assert_eq!(picker.brand_search, "KEY-chRon");
            click(&mut picker, anchor.center_bottom() + Vec2::new(0., 44.));
            assert_eq!(picker.browsing, "Keychron");
            assert_eq!(picker.selected.as_deref(), Some(catalog.items[0].name.as_str()));
            click(&mut picker, anchor.center());
            assert!(picker.brand_search.is_empty());
        }
    }

    #[test]
    fn layout_menu_matches_natural_model_order_and_keeps_all_brands() {
        let catalog = Catalog {
            items: ["Q12 HE ANSI", "Q1 HE 8K ISO", "Q3 HE ANSI", "Q1 HE ISO",
                "Q1 HE ANSI", "Q5 HE ANSI", "Q20 HE ANSI", "Q100000000000000000001 HE ANSI"]
                .into_iter().map(|name| Layout {
                    disk: None, options: Default::default(), keys: vec![],
                    name: format!("Keychron {name}"), label: format!("Keychron {name}"),
                    brand: "Keychron".into(),
                }).collect(),
            warnings: vec![],
        };
        let mut picker = Picker::default();
        picker.refresh(&catalog, Some(0));
        assert_eq!(picker.rows.iter().map(|m| m.title.as_str()).collect::<Vec<_>>(),
            ["Q1 HE", "Q1 HE 8K", "Q3 HE", "Q5 HE", "Q12 HE", "Q20 HE", "Q100000000000000000001 HE"]);
        assert_eq!(picker.rows[0].variants, [4, 3]);
        for q in ["q1he", "Keychron Q1-HE", "q1_he ISO", "Q1‑HE ANSI", " Q1  HE "] {
            assert!(picker.rows[0].search.contains(&search_key(q)), "{q}");
        }
        assert!(!picker.rows[0].search.contains(&search_key("Q1 HE+")));
        assert!(!picker.rows[0].search.contains(&search_key("ISO Keychron")));
        assert_eq!(picker.brands, ["All", "Keychron", "Other", "Custom"]);
        picker.browse(&catalog, "All".into());
        picker.refresh(&catalog, Some(2));
        assert_eq!(picker.browsing, "All");
        assert_eq!(picker.rows[0].title, "Keychron Q1 HE");
        picker.refresh(&catalog, None);
        assert!(picker.browsing.is_empty());
    }

    #[test]
    fn layout_popup_confirms_a_single_variant_and_creates_in_the_browsed_brand() {
        use egui::{Event, Key, Modifiers, PointerButton, RawInput, Id};
        use halljoy_mapping::combo_popup::icons::Icon;
        let catalog = Catalog {
            items: ["A One ANSI", "A One ISO", "A Two ANSI"].map(|label| Layout {
                name: label.into(), label: label.into(), brand: "A".into(),
                options: Default::default(), keys: vec![crate::layouts::Key {
                    label: "A".into(), hid: 4, row: 0, packed_x: None,
                    rect: [36, 20, 42, 40], notch: [0; 2],
                }], disk: None,
            }).into(),
            warnings: vec![],
        };
        let ctx = egui::Context::default();
        let mut picker = Picker::default();
        let frame = |picker: &mut Picker, events| {
            let mut ids = [Id::NULL; 2];
            let mut action = None;
            let _ = ctx.run(RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(840., 480.))),
                events, ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ids = [ui.id().with("layout-choice"), ui.id().with("layout-variant")];
                    if let Some(result) = picker.editor(ui, &mut vec![], &catalog, 0, Some(0)) {
                        action = Some(result);
                    }
                });
            });
            (ids, action)
        };
        let click = |picker: &mut Picker, at| {
            frame(picker, vec![Event::PointerMoved(at)]);
            let event = |pressed| Event::PointerButton {
                pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
            };
            frame(picker, vec![event(true)]);
            let action = frame(picker, vec![event(false)]).1;
            frame(picker, vec![]);
            frame(picker, vec![]);
            action
        };
        let key = |key| Event::Key {
            key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE,
        };
        let center = |id| ctx.read_response(id).unwrap().rect.center();
        let row = |name| ctx.data(|d| d.get_temp::<Id>(Id::new(("test-layout-row", name))));
        let ([model, variant], _) = frame(&mut picker, vec![]);
        frame(&mut picker, vec![]);
        click(&mut picker, center(model));
        assert!(row("A One ANSI").is_none() && row("A One ISO").is_none());
        let single = row("A Two ANSI").unwrap();
        let hovered = |picker: &mut Picker, id| {
            let preview = Id::new("test-layout-preview");
            ctx.data_mut(|d| d.remove::<String>(preview));
            let (_, action) = frame(picker, vec![Event::PointerMoved(center(id))]);
            assert_eq!(action, None);
            ctx.data(|d| d.get_temp::<String>(preview))
        };
        assert_eq!(hovered(&mut picker, single).as_deref(), Some("A Two ANSI"));
        assert_eq!(picker.selected.as_deref(), Some("A One ANSI"));
        assert_eq!(hovered(&mut picker, single.with(Icon::Delete)), None);
        let trash = center(single.with(Icon::Delete));
        assert_eq!(click(&mut picker, trash), None);
        assert!(ctx.read_response(single.with("Cancel")).unwrap().rect.contains(trash));
        assert_eq!(click(&mut picker, trash), None);
        assert!(matches!(picker.menu, actions::Menu::Idle));
        let create = ctx.data(|d| d.get_temp::<Id>(Id::new("test-layout-create"))).unwrap();
        click(&mut picker, center(create));
        frame(&mut picker, vec![Event::Text("Replica".into())]);
        assert_eq!(frame(&mut picker, vec![key(Key::Enter)]).1, Some(Action::Create {
            name: "Replica".into(), brand: "A".into(),
        }));
        frame(&mut picker, vec![]);
        click(&mut picker, center(variant));
        assert!(row("A One ANSI").is_none(), "live automatic layout cannot be removed");
        let iso = row("A One ISO").unwrap();
        assert_eq!(hovered(&mut picker, iso).as_deref(), Some("A One ISO"));
        assert_eq!(picker.selected.as_deref(), Some("A One ANSI"));
        assert_eq!(click(&mut picker, center(iso.with(Icon::Delete))), None);
        assert_eq!(click(&mut picker, center(iso.with("Delete"))), Some(Action::Delete("A One ISO".into())));
    }

    #[test]
    fn variants_stay_in_their_brand_and_browsing_does_not_commit() {
        let mut catalog = Catalog {
            items: Vec::new(),
            warnings: Vec::new(),
        };
        for (brand, label) in [
            ("A", "A One ISO"),
            ("A", "A One ANSI"),
            ("A", "A One ISO"),
            ("B", "B One ISO"),
            ("Custom", "One ISO"),
            ("Custom", "One ANSI"),
        ] {
            catalog.items.push(Layout {
                disk: None,
                options: Default::default(),
                name: label.into(),
                brand: brand.into(),
                label: label.into(),
                keys: vec![],
            });
        }
        let mut picker = Picker::default();
        picker.refresh(&catalog, Some(0));
        assert_eq!(picker.rows[0].variants, [1, 0]);
        assert_eq!(picker.rows[1].variants, [2]);
        picker.browse(&catalog, "Custom".into());
        picker.refresh(&catalog, Some(0));
        assert_eq!(picker.rows.len(), 2);
        assert_eq!(picker.selected.as_deref(), Some("A One ISO"));
        picker.refresh(&catalog, None);
        assert!(picker.rows.is_empty() && picker.browsing.is_empty());
    }
}
