// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Light that can change while the game runs. It adds up, so that of each switched lamp,
//! and what comes through each opened door, is kept by itself and mixed in as needed.

/// Light that only some of the lamps give, or that only arrives once something is out of
/// the way.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// The lamps that give it, as a position in `Map::switched`. `None` for all light that
    /// can't be switched.
    pub lamp: Option<usize>,
    /// What blocks it where the map puts it, as an index into `Map::movers`. `None` for
    /// light that nothing blocks that can move.
    pub blocker: Option<usize>,
    pub patches: Vec<Patch>,
}

/// A part of a lightmap page that a layer makes brighter.
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    /// Index into `Level::pages`.
    pub page: usize,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    /// Red, green and blue of each pixel, row by row, as in the pages: the square root of
    /// the light, where 255 is `MAX_LIGHT`. Patches of several layers either have the same
    /// place and size, or don't overlap.
    pub rgb: Vec<u8>,
}
