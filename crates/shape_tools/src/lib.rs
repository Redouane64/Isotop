// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Tools for the window of the editor that build maps with the mouse: one draws
//! boxes, one selects and changes shapes, one cuts them, one moves their corners, and
//! one gives them and their sides another texture.

mod aim;
pub mod alter;
mod boxes;
pub mod change;
mod corners;
mod cut;
mod group;
mod hold;
mod light;
mod line;
mod owner;
mod paint;
pub mod path;
mod pull;
mod reshape;
mod select;
mod select_options;
mod selected;
mod solid;
mod split;
mod turn;
mod volume;

pub use group::{Group, MAX_GROUP_BYTES, with_paths};
pub use line::ShapeLine;

use editor_api::egui::{Color32, Role, Ui, WidgetInfo};
use editor_api::{ChosenTexture, Mouse, Open, Request, Tools, choose_material};
use glam::Vec3;
use map_api::{MAX_COORDINATE, Map};
use modules::{Info, Module, RegisterError, Registry};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

/// Of their buttons in the tool bar.
const GROUP: &str = "Shapes";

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
        tools
            .0
            .push(Box::new(select::SelectTool::new(shared.clone())));
        tools.0.push(Box::new(boxes::BoxTool::new(shared.clone())));
        tools.0.push(Box::new(cut::CutTool::new(shared.clone())));
        tools
            .0
            .push(Box::new(corners::CornersTool::new(shared.clone())));
        tools.0.push(Box::new(paint::PaintTool::new(shared)));
        Ok(())
    }
}

/// Of what the tools draw, like that of a selected entity.
const COLOR: Color32 = Color32::from_rgb(255, 135, 50);
/// Of what a click would choose instead.
const PALE: Color32 = Color32::from_rgb(255, 225, 200);
/// In metres.
const GRIDS: [f32; 6] = [0.05, 0.1, 0.25, 0.5, 1.0, 2.0];

/// Such as 3 x 2 x 0.5 m.
fn size((min, max): (Vec3, Vec3)) -> String {
    format!("{} m", numbers(max - min).join(" x "))
}

fn numbers(p: Vec3) -> [String; 3] {
    p.to_array().map(|n| line::number(f64::from(n)))
}

/// What all of these tools know.
struct Shared {
    grid: f32,
    texture: ChosenTexture,
    /// The box that was last made or changed. A new one is as deep.
    last: (Vec3, Vec3),
    /// The last one was selected last.
    selected: Vec<selected::Selected>,
    /// Where the side looks that was clicked to select its shape, if it can have
    /// something of its own.
    side: Option<Vec3>,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            grid: 0.5,
            texture: ChosenTexture::default(),
            last: (Vec3::ZERO, Vec3::ONE),
            selected: Vec::new(),
            side: None,
        }
    }
}

impl Shared {
    fn snap(&self, p: Vec3) -> Vec3 {
        let limit = Vec3::splat(MAX_COORDINATE);
        ((p / self.grid).round() * self.grid).clamp(-limit, limit)
    }

    /// Returns whether people chose another one.
    fn choose_grid(&mut self, ui: &mut Ui) -> bool {
        choose_grid(ui, &mut self.grid)
    }

    fn choose_texture(&self, ui: &mut Ui, open: &Open) {
        ui.weak("Texture");
        let mut texture = self.texture.get();
        if choose_material(ui, "texture", open, &mut texture) {
            self.texture.set(&texture);
        }
    }
}

/// The buttons for the grid, in metres. Returns whether people chose another one.
pub fn choose_grid(ui: &mut Ui, grid_now: &mut f32) -> bool {
    let old = *grid_now;
    ui.weak("Grid (m)");
    for grid in GRIDS {
        // Only the title has the unit, because this row must fit into a narrow window.
        let choice = ui.selectable_value(grid_now, grid, grid.to_string());
        let is_on = *grid_now == grid;
        let name = format!("{grid} m");
        choice.widget_info(|| WidgetInfo::selected(Role::Button, true, is_on, &name));
        choice.on_hover_text("Sides and corners go to lines that are this far apart");
    }
    *grid_now != old
}

/// Where a ray of the 3D view meets the first shape or model, and the axis that its surface
/// faces most.
pub fn surface_under(map: &Map, mouse: &Mouse) -> Option<(Vec3, usize)> {
    let hit = aim::hits_with_models(map, mouse).into_iter().next()?;
    Some((hit.point, hit.surface().axis))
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
