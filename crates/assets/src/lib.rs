// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Finds and loads content by name, wherever it is kept. `docs/assets.md`
//! describes it.
//!
//! ```
//! use assets::{Assets, Embedded, Importer, Importers, Texture};
//!
//! // A module adds this to the `Importers` in the registry.
//! let mut importers = Importers::default();
//! importers.add(Importer::new("gray", 1, &["gray"], |file| {
//!     let rgba = file.iter().flat_map(|&g| [g, g, g, 255]).collect();
//!     Texture::new(file.len() as u32, 1, rgba)
//! }))?;
//!
//! // The first source that has a name wins.
//! let game = Embedded(&[("textures/ramp.gray", &[0, 128, 255])]);
//! let assets = Assets::new(vec![Box::new(game)], importers, None);
//!
//! let ramp = assets.load::<Texture>("textures/ramp.gray");
//! assert_eq!(ramp.get().width, 3);
//!
//! // Never fails: it shows a placeholder and writes to the log instead.
//! let missing = assets.load::<Texture>("textures/typo.gray");
//! assert_eq!(missing.get().width, 64);
//! # Ok::<(), String>(())
//! ```

mod cache;
mod engine_file;
mod folder;
mod follow;
mod importer;
mod lighter;
mod live;
mod loader;
mod looks;
mod material;
mod mistake;
mod model;
mod motion;
mod name;
mod playback;
mod pose;
mod reach;
mod rest;
mod shapes;
mod skeleton;
mod sound;
mod source;
mod surface;
mod texture;

pub use cache::Cache;
pub use folder::Folder;
pub use follow::Live;
pub use importer::{Importer, Importers};
pub use lighter::{Lighter, LighterVersion, heavier_file, lighter_files};
pub use live::{Assets, DERIVED, Handle, derived_file};
pub use looks::{Look, LookTrack, LookValues, MovingLook};
pub use material::{Material, Transparency};
pub use mistake::Mistake;
pub use model::{Mesh, Model, Point};
pub use motion::Motion;
pub use name::{Name, is_portable_name};
pub use playback::{Clip, Playback, Playing};
pub use pose::Pose;
pub use shapes::{Offset, Shape, ShapeTrack};
pub use skeleton::{
    Animation, Attachment, Bone, Change, Event, Skeleton, Skin, Track, Transform, Values,
};
pub use sound::Sound;
pub use source::{
    Embedded, Entry, EntryKind, Source, Sources, Stamp, list_names, read_file, too_large,
};
pub use surface::Surface;
pub use texture::Texture;

use std::fmt;

/// Something the engine uses, such as a texture. Its bytes are what an engine
/// file holds: quick to read, and the same on every system.
pub trait Asset: Sized + Send + Sync + 'static {
    /// Unique name of this kind, of at most 255 bytes.
    const KIND: &'static str;
    /// Raised when `encode` changes, so that old engine files are not misread.
    const FORMAT: u32;
    /// For the source file and for the engine file.
    const MAX_FILE_BYTES: usize;

    fn encode(&self) -> Vec<u8>;

    /// The bytes can come from a stranger.
    fn decode(bytes: &[u8]) -> Result<Self, String>;

    /// Shown instead of one that is missing or broken. Easy to notice.
    fn placeholder() -> Self;

    /// Makes it smaller if its pictures are wider or higher than the project
    /// allows. Returns whether that changed it.
    fn limit(&mut self, _texture_size: u32) -> bool {
        false
    }

    /// What its author should know about it, although it works.
    fn warning(&self) -> Option<Mistake> {
        None
    }
}

/// Why an asset can't be had. Whoever asked knows its name.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// The next source may still have it.
    Missing,
    /// The system did not let us read it, perhaps only because another program
    /// has it open.
    Unreadable(String),
    Other(Mistake),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("does not exist"),
            Self::Unreadable(reason) => write!(f, "can't be read: {reason}"),
            Self::Other(mistake) => mistake.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

impl From<String> for Error {
    fn from(message: String) -> Self {
        Self::Other(message.into())
    }
}

impl From<Mistake> for Error {
    fn from(mistake: Mistake) -> Self {
        Self::Other(mistake)
    }
}
