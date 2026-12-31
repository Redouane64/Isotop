// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Compares the model that people look at with its limits.

use editor_api::ModelLimits;
use std::path::Path;
use ui_egui::egui;

#[derive(Default)]
pub struct Limits {}

impl Limits {
    pub fn of(&self, _model: &str) -> Option<&ModelLimits> {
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
