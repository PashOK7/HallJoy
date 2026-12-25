//! Both layout choosers browse the same catalog. Only a model, variant or
//! explicit follow selection changes the saved layout.
use super::*;

struct Model {
    title: String,
    brand: String,
    variants: Vec<usize>,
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
            } else {
                self.rows.push(Model {
                    brand: item.brand.clone(),
                    title: title.to_owned(),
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
                let query = self.search.to_lowercase();
                let rows: Vec<_> = self
                    .rows
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| {
                        query.is_empty()
                            || r.title.to_lowercase().contains(&query)
                            || r.variants
                                .iter()
                                .any(|&i| catalog.items[i].label.to_lowercase().contains(&query))
                    })
                    .collect();
                egui::ScrollArea::vertical()
                    .id_salt(&query)
                    .max_height(h * 10.)
                    .show_rows(ui, h, rows.len(), |ui, visible| {
                        for index in visible {
                            let (idx, row) = rows[index];
                            if combo_item(ui, h, model == Some(idx), &row.title).clicked() {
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
                        if combo_item(ui, h, i == v, split(&catalog.items[v]).1).clicked() {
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
    }
}
