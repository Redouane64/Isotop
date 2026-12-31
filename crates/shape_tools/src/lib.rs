// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Tools for the window of the editor that build maps with the mouse: one draws
//! boxes, one selects and changes shapes, one cuts them, and one gives them and their
//! sides another texture.

mod aim;
mod boxes;
mod cut;
mod group;
mod line;
mod owner;
mod paint;
mod select;
mod split;
mod turn;

pub use group::{Group, MAX_GROUP_BYTES};
pub use line::ShapeLine;

use editor_api::egui::{Color32, TextEdit, Ui};
use editor_api::{ChosenTexture, Open, Request, Tools};
use glam::Vec3;
use map_api::MAX_COORDINATE;
use modules::{Info, Module, RegisterError, Registry};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

pub struct ShapeToolsModule;

impl Module for ShapeToolsModule {
    fn info(&self) -> Info {
        Info {
            name: "shape_tools",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let shared = Shared {
            texture: registry.slot::<ChosenTexture>().clone(),
            ..Shared::default()
        };
        let shared = Rc::new(RefCell::new(shared));
        let tools = registry.slot::<Tools>();
        tools.0.push(Box::new(boxes::BoxTool::new(shared.clone())));
        tools
            .0
            .push(Box::new(select::SelectTool::new(shared.clone())));
        tools.0.push(Box::new(cut::CutTool::new(shared.clone())));
        tools.0.push(Box::new(paint::PaintTool::new(shared)));
        Ok(())
    }
}

/// Of what the tools draw, like that of a selected entity.
const COLOR: Color32 = Color32::from_rgb(255, 135, 50);
/// In metres.
const GRIDS: [f32; 6] = [0.05, 0.1, 0.25, 0.5, 1.0, 2.0];

/// What all of these tools know.
struct Shared {
    grid: f32,
    texture: ChosenTexture,
    /// The box that was last made or changed. A new one is as deep.
    last: (Vec3, Vec3),
    /// The last one was selected last.
    selected: Vec<select::Selected>,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            grid: 0.5,
            texture: ChosenTexture::default(),
            last: (Vec3::ZERO, Vec3::ONE),
            selected: Vec::new(),
        }
    }
}

impl Shared {
    fn snap(&self, p: Vec3) -> Vec3 {
        let limit = Vec3::splat(MAX_COORDINATE);
        ((p / self.grid).round() * self.grid).clamp(-limit, limit)
    }

    fn choose_grid(&mut self, ui: &mut Ui) {
        ui.weak("Grid");
        for grid in GRIDS {
            ui.selectable_value(&mut self.grid, grid, format!("{grid} m"));
        }
    }

    fn choose_texture(&self, ui: &mut Ui, open: &Open) {
        ui.weak("Texture");
        let mut texture = self.texture.get();
        ui.add(TextEdit::singleline(&mut texture).desired_width(120.0));
        // In a map, these would end its name.
        let is_allowed = |c: char| !c.is_whitespace() && !['#', '"'].contains(&c);
        texture.retain(is_allowed);
        let used = open.map.map_or(&[][..], |map| &map.textures);
        ui.menu_button("In this map", |ui| {
            for name in used {
                if ui.button(name).clicked() {
                    texture.clone_from(name);
                }
            }
        });
        self.texture.set(&texture);
    }
}

/// One change of the open map, which undo takes back at once.
fn edit(open: &Open, edit: Value) -> Request {
    edits(open, vec![edit])
}

/// The same with several edits.
fn edits(open: &Open, edits: Vec<Value>) -> Request {
    Request {
        command: "edit-map".into(),
        input: json!({
            "folder": open.folder,
            "map": open.map_name,
            "revision": open.revision,
            "edits": edits,
        }),
    }
}
