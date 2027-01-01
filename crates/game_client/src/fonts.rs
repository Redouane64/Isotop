// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The fonts that a project brings.

use assets::{Assets, Live};
use project::FontFile;
use std::sync::Arc;
use ui::{Face, Font, Ui};

const _: () = assert!(Face::MAX == project::MAX_FONTS);

type Loaded = Vec<(String, Arc<Font>)>;

/// All of them. They follow their files, also when one appears or is deleted.
pub struct Fonts {
    loaded: Live<Loaded>,
    /// The version that a [`Ui`] has.
    seen: u64,
}

impl Fonts {
    pub fn new(assets: &Assets) -> Self {
        Self {
            loaded: assets.follow("fonts", load),
            seen: 0,
        }
    }

    /// As they are now, with their names.
    pub fn now(&self) -> Arc<Loaded> {
        self.loaded.get()
    }

    /// Hands them over if they have changed since the last call, or if this is the first.
    /// Always give it the same one, between two frames.
    pub fn refresh(&mut self, ui: &mut Ui) {
        if let Some(fonts) = self.loaded.changed(&mut self.seen) {
            ui.set_fonts(fonts.iter().cloned());
        }
    }
}

/// Without broken ones, so that the engine's own take their place.
fn load(assets: &Assets) -> Loaded {
    let fonts = FontFile::all(|folder, max| assets.list(folder, max));
    let fonts = fonts.unwrap_or_else(|error| {
        tracing::warn!(%error, "the game has no fonts of its own");
        Vec::new()
    });
    let load = |font: FontFile| {
        let loaded = assets.load::<Font>(font.file.as_str());
        let is_whole = loaded.problem().is_none();
        is_whole.then(|| (font.name.to_string(), loaded.get()))
    };
    fonts.into_iter().filter_map(load).collect()
}
