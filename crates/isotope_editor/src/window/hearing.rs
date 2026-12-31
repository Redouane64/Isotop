// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Plays one sound of the project at a time, for people who want to hear it.

use editor_api::{AssetKind, PlayingSound};
use std::path::Path;
use ui_egui::egui;

#[derive(Default)]
pub struct Hearing {}

impl Hearing {
    pub fn play(&self, _kind: AssetKind, _name: &str) {}

    pub fn stop(&self) {}

    pub fn playing(&self) -> Option<PlayingSound<'_>> {
        None
    }

    pub fn problem(&self) -> Option<&str> {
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
