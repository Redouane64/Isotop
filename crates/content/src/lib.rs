// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The maps, materials and textures of a game: the engine's own, built into every program
//! that needs them, and those of a project.

mod live;
mod maps;
mod materials;
mod models;
mod outline;

pub use live::{ChangedScripts, LiveScripts, Mistakes, ScriptWatch};
pub use maps::{Loaded, Maps, left_out_scripts, parse};
pub use materials::{Found, OWN_TEXTURES, has_material, material, texture};
pub use models::place_models;
pub use outline::ModelOutline;

const MAPS: &[(&str, &[u8])] = &[
    ("room", include_bytes!("../maps/room.map")),
    ("machines", include_bytes!("../maps/machines.map")),
    ("lights", include_bytes!("../maps/lights.map")),
];

/// The contents of one of the engine's own maps, ready for the `map_text` format.
pub fn map(name: &str) -> Option<&'static [u8]> {
    MAPS.iter().find(|(n, _)| *n == name).map(|(_, file)| *file)
}

pub fn map_names() -> impl Iterator<Item = &'static str> {
    MAPS.iter().map(|(name, _)| *name)
}
