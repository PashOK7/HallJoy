//! Both layout choosers browse the same catalog. Only a model, variant or
//! explicit follow selection changes the saved layout.
use super::*;

#[path = "desktop_layout_actions.rs"]
mod actions;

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
// Printed legends that belong to a region of one physical form.
const REGIONS: [&str; 2] = ["Nordic", "UK"];

fn split(item: &Layout) -> (&str, &str) {
    let (name, form) = split_form(item);
    if !form.is_empty()
        && let Some((model, region)) = name.rsplit_once(' ')
        && REGIONS.contains(&region)
    {
        return (model, &item.label[model.len() + 1..]);
    }
    (name, form)
}

fn split_form(item: &Layout) -> (&str, &str) {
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
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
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
    selected: Option<String>,
    total: usize,
    browsing: String,
    brands: Vec<String>,
    rows: Vec<Model>,
    search: String,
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
            .filter(|l| !matches!(l.brand.as_str(), "All" | "Custom" | "Other" | ""))
            .map(|l| l.brand.clone()).collect();
        self.brands.sort_by_cached_key(|b| b.to_lowercase());
        self.brands.dedup();
        self.brands.insert(0, "All".into());
        self.brands.extend(["Other".into(), "Custom".into()]);
        let brand = if active.is_some() && self.browsing == "All" {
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
            let (label, variant) = split(item);
            let caption = |label: &str| {
                let short = || label.strip_prefix(&item.brand)?.strip_prefix(' ');
                if all { label } else { short().unwrap_or(label) }.to_owned()
            };
            let title = caption(label);
            // A shared preset lists several models as "A / B". A regional form
            // of B joins that row, and otherwise keeps its region in the title.
            let regional = variant.contains(' ');
            let model = label.strip_prefix(&item.brand).map_or(label, str::trim_start);
            let shared = |row: &Model| {
                let names = row.title.strip_prefix(&row.brand).map_or(&*row.title, str::trim_start);
                regional && names.split(" / ").any(|name| name == model)
            };
            if !variant.is_empty()
                && let Some(row) = self.rows.iter_mut().find(|row| {
                    (row.title == title || shared(row))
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
                    title: if regional { caption(&item.label) } else { title },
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
        follow: bool,
    ) -> Option<String> {
        match self.show_inner(ui, typing, catalog, active, follow, None) {
            Some(Action::Select(name)) => Some(name),
            _ => None,
        }
    }

    pub(super) fn editor(
        &mut self, ui: &mut egui::Ui, typing: &mut Vec<egui::Id>, catalog: &Catalog,
        active: usize, locked: Option<usize>,
    ) -> Option<Action> {
        self.show_inner(ui, typing, catalog, Some(active), false, Some(Editor { locked }))
    }

    fn show_inner(
        &mut self, ui: &mut egui::Ui, typing: &mut Vec<egui::Id>, catalog: &Catalog,
        active: Option<usize>, follow: bool, editor: Option<Editor>,
    ) -> Option<Action> {
        self.refresh(catalog, active);
        let deletable = |index| catalog.items.len() > 1 && editor.as_ref().is_some_and(|e| e.locked != Some(index));
        let model = self
            .rows
            .iter()
            .position(|row| active.is_some_and(|i| row.variants.contains(&i)));
        let variants = model.map_or(&[][..], |row| self.rows[row].variants.as_slice());
        let following = follow && self.browsing.is_empty();
        let width = ui.available_width();
        let has_variant = variants.len() > 1;
        let page = SettingsPage::new(ui);
        let mut plan = settings_ui::Global::default();
        settings_ui::halljoy_global_layout_v1(&settings_ui::GlobalMetrics {
            width: page.width, dpi: page.dpi, variants: has_variant as i32, ..Default::default()
        }, &mut plan);
        let brand_width = if following { 240f32.min(width) } else { page.at(plan.brand).width() };
        let model_width = page.at(plan.model).width();
        let variant_width = page.at(plan.variant).width();
        let model_y = if following { 0. } else { (plan.model.top - plan.brand.top) as f32 / page.pixels };
        let (_, area) = ui.allocate_space(Vec2::new(width, model_y + 52.));
        let group = |name: &str, x: f32, y: f32, w: f32| {
            let p = area.min + Vec2::new(x, y);
            widgets::caption(ui, Rect::from_min_size(p, Vec2::new(w, 20.)), tr(name));
            Rect::from_min_size(p + Vec2::new(0., 26.), Vec2::new(w, 26.))
        };
        let id = if follow {
            "overlay-brand"
        } else {
            "layout-brand"
        };
        let sentinel = tr("Same as main layout");
        let caption = if following {
            sentinel
        } else {
            brand_caption(&self.browsing)
        };
        let brand = combo_face(ui, group("Brand", 0., 0., brand_width), id, caption);
        let mut browse = None;
        combo_popup(&brand, brand_width.max(205.), |ui, h| {
            if follow && combo_item(ui, h, following, sentinel).clicked() {
                browse = Some(String::new());
                ui.close();
            }
            egui::ScrollArea::vertical().max_height(h * 10.).show_rows(
                ui,
                h,
                self.brands.len(),
                |ui, visible| {
                    for index in visible {
                        let b = &self.brands[index];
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
        // Hovering draws the stock geometry only. Nothing is saved until a click.
        let preview = |ui: &egui::Ui, row: Rect, index: usize| {
            layout_preview::hover(ui, row, &catalog.items[index], active.map(|i| &catalog.items[i]));
        };
        // The delete button of a row belongs to the pointer alone.
        let next_row = |ui: &egui::Ui, height: f32, actions: bool| {
            let width = ui.available_width() - if actions { 2. * height } else { 0. };
            Rect::from_min_size(ui.cursor().min, Vec2::new(width, height))
        };
        let mut open = false;
        if !following {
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
                let mut list = egui::ScrollArea::vertical().max_height(h * 10.);
                if reset { list = list.vertical_scroll_offset(0.); }
                let count = rows.len() + usize::from(editor.is_some());
                list.show_rows(ui, h, count, |ui, visible| {
                    for index in visible {
                        let action = if let Some(&(idx, row)) = rows.get(index) {
                            let prev = active.map(|i| split(&catalog.items[i]).1);
                            let i = row.variants.iter().copied().find(|&i| {
                                Some(i) == active || Some(split(&catalog.items[i]).1) == prev
                            }).unwrap_or(row.variants[0]);
                            let actions = row.variants.len() == 1 && deletable(i);
                            let place = next_row(ui, h, actions);
                            let action = self.menu.item(ui, h, model == Some(idx), &row.title, &catalog.items[i].name, actions);
                            preview(ui, place, i);
                            action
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
                    for &v in variants {
                        let item = &catalog.items[v];
                        let place = next_row(ui, h, deletable(v));
                        let action = self.menu.item(ui, h, i == v, split(item).1, &item.name, deletable(v));
                        preview(ui, place, v);
                        if action.is_some() {
                            change = action;
                            ui.close();
                            break;
                        }
                    }
                });
            }
        }
        if !open || change.is_some() { self.menu = Default::default(); }
        if let Some(b) = browse {
            if b.is_empty() {
                change = Some(Action::Select(String::new()));
            }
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
                options: Default::default(), keys: vec![], disk: None,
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

        // A regional form joins the row that lists its model, never another one.
        for (item, label) in catalog.items.iter_mut().zip([
            "A T75 HE / T75 HE V2 ANSI", "A T75 HE V2 UK ISO", "A T75 TMR ISO", "A T75 TMR V2 UK ISO",
        ]) {
            item.brand = "A".into();
            item.label = label.into();
        }
        catalog.items.truncate(4);
        for (brand, prefix) in [("A", ""), ("All", "A ")] {
            picker.browse(&catalog, brand.into());
            let rows: Vec<_> = picker.rows.iter().map(|r| (r.title.as_str(), r.variants.as_slice())).collect();
            assert_eq!(rows, [
                (format!("{prefix}T75 HE / T75 HE V2").as_str(), &[0, 1][..]),
                (format!("{prefix}T75 TMR").as_str(), &[2]),
                (format!("{prefix}T75 TMR V2 UK ISO").as_str(), &[3]),
            ]);
        }
        assert_eq!(split(&catalog.items[1]).1, "UK ISO");
        assert_eq!(search_key("T75HE V2"), search_key("t75-he_v2"));
        assert_ne!(search_key("Pro+"), search_key("Pro"));
    }
}
