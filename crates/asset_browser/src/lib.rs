// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The panel of the editor that shows the materials and textures of a project, to
//! choose one for the tools. `docs/editor.md` explains it to people.

use editor_api::egui::{
    Color32, Label, Rect, RichText, ScrollArea, Sense, TextEdit, Ui, Vec2, pos2, vec2,
};
use editor_api::{ChosenTexture, MapMaterial, Open, Panel, Panels, Request};
use modules::{Info, Module, RegisterError, Registry};

pub struct AssetBrowserModule;

impl Module for AssetBrowserModule {
    fn info(&self) -> Info {
        Info {
            name: "asset_browser",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let browser = Browser {
            chosen: registry.slot::<ChosenTexture>().clone(),
            search: String::new(),
        };
        registry.slot::<Panels>().0.push(Box::new(browser));
        Ok(())
    }
}

/// The side of the square that a picture fits into.
const PICTURE: f32 = 64.0;
/// A picture with its name below it.
const CELL: Vec2 = vec2(76.0, 88.0);

struct Browser {
    chosen: ChosenTexture,
    /// What people write to find something.
    search: String,
}

impl Panel for Browser {
    fn name(&self) -> &str {
        "Assets"
    }

    fn draw(&mut self, ui: &mut Ui, open: &Open, _: &mut Vec<Request>) {
        let search = TextEdit::singleline(&mut self.search).hint_text("Search");
        ui.add(search.desired_width(f32::INFINITY));
        if let Some(problem) = open.library.problem() {
            ui.colored_label(ui.visuals().error_fg_color, problem);
        }
        let Some(materials) = open.library.materials() else {
            return;
        };
        let search = self.search.trim().to_lowercase();
        let is_found = |material: &&MapMaterial| material.name.to_lowercase().contains(&search);
        let found: Vec<_> = materials.iter().filter(is_found).collect();
        if found.is_empty() {
            ui.weak("Nothing has this name.");
        }
        let gap = ui.spacing().item_spacing.x;
        let columns = ((ui.available_width() + gap) / (CELL.x + gap)).max(1.0) as usize;
        // The search stays in view while the rest scrolls.
        let height = ui.clip_rect().bottom() - ui.cursor().top() - 8.0;
        let list = ScrollArea::vertical()
            .max_height(height.max(CELL.y))
            .auto_shrink([false; 2]);
        list.show_rows(ui, CELL.y, found.len().div_ceil(columns), |ui, rows| {
            for row in rows {
                let materials = found.iter().skip(row * columns).take(columns);
                ui.horizontal(|ui| materials.for_each(|material| self.cell(ui, material, open)));
            }
        });
    }
}

impl Browser {
    fn cell(&self, ui: &mut Ui, material: &MapMaterial, open: &Open) {
        let name = &material.name;
        let (place, cell) = ui.allocate_exact_size(CELL, Sense::click());
        let look = ui
            .style()
            .interact_selectable(&cell, self.chosen.get() == *name);
        ui.painter().rect_filled(place, 2.0, look.weak_bg_fill);
        let middle = place.center_top() + vec2(0.0, 4.0 + PICTURE / 2.0);
        if let Some(picture) = open.library.picture(name) {
            let size = picture.size * (PICTURE / picture.size.max_elem().max(1.0));
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            let at = Rect::from_center_size(middle, size);
            ui.painter().image(picture.id, at, whole, Color32::WHITE);
        }
        let below = Rect::from_min_max(pos2(place.left(), middle.y + PICTURE / 2.0), place.max);
        let text = RichText::new(name).small().color(look.text_color());
        ui.put(
            below.shrink2(vec2(3.0, 0.0)),
            Label::new(text).truncate().selectable(false),
        );
        let origin = match (&material.file, &material.package) {
            (None, _) => "Part of the engine".into(),
            (Some(file), None) => file.clone(),
            (Some(file), Some(package)) => format!("{file} in the package {package}"),
        };
        let hint = format!("{name}\n{origin}\nClick to use it with Box and Paint");
        if cell.on_hover_text(hint).clicked() {
            self.chosen.set(name);
        }
    }
}
