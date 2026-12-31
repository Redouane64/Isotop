// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The texts of a game in other languages. A game writes its texts as they are, and a
//! file for each language says what else to show. `docs/translations.md` describes them.

mod file;
mod load;
mod system;
mod text;

pub use file::{Translation, TranslationFile};
pub use load::{FOLDER, Texts, load};
pub use system::system_language;
pub use text::{Text, fill, placeholders};

/// Stands for the language that a game is written in, if the game doesn't say which it is.
pub const ORIGINAL: &str = "original";
/// What people read for it.
pub const ORIGINAL_NAME: &str = "Original";
