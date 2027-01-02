// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What `run-game` says about the use key.

use crate::play::called;
use game_server::Used;
use game_shared::USE_REACH;
use schemars::JsonSchema;
use serde::Serialize;
use world::World;

#[derive(Clone, Serialize, JsonSchema)]
pub struct UsedKey {
    /// The entity that heard of the key, by its name, or its type if it has none. Whether it
    /// reacts is up to its logic. Nothing if the key reached none.
    reached: Option<String>,
    /// Why it reached nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<String>,
}

impl UsedKey {
    /// `used` is what the server says about the press in a move, and `was_held` whether the
    /// move before held the key too.
    pub fn new(world: &World, used: Option<Used>, was_held: bool) -> Self {
        let why = match used {
            Some(Used::Reached(id)) => {
                return Self {
                    reached: Some(called(world, id)),
                    why: None,
                };
            }
            Some(Used::Refused(id)) => {
                format!(
                    "the player looked at {}, which has use false",
                    called(world, id)
                )
            }
            Some(Used::Hidden(id)) => {
                let name = called(world, id);
                format!("something is between the eyes of the player and {name}")
            }
            Some(Used::Past(id)) => {
                let name = called(world, id);
                format!("the player looked past {name}, which is in reach")
            }
            Some(Used::Nothing) => {
                format!("nothing that can be used is within {USE_REACH} m of the eyes")
            }
            Some(Used::Fallen) => "the player has fallen".into(),
            None if was_held => {
                "the move before held the key too, so it was not pressed again".into()
            }
            None => "the server did not hear of the key before the move ended".into(),
        };
        Self {
            reached: None,
            why: Some(why),
        }
    }
}
