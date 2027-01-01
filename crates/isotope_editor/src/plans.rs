// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What several players do in the same game, and what they wait for.

use crate::command_line::wrong;
use crate::events::What;
use crate::play::{Move, Place, check_move};
use commands::Error;
use controls::Controls;
use game_shared::TICKS_PER_SECOND;
use net_api::slow::Faults;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use world::PlayerName;

pub const MAX_PLAYERS: usize = 8;

/// One of several players.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct Plan {
    /// What the others, the result and the game call this player. Everyone needs another
    /// name.
    pub name: String,
    /// Where to start instead of a player start.
    #[serde(default)]
    pub start: Option<Place>,
    /// What this player does, in this order, while the others do their own moves. Then the
    /// player stands still, without any key, until the others are done.
    #[serde(default)]
    #[schemars(length(max = 100))]
    pub moves: Vec<PlannedMove>,
    /// How many seconds after the others this player begins to join. Otherwise everyone is
    /// there before the first move.
    #[serde(default)]
    #[schemars(range(min = 0.0, max = 600.0))]
    pub joins_after: f32,
    /// Leaves the game after the last move.
    #[serde(default)]
    pub leaves: bool,
    /// Milliseconds that the packets of this player need to the server and back. For those
    /// who are there from the start, it begins with the first move.
    #[serde(default)]
    #[schemars(range(min = 0, max = Faults::MAX_DELAY))]
    pub delay: u32,
    /// Percent of these packets that get lost each way.
    #[serde(default)]
    #[schemars(range(min = 0, max = Faults::MAX_LOSS))]
    pub loss: u32,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PlannedMove {
    #[serde(flatten)]
    pub held: Move,
    /// The move ends as soon as this is so, but after `seconds` at the latest, which is 10
    /// unless given. Meanwhile, the player stands or does what the rest of the move says.
    #[serde(default)]
    pub until: Option<Until>,
}

/// Either something that happens to an entity, with `entity` and `is`, or what another
/// player does, with `player` and either `at` or `finished`.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct Until {
    /// The name of an entity. If several have it, one of them is enough.
    #[serde(default)]
    entity: Option<String>,
    /// What has to happen to the entity, as in the events of the result.
    #[serde(default)]
    is: Option<What>,
    /// Only counts what happens to the entity after this move began. Otherwise it is enough
    /// if it happened at any time in this game.
    #[serde(default)]
    from_now: bool,
    /// The name of another player.
    #[serde(default)]
    player: Option<String>,
    /// The other player is at this place: x, y and if wanted z of their feet, in metres.
    #[serde(default)]
    #[schemars(length(min = 2, max = 3), inner(range(min = -1000.0, max = 1000.0)))]
    at: Option<Vec<f32>>,
    /// How close to the place is enough, in metres. 0.5 unless given.
    #[serde(default)]
    #[schemars(range(min = 0.1, max = 100.0))]
    within: Option<f32>,
    /// The other player has finished so many moves. 0 is as soon as they have joined.
    #[serde(default)]
    #[schemars(range(min = 0, max = 100))]
    finished: Option<usize>,
}

/// The same as [`Until`], once that has been checked.
pub enum Awaited<'a> {
    Event {
        entity: &'a str,
        what: What,
        from_now: bool,
    },
    Place {
        player: &'a str,
        at: &'a [f32],
        within: f32,
    },
    Moves {
        player: &'a str,
        count: usize,
    },
}

const WITHIN: f32 = 0.5;

impl Until {
    /// `None` if something is missing.
    pub fn awaited(&self) -> Option<Awaited<'_>> {
        if let (Some(entity), Some(what)) = (&self.entity, self.is) {
            let from_now = self.from_now;
            return Some(Awaited::Event {
                entity,
                what,
                from_now,
            });
        }
        let player = self.player.as_deref()?;
        if let Some(at) = &self.at {
            let within = self.within.unwrap_or(WITHIN);
            return Some(Awaited::Place { player, at, within });
        }
        let count = self.finished?;
        Some(Awaited::Moves { player, count })
    }

    /// What no schema says: what belongs together, and that the other player exists.
    fn check(&self, field: &str, own_name: &str, plans: &[Plan]) -> Result<(), Error> {
        let wrong = |name: &str, expected: &str, found: &str| {
            Err(wrong(&format!("{field}.{name}"), expected, found))
        };
        let player = match (&self.entity, &self.player) {
            (None, Some(player)) => player,
            (Some(_), None) => {
                if self.is.is_none() {
                    return wrong("is", "what has to happen to the entity", "nothing");
                }
                for (name, is_given) in [
                    ("at", self.at.is_some()),
                    ("within", self.within.is_some()),
                    ("finished", self.finished.is_some()),
                ] {
                    if is_given {
                        return wrong(name, "only with a player", "an entity");
                    }
                }
                return Ok(());
            }
            (Some(_), Some(_)) => return wrong("player", "an entity or a player", "both"),
            (None, None) => return wrong("entity", "an entity or a player", "neither"),
        };
        if self.is.is_some() {
            return wrong("is", "only with an entity", "a player");
        }
        if self.from_now {
            return wrong("from_now", "only with an entity", "a player");
        }
        let other = plans.iter().find(|plan| plan.name == *player);
        let Some(other) = other.filter(|other| other.name != own_name) else {
            let others = plans.iter().map(|plan| &*plan.name);
            let others: Vec<_> = others.filter(|name| *name != own_name).collect();
            let expected = match others.is_empty() {
                true => "nothing, because nobody else plays".into(),
                false => others.join(" or "),
            };
            return wrong("player", &expected, player);
        };
        match (&self.at, self.finished) {
            (Some(_), Some(_)) => wrong("finished", "a place or finished moves", "both"),
            (None, None) => wrong("at", "a place or finished moves", "neither"),
            (None, Some(_)) if self.within.is_some() => wrong("within", "only with at", "without"),
            (None, Some(count)) if count > other.moves.len() => {
                let most = other.moves.len();
                let expected = format!("at most the number of their moves, {most}");
                wrong("finished", &expected, &count.to_string())
            }
            _ => Ok(()),
        }
    }
}

impl Plan {
    /// For the only player, whose game never asks for a name.
    pub fn alone(start: Option<Place>, moves: Vec<Move>) -> Self {
        let moves = moves
            .into_iter()
            .map(|held| PlannedMove { held, until: None });
        Self {
            name: String::new(),
            start,
            moves: moves.collect(),
            joins_after: 0.0,
            leaves: false,
            delay: 0,
            loss: 0,
        }
    }

    pub fn is_alone(&self) -> bool {
        self.name.is_empty()
    }

    pub fn faults(&self) -> Faults {
        Faults::new(self.delay, self.loss)
    }

    /// How long after the first move of the game. `None` if before it.
    pub fn joins_after(&self) -> Option<Duration> {
        let ticks = (self.joins_after * TICKS_PER_SECOND as f32).round() as u32;
        (ticks > 0).then(|| crate::play::TICK * ticks)
    }
}

/// What no schema says about those who play together.
pub fn check_plans(plans: &[Plan], controls: &Controls) -> Result<(), Error> {
    for (i, plan) in plans.iter().enumerate() {
        let name = PlayerName::new(&plan.name);
        if name.is_none_or(|name| name.as_str() != plan.name) {
            let most = PlayerName::MAX_BYTES;
            let expected =
                format!("a name of at most {most} bytes, without spaces around it or line breaks");
            return Err(wrong(&format!("players[{i}].name"), &expected, &plan.name));
        }
        let lower = plan.name.to_lowercase();
        if plans[..i].iter().any(|p| p.name.to_lowercase() == lower) {
            let expected = "another name for each player";
            return Err(wrong(
                &format!("players[{i}].name"),
                expected,
                "the same name twice",
            ));
        }
    }
    if plans.iter().all(|plan| plan.joins_after().is_some()) && !plans.is_empty() {
        let expected = "0 for at least one player, who starts the game";
        return Err(wrong("players[0].joins_after", expected, "more for all"));
    }
    for (i, plan) in plans.iter().enumerate() {
        for (j, PlannedMove { held, until }) in plan.moves.iter().enumerate() {
            let field = format!("players[{i}].moves[{j}]");
            check_move(&field, held, until.is_some(), controls)?;
            if let Some(until) = until {
                until.check(&format!("{field}.until"), &plan.name, plans)?;
            }
        }
    }
    Ok(())
}
