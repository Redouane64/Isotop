// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Icons for buttons and lists. They are letters of a font of their own, so that they are
//! sharp in every size and have the color of the text. `fonts/README.md` says how to add
//! one.

use egui::{FontFamily, FontId};

macro_rules! icons {
    ($($(#[$about:meta])* $icon:ident = $name:literal, $letter:literal;)*) => {
        /// `lucide.ttf` has only these.
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub enum Icon {
            $($(#[$about])* $icon,)*
        }

        impl Icon {
            pub const ALL: &[Self] = &[$(Self::$icon),*];

            /// What modules and scripts call it, such as `paint-roller`.
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$icon => $name,)*
                }
            }

            /// Draw it with [`Icon::font`].
            pub fn letter(self) -> char {
                match self {
                    $(Self::$icon => $letter,)*
                }
            }
        }
    };
}

// The name, and the number in the font.
icons! {
    /// A bow, for shapes that go over something.
    Arch = "arch", '\u{e4c2}';
    Area = "area", '\u{e257}';
    Backpack = "backpack", '\u{e2c8}';
    Bomb = "bomb", '\u{e2ff}';
    Box = "box", '\u{e061}';
    /// Building bricks, for whatever has no icon of its own.
    #[default]
    Bricks = "bricks", '\u{e4fa}';
    /// A round button to press.
    Button = "button", '\u{e345}';
    Camera = "camera", '\u{e064}';
    ChevronDown = "chevron-down", '\u{e06d}';
    ChevronRight = "chevron-right", '\u{e06f}';
    Close = "close", '\u{e1b2}';
    Cloud = "cloud", '\u{e088}';
    Controller = "controller", '\u{e0df}';
    Copy = "copy", '\u{e09e}';
    Crosshair = "crosshair", '\u{e0ac}';
    Cylinder = "cylinder", '\u{e525}';
    Delete = "delete", '\u{e18e}';
    Door = "door", '\u{e3d6}';
    Dots = "dots", '\u{e0b6}';
    Eye = "eye", '\u{e0ba}';
    File = "file", '\u{e0cc}';
    Flag = "flag", '\u{e0d1}';
    /// A frame around a point.
    Focus = "focus", '\u{e29e}';
    Folder = "folder", '\u{e0d7}';
    FolderOpen = "folder-open", '\u{e247}';
    Gift = "gift", '\u{e0e1}';
    Grid = "grid", '\u{e4ff}';
    Hammer = "hammer", '\u{e0ec}';
    Heart = "heart", '\u{e0f2}';
    /// A square of dashes, for what has nothing inside.
    Hollow = "hollow", '\u{e1cb}';
    Key = "key", '\u{e0fd}';
    Ladder = "ladder", '\u{e63b}';
    Languages = "languages", '\u{e0fe}';
    /// Arrows up and down.
    Lift = "lift", '\u{e37d}';
    Light = "light", '\u{e1c2}';
    /// A box that leads to another one.
    Link = "link", '\u{e425}';
    List = "list", '\u{e106}';
    Lock = "lock", '\u{e10b}';
    Map = "map", '\u{e110}';
    /// A window with parts.
    Menu = "menu", '\u{e12c}';
    Monitor = "monitor", '\u{e11d}';
    Move = "move", '\u{e2e5}';
    Music = "music", '\u{e122}';
    Package = "package", '\u{e129}';
    PaintRoller = "paint-roller", '\u{e59e}';
    Palette = "palette", '\u{e1dd}';
    /// A curve between two points.
    Path = "path", '\u{e38b}';
    Pencil = "pencil", '\u{e1f9}';
    PinPlus = "pin-plus", '\u{e613}';
    Play = "play", '\u{e13c}';
    Plus = "plus", '\u{e13d}';
    Pointer = "pointer", '\u{e1c3}';
    Puzzle = "puzzle", '\u{e29c}';
    Ramp = "ramp", '\u{e4ed}';
    Redo = "redo", '\u{e2a0}';
    Reset = "reset", '\u{e148}';
    Robot = "robot", '\u{e1bb}';
    Rotate = "rotate", '\u{e2ea}';
    Save = "save", '\u{e14d}';
    Scale = "scale", '\u{e2eb}';
    Scissors = "scissors", '\u{e14e}';
    Script = "script", '\u{e0c3}';
    Search = "search", '\u{e151}';
    Settings = "settings", '\u{e154}';
    Skull = "skull", '\u{e221}';
    Sound = "sound", '\u{e1ab}';
    Spotlight = "spotlight", '\u{e682}';
    Star = "star", '\u{e176}';
    Sun = "sun", '\u{e178}';
    SunDim = "sun-dim", '\u{e299}';
    Target = "target", '\u{e180}';
    Train = "train", '\u{e506}';
    Tree = "tree", '\u{e408}';
    /// Footprints, for whatever notices players.
    Trigger = "trigger", '\u{e3b9}';
    /// An arrow that turns clockwise. `Reset` turns the other way.
    TurnRight = "turn-right", '\u{e149}';
    Undo = "undo", '\u{e2a1}';
    User = "user", '\u{e19f}';
    /// A square with a mark on each corner.
    VectorSquare = "vector-square", '\u{e67c}';
    Warning = "warning", '\u{e193}';
    Water = "water", '\u{e283}';
    Zap = "zap", '\u{e1b4}';
}

impl Icon {
    pub(crate) const FAMILY: &str = "icons";

    /// The one that `name` returns this for.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|icon| icon.name() == name)
    }

    /// `size` is the side of the square around each icon, in points.
    pub fn font(size: f32) -> FontId {
        FontId::new(size, FontFamily::Name(Self::FAMILY.into()))
    }
}
