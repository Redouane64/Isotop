// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Draws one model from any side, as its animations move it.

use editor_api::{ModelParts, ModelView};
use std::path::Path;
use ui_egui::egui;
use ui_egui::egui::load::SizedTexture;

#[derive(Default)]
pub struct ModelViews {}

impl ModelViews {
    pub fn picture(&self, _view: &ModelView) -> Option<SizedTexture> {
        None
    }

    pub fn parts(&self, _model: &str) -> Option<&ModelParts> {
        None
    }

    /// Takes over what is ready. Returns whether there was anything.
    pub fn follow(&mut self) -> bool {
        false
    }

    /// Before a frame.
    pub fn upload(&mut self, _context: &egui::Context) {}

    /// After a frame. Goes on with what panels asked for in it, and ends if none did.
    pub fn go_on(&mut self, _workspace: &Path, _project: &str) -> std::io::Result<()> {
        Ok(())
    }

    /// Whether something that is in view is not ready yet, or moves.
    pub fn is_loading(&self) -> bool {
        false
    }
}
