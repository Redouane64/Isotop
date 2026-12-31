// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a module needs to add a panel to the window of the editor.
//!
//! ```
//! use editor_api::{Open, Panel, Panels, Request, egui};
//! use serde_json::json;
//!
//! struct Lamps;
//! impl Panel for Lamps {
//!     fn name(&self) -> &str {
//!         "Lamps"
//!     }
//!     fn draw(&mut self, ui: &mut egui::Ui, open: &Open, requests: &mut Vec<Request>) {
//!         if let Some(map) = open.map {
//!             ui.label(format!("{} lamps", map.lights.len()));
//!         }
//!         if ui.button("Show their lines").clicked() {
//!             requests.push(Request {
//!                 command: "read-map".into(),
//!                 input: json!({
//!                     "folder": open.folder, "map": open.map_name, "contains": "light",
//!                 }),
//!             });
//!         }
//!     }
//! }
//!
//! // In `Module::register`, on `registry.slot::<Panels>()`.
//! let mut panels = Panels::default();
//! panels.0.push(Box::new(Lamps));
//! ```

use map_api::Map;
use serde_json::Value;

pub use egui;

/// Part of the window. It changes nothing by itself: it asks for commands, so
/// that agents can do the same.
pub trait Panel {
    /// What people open it by, and the text of its tab. The window asks only once.
    fn name(&self) -> &str;

    /// Runs for every frame while the panel can be seen. The commands run after the
    /// frame, in order, and the window shows their results and errors.
    fn draw(&mut self, ui: &mut egui::Ui, open: &Open, requests: &mut Vec<Request>);
}

/// What is open in the window.
pub struct Open<'a> {
    /// The project's folder, as commands take it.
    pub folder: &'a str,
    /// Such as maps/start.map.
    pub map_name: &'a str,
    /// The last version without mistakes. None until the map has been read.
    pub map: Option<&'a Map>,
    /// Names the version of `map`, for `edit-map`, which refuses it if the file
    /// has changed since.
    pub revision: &'a str,
}

/// A command to run. One that needs confirmation is refused.
pub struct Request {
    pub command: String,
    pub input: Value,
}

/// Every panel that modules add, in the order of their registration.
#[derive(Default)]
pub struct Panels(pub Vec<Box<dyn Panel>>);
