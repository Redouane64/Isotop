// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The files of saved games. `docs/saves.md` describes them.
//!
//! A [`Folder`] has those of one game. When to save, what a name such as `quick`
//! means and what to do with a save from another version is up to the game.

mod file;
mod folder;

use std::collections::BTreeMap;
use std::fmt;
use std::io::ErrorKind;
use std::time::{Duration, SystemTime};

use project::{Line, ShortName, Version};
use save_format::State;

pub use file::{Inspected, decode, decode_info, encode, inspect};
pub use folder::{Folder, Listed};

/// Bytes in the file of a saved game.
pub const MAX_BYTES: usize = 64 << 20;
/// Saved games of one project.
pub const MAX_FILES: usize = 200;
/// Values that a game keeps in [`Info::values`].
pub const MAX_VALUES: usize = 256;
/// Bytes in a [`Value::Text`].
pub const MAX_TEXT: usize = 256;

/// A saved game.
#[derive(Clone, Debug, PartialEq)]
pub struct Save {
    pub info: Info,
    /// The game itself.
    pub state: State,
}

/// What a list of saved games can show without reading all of them.
///
/// The project and the map may have changed since. Whoever loads the game compares
/// the versions, and the checksum in [`State::map`], and decides.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub project_version: Version,
    /// The version of Isotope that saved it. See [`engine`].
    pub engine: Version,
    /// The path of the map in the project, or the name of a built-in one.
    pub map: Line,
    /// Kept in milliseconds, as is `played`.
    pub saved: SystemTime,
    pub played: Duration,
    pub picture: Option<Picture>,
    /// Whatever the game wants to remember or to show in the list.
    pub values: BTreeMap<ShortName, Value>,
}

/// A small picture of what the player saw.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    /// Up to [`MAX_WIDTH`](Self::MAX_WIDTH).
    pub width: u32,
    /// Up to [`MAX_HEIGHT`](Self::MAX_HEIGHT).
    pub height: u32,
    /// Red, green and blue of each pixel in sRGB, row by row from the top left.
    pub pixels: Vec<u8>,
}

impl Picture {
    pub const MAX_WIDTH: u32 = 320;
    pub const MAX_HEIGHT: u32 = 180;
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    /// Not infinite, and not NaN.
    Number(f64),
    /// Up to [`MAX_TEXT`] bytes.
    Text(String),
    /// Of such numbers too.
    Vector([f32; 3]),
}

/// The version of Isotope that this program is made with.
pub fn engine() -> Version {
    Version::new(env!("CARGO_PKG_VERSION")).expect("Cargo's versions have three numbers")
}

/// Why something with a saved game failed. The text can follow its name and a colon,
/// and has no path, which could name a person.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    Missing,
    /// What is wrong, and where.
    Damaged(String),
    /// Saved by a version of Isotope whose files this one can't read any more.
    Older,
    /// Saved by a version of Isotope whose files this one can't read.
    Newer,
    /// It has the name of the project that saved it.
    OtherProject(Line),
    /// What should be saved breaks a limit.
    Refused(String),
    /// What could not be done, and why.
    System(&'static str, ErrorKind),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("there is no such saved game"),
            Self::Damaged(why) => write!(f, "the file is damaged: {why}"),
            Self::Older => f.write_str(
                "it was saved by an older version of Isotope, which this one can't read any more",
            ),
            Self::Newer => f.write_str("it was saved by a newer version of Isotope"),
            Self::OtherProject(name) => write!(f, "it was saved by another game, {:?}", &**name),
            Self::Refused(why) => f.write_str(why),
            Self::System(what, why) => write!(f, "could not be {what} ({why})"),
        }
    }
}

impl std::error::Error for Error {}
