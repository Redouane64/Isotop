// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Icons for buttons. They are letters of a font of their own, so that they are sharp in
//! every size and have the color of the text. `fonts/README.md` says how to add one.

use egui::{FontFamily, FontId};

/// `lucide.ttf` has only these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Icon {
    Box,
    /// Building bricks, for whatever has no icon of its own.
    #[default]
    Bricks,
    Dots,
    Eye,
    /// A frame around a point.
    Focus,
    Grid,
    PaintRoller,
    PinPlus,
    Play,
    Pointer,
    Redo,
    Robot,
    Scissors,
    Undo,
    /// A square with a mark on each corner.
    VectorSquare,
}

impl Icon {
    pub(crate) const FAMILY: &str = "icons";

    pub const ALL: [Self; 15] = [
        Self::Box,
        Self::Bricks,
        Self::Dots,
        Self::Eye,
        Self::Focus,
        Self::Grid,
        Self::PaintRoller,
        Self::PinPlus,
        Self::Play,
        Self::Pointer,
        Self::Redo,
        Self::Robot,
        Self::Scissors,
        Self::Undo,
        Self::VectorSquare,
    ];

    /// Draw it with [`Icon::font`].
    pub fn letter(self) -> char {
        match self {
            Self::Box => '\u{e061}',
            Self::Bricks => '\u{e4fa}',
            Self::Dots => '\u{e0b6}',
            Self::Eye => '\u{e0ba}',
            Self::Focus => '\u{e29e}',
            Self::Grid => '\u{e4ff}',
            Self::PaintRoller => '\u{e59e}',
            Self::PinPlus => '\u{e613}',
            Self::Play => '\u{e13c}',
            Self::Pointer => '\u{e1c3}',
            Self::Redo => '\u{e2a0}',
            Self::Robot => '\u{e1bb}',
            Self::Scissors => '\u{e14e}',
            Self::Undo => '\u{e2a1}',
            Self::VectorSquare => '\u{e67c}',
        }
    }

    /// `size` is the side of the square around each icon, in points.
    pub fn font(size: f32) -> FontId {
        FontId::new(size, FontFamily::Name(Self::FAMILY.into()))
    }
}
