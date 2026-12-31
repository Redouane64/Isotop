// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The actions of a game, their usual keys, and what a player changed about them.
//! `docs/controls.md` describes the files.
//!
//! Keys are only names here, so that a server can read the same files. What turns
//! presses into them is in `game_client`.

mod file;
mod key;
mod player;

pub use file::{Action, Controls, Does, Effect, MAX_ACTIONS, MAX_OWN, load};
pub use key::Key;
pub use player::{PlayerControls, Refused};
