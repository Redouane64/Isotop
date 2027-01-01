// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Shapes that show in the world what is otherwise invisible, for whoever develops a game.
//! `docs/debug-shapes.md` describes them.
//!
//! Any module can draw them, into a view that people switch on by its name:
//!
//! ```
//! use debug_shapes::{Board, Shape};
//! use glam::Vec3;
//! use std::time::Duration;
//!
//! fn think(monster: Vec3, goal: Vec3) {
//!     if debug_shapes::is_on("monsters") {
//!         debug_shapes::draw("monsters", Shape::line(monster, goal).color([255, 0, 0]));
//!         debug_shapes::draw("monsters", Shape::label(monster, "hungry"));
//!     }
//! }
//!
//! let mut board = Board::default();
//! board.show(["monsters".into()]);
//! board.begin(Duration::ZERO);
//! board.collect(|| think(Vec3::ZERO, Vec3::X));
//! assert_eq!(board.shapes().count(), 2);
//! ```
//!
//! What a module draws goes onto the [`Board`] that collects on this thread: in a client
//! once for each frame, and in a server once for each step. A client asks its server for the
//! shapes of the same views. Without a board, all this costs next to nothing.
//!
//! A module with a view of its own adds it to [`Views`] in the registry, so that people can
//! find it.

mod board;
mod shape;

pub use board::{Board, MAX_SHAPES, collected, draw, is_any_on, is_on, keep, renew};
pub use shape::{Color, Form, MAX_LABEL, Shape, WHITE};

/// Views that can be on at the same time.
pub const MAX_VIEWS: usize = 16;
/// Bytes in the name of one.
pub const MAX_VIEW_NAME: usize = 32;

/// What players bump into.
pub const COLLISION: &str = "collision";
/// What lines at players hit.
pub const HITBOXES: &str = "hitboxes";
/// The bones of players.
pub const SKELETONS: &str = "skeletons";
/// Areas that do something to whoever enters them.
pub const TRIGGERS: &str = "triggers";
/// Where sounds play.
pub const SOUNDS: &str = "sounds";
/// The lamps of the map.
pub const LIGHTS: &str = "lights";
/// The paths of the map.
pub const PATHS: &str = "paths";
/// How the server judged what players aimed at.
pub const AIM: &str = "aim";
/// What the scripts of the game draw.
pub const SCRIPTS: &str = "scripts";

/// Something that people can switch on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    /// See [`is_view_name`].
    pub name: &'static str,
    /// What it shows, as one sentence without a full stop.
    pub description: &'static str,
}

/// All views that a program has.
#[derive(Clone, Debug)]
pub struct Views(pub Vec<View>);

impl Default for Views {
    /// Those of the engine.
    fn default() -> Self {
        let views = [
            (COLLISION, "What players bump into"),
            (
                HITBOXES,
                "Where lines hit players, in a color for each part",
            ),
            (SKELETONS, "The bones of players"),
            (TRIGGERS, "Areas that do something to whoever enters them"),
            (SOUNDS, "Where sounds play"),
            (LIGHTS, "The lamps of the map"),
            (PATHS, "The paths of the map"),
            (AIM, "How the server judged what players aimed at"),
            (SCRIPTS, "What the scripts of the game draw"),
        ];
        let view = |(name, description)| View { name, description };
        Self(views.into_iter().map(view).collect())
    }
}

/// Whether a view can be called so: with small letters, digits and `-`.
pub fn is_view_name(name: &str) -> bool {
    let is_allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    (1..=MAX_VIEW_NAME).contains(&name.len()) && name.chars().all(is_allowed)
}
