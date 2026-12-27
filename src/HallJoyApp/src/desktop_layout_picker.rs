//! Both layout choosers browse the same catalog. Only a model, variant or
//! explicit follow selection changes the saved layout.
use super::*;

struct Model {
    title: String,
    brand: String,
    variants: Vec<usize>,
}
// Printed legends that belong to a region of one physical form.
const REGIONS: [&str; 2] = ["Nordic", "UK"];

/// Spaces, `-` and `_` do not distinguish a model while searching.
fn normalized_model(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '-' | '_'))
        .flat_map(char::to_lowercase)
        .collect()
}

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
#[derive(Default)]
pub(super) struct Picker {
    selected: Option<String>,
    total: usize,
    browsing: String,
    brands: Vec<String>,
    rows: Vec<Model>,
    search: String,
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
        self.brands = catalog.items.iter().map(|l| l.brand.clone()).collect();
        self.brands.sort_by_cached_key(|b| b.to_lowercase());
        self.brands.dedup();
        self.brands.insert(0, "All".into());
        self.browse(catalog, active.map_or("", |l| &l.brand).to_owned());
    }
    fn browse(&mut self, catalog: &Catalog, brand: String) {
        self.search.clear();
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
            } else {
                self.rows.push(Model {
                    brand: item.brand.clone(),
                    title: if regional { caption(&item.label) } else { title },
                    variants: vec![index],
                });
            }
        }
        for row in &mut self.rows {
            row.variants.sort_by_key(|&i| split(&catalog.items[i]).1);
        }
        self.rows.sort_by_cached_key(|row| row.title.to_lowercase());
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
        self.refresh(catalog, active);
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
        } else if self.browsing == "All" {
            tr("All")
        } else {
            &self.browsing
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
                            if index == 0 { tr("All") } else { b },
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
        let preview = |ui: &egui::Ui, item: &egui::Response, index: usize| {
            layout_preview::hover(ui, item, &catalog.items[index], active.map(|i| &catalog.items[i]));
        };
        if !following {
            let (x, y) = (plan.model.left as f32 / page.pixels, model_y);
            let face = combo_face(
                ui,
                group("Model", x, y, model_width),
                "layout-choice",
                model.map_or("", |row| &self.rows[row].title),
            );
            combo_popup(&face, model_width.max(245.), |ui, h| {
                App::field(ui, typing, &mut self.search, "Find a keyboard layout");
                let query = normalized_model(&self.search);
                let rows: Vec<_> = self
                    .rows
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| {
                        query.is_empty()
                            || normalized_model(&r.title).contains(&query)
                            || r.variants
                                .iter()
                                .any(|&i| normalized_model(&catalog.items[i].label).contains(&query))
                    })
                    .collect();
                egui::ScrollArea::vertical()
                    .id_salt(&query)
                    .max_height(h * 10.)
                    .show_rows(ui, h, rows.len(), |ui, visible| {
                        for index in visible {
                            let (idx, row) = rows[index];
                            let item = combo_item(ui, h, model == Some(idx), &row.title);
                            let prev = active.map(|i| split(&catalog.items[i]).1);
                            let i = row
                                .variants
                                .iter()
                                .copied()
                                .find(|&i| {
                                    Some(i) == active
                                        || Some(split(&catalog.items[i]).1) == prev
                                })
                                .unwrap_or(row.variants[0]);
                            preview(ui, &item, i);
                            if item.clicked() {
                                change = Some(catalog.items[i].name.clone());
                                ui.close();
                            }
                        }
                    });
            });
            if has_variant && let Some(i) = active {
                let face = combo_face(
                    ui,
                    group("Variant", width - variant_width, y, variant_width),
                    "layout-variant",
                    split(&catalog.items[i]).1,
                );
                combo_popup(&face, variant_width, |ui, h| {
                    for &v in variants {
                        let item = combo_item(ui, h, i == v, split(&catalog.items[v]).1);
                        preview(ui, &item, v);
                        if item.clicked() {
                            change = Some(catalog.items[v].name.clone());
                            ui.close();
                        }
                    }
                });
            }
        }
        if let Some(b) = browse {
            if b.is_empty() {
                change = Some(String::new());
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
        assert_eq!(normalized_model("T75HE V2"), normalized_model("t75-he_v2"));
        assert_ne!(normalized_model("Pro+"), normalized_model("Pro"));
    }
}
