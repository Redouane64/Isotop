// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the project can use and what is missing, for the panel Assets, with the details of its
//! sounds.

use editor_api::{Asset, AssetKind, MissingAsset, SoundDetails};
use std::path::Path;
use ui_egui::egui;

#[derive(Default)]
pub struct Listing {}

impl Listing {
    pub fn assets(&self) -> Option<&[Asset]> {
        None
    }

    pub fn problem(&self) -> Option<&str> {
        None
    }

    pub fn missing(&self) -> &[MissingAsset] {
        &[]
    }

    pub fn sound_details(&self, _kind: AssetKind, _name: &str) -> Option<&SoundDetails> {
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
