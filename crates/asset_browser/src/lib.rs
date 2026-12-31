// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The panel of the editor that shows the materials and textures of a project, to
//! choose one for the tools. `docs/editor.md` explains it to people.

use editor_api::egui::Ui;
use editor_api::{ChosenTexture, Open, Panel, Panels, Request, pick_material};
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
        // The search stays in view while the rest scrolls.
        let height = ui.clip_rect().bottom() - ui.cursor().top() - 8.0;
        let hint = "Click to use it with Box and Paint";
        let chosen = self.chosen.get();
        if let Some(name) = pick_material(ui, open, &mut self.search, &chosen, height, hint) {
            self.chosen.set(&name);
        }
    }
}
