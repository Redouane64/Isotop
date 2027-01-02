// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What several players do in the same game, and what they wait for.

use crate::command_line::wrong;
use crate::events::What;
use crate::play::{MAX_MOVES, Move, Place, check_length, check_move};
use commands::Error;
use controls::Controls;
use game_shared::TICKS_PER_SECOND;
use net_api::slow::Faults;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use world::{Channel, PlayerName, TalkText, Value};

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
    #[schemars(length(max = MAX_MOVES))]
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
    /// Writes this line into the chat when the move begins, as a player does. The scripts of
    /// the game decide who gets it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = TalkText::MAX_BYTES))]
    pub say: Option<String>,
    /// What the game calls the kind of line that `say` writes, such as `team`. None unless
    /// given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = Channel::MAX_BYTES))]
    pub channel: Option<String>,
}

impl PlannedMove {
    /// The line for the chat, if the move has one.
    pub fn said(&self) -> Option<(Channel, TalkText)> {
        let channel = Channel::new(self.channel.as_deref().unwrap_or_default())?;
        Some((channel, TalkText::new(self.say.as_deref()?)?))
    }

    /// What no schema says about `say` and `channel`.
    fn check_said(&self, field: &str) -> Result<(), Error> {
        let text = self.say.as_deref();
        if text.is_some_and(|text| TalkText::new(text).is_none_or(|line| line.as_str() != text)) {
            let most = TalkText::MAX_BYTES;
            let expected = format!("one line of at most {most} bytes, without spaces around it");
            return Err(wrong(
                &format!("{field}.say"),
                &expected,
                text.unwrap_or_default(),
            ));
        }
        let Some(channel) = &self.channel else {
            return Ok(());
        };
        if text.is_none() {
            return Err(wrong(
                &format!("{field}.channel"),
                "only with say",
                "without",
            ));
        }
        if Channel::new(channel).is_none() {
            return Err(wrong(
                &format!("{field}.channel"),
                Channel::EXPECTED,
                channel,
            ));
        }
        Ok(())
    }
}

/// A value that inputs can give plainly.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Plain {
    Bool(bool),
    Number(f64),
    Text(String),
}

impl From<Plain> for Value {
    fn from(plain: Plain) -> Self {
        match plain {
            Plain::Bool(value) => value.into(),
            Plain::Number(value) => value.into(),
            Plain::Text(value) => value.into(),
        }
    }
}

impl std::fmt::Display for Plain {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Bool(value) => value.fmt(f),
            Self::Number(value) => value.fmt(f),
            Self::Text(value) => value.fmt(f),
        }
    }
}

/// One of these: something that happens to an entity, with `entity` and `is`; a value of
/// an entity, with `entity`, `property` and one of `equals`, `above` and `below`; a place,
/// with `at`, of this player, or of the `entity` or the other `player` that is named; or
/// what another player has done, with `player` and `finished`.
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
    /// A property of the entity, whose value is compared with `equals`, `above` or `below`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    property: Option<String>,
    /// The property has this value: a number, `true`, `false` or a text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    equals: Option<Plain>,
    /// The property is a number above this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    above: Option<f64>,
    /// The property is a number below this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    below: Option<f64>,
    /// The name of another player.
    #[serde(default)]
    player: Option<String>,
    /// This player is at this place: x, y and if wanted z of their feet, in metres. With
    /// `player`, the other player is there. With `entity`, the middle of its shapes is.
    #[serde(default)]
    #[schemars(length(min = 2, max = 3), inner(range(min = -1000.0, max = 1000.0)))]
    at: Option<Vec<f32>>,
    /// How close to the place is enough, in metres. 0.5 unless given.
    #[serde(default)]
    #[schemars(range(min = 0.1, max = 100.0))]
    within: Option<f32>,
    /// The other player has finished so many moves. 0 is as soon as they have joined.
    #[serde(default)]
    #[schemars(range(min = 0, max = MAX_MOVES))]
    finished: Option<usize>,
}

/// The same as [`Until`], once that has been checked.
pub enum Awaited<'a> {
    Event {
        entity: &'a str,
        what: What,
        from_now: bool,
    },
    Value {
        entity: &'a str,
        property: &'a str,
        is: Compared<'a>,
    },
    Place {
        of: Of<'a>,
        at: &'a [f32],
        within: f32,
    },
    Moves {
        player: &'a str,
        count: usize,
    },
}

/// Whose place counts.
#[derive(Clone, Copy)]
pub enum Of<'a> {
    /// The player who waits.
    Myself,
    Player(&'a str),
    Entity(&'a str),
}

/// What a value has to be.
#[derive(Clone, Copy)]
pub enum Compared<'a> {
    Equals(&'a Plain),
    Above(f64),
    Below(f64),
}

impl Compared<'_> {
    pub fn is_so(self, value: &Value) -> bool {
        match (self, value) {
            (Self::Equals(Plain::Bool(wanted)), Value::Bool(value)) => wanted == value,
            (Self::Equals(Plain::Number(wanted)), Value::Number(value)) => wanted == value,
            (Self::Equals(Plain::Text(wanted)), Value::Text(value)) => wanted == value,
            (Self::Above(limit), Value::Number(value)) => *value > limit,
            (Self::Below(limit), Value::Number(value)) => *value < limit,
            _ => false,
        }
    }
}

impl std::fmt::Display for Compared<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Equals(Plain::Number(value)) => brief(*value).fmt(f),
            Self::Equals(value) => value.fmt(f),
            Self::Above(limit) => write!(f, "above {}", brief(*limit)),
            Self::Below(limit) => write!(f, "below {}", brief(*limit)),
        }
    }
}

/// A number for people, which stays short however large or small it is.
fn brief(number: f64) -> String {
    let plain = number.to_string();
    match plain.len() {
        ..=12 => plain,
        _ => format!("{number:.3e}"),
    }
}

const WITHIN: f32 = 0.5;

impl Until {
    /// `None` if something is missing.
    pub fn awaited(&self) -> Option<Awaited<'_>> {
        let entity = self.entity.as_deref();
        if let (Some(entity), Some(what)) = (entity, self.is) {
            let from_now = self.from_now;
            return Some(Awaited::Event {
                entity,
                what,
                from_now,
            });
        }
        if let (Some(entity), Some(property)) = (entity, &self.property) {
            let is = match (&self.equals, self.above, self.below) {
                (Some(value), ..) => Compared::Equals(value),
                (None, Some(limit), _) => Compared::Above(limit),
                (None, None, Some(limit)) => Compared::Below(limit),
                (None, None, None) => return None,
            };
            return Some(Awaited::Value {
                entity,
                property,
                is,
            });
        }
        let player = self.player.as_deref();
        if let Some(at) = &self.at {
            let of = match (entity, player) {
                (Some(entity), _) => Of::Entity(entity),
                (None, Some(player)) => Of::Player(player),
                (None, None) => Of::Myself,
            };
            let within = self.within.unwrap_or(WITHIN);
            return Some(Awaited::Place { of, at, within });
        }
        let count = self.finished?;
        Some(Awaited::Moves {
            player: player?,
            count,
        })
    }

    /// What no schema says: what belongs together, and that the other player exists.
    fn check(&self, field: &str, own_name: &str, plans: &[Plan]) -> Result<(), Error> {
        let wrong = |name: &str, expected: &str, found: &str| {
            Err(wrong(&format!("{field}.{name}"), expected, found))
        };
        // What says what to wait for, what that needs, and what else may come with it.
        let (kind, needs, may_have): (_, &[_], &[_]) = if self.finished.is_some() {
            ("finished", &["player"], &[])
        } else if self.is.is_some() {
            ("is", &["entity"], &["from_now"])
        } else if self.property.is_some() {
            ("property", &["entity"], &["equals", "above", "below"])
        } else if self.at.is_some() {
            ("at", &[], &["entity", "player", "within"])
        } else if self.entity.is_some() {
            let expected = "what has to happen to the entity, or a property or at";
            return wrong("is", expected, "nothing");
        } else if self.player.is_some() {
            return wrong("at", "a place or finished moves", "neither");
        } else {
            let expected = "an entity with is or property, a player with finished, or at";
            return wrong("entity", expected, "none of them");
        };
        for (name, is_given) in [
            ("entity", self.entity.is_some()),
            ("is", self.is.is_some()),
            ("from_now", self.from_now),
            ("property", self.property.is_some()),
            ("equals", self.equals.is_some()),
            ("above", self.above.is_some()),
            ("below", self.below.is_some()),
            ("player", self.player.is_some()),
            ("at", self.at.is_some()),
            ("within", self.within.is_some()),
            ("finished", self.finished.is_some()),
        ] {
            if needs.contains(&name) && !is_given {
                return wrong(name, &format!("a name, which {kind} needs"), "nothing");
            }
            if is_given && name != kind && !needs.contains(&name) && !may_have.contains(&name) {
                let expected = format!("nothing, because it does not go with {kind}");
                return wrong(name, &expected, "a value");
            }
        }
        let limits = [
            self.equals.is_some(),
            self.above.is_some(),
            self.below.is_some(),
        ];
        let limits = limits.iter().filter(|is_given| **is_given).count();
        if kind == "property" && limits != 1 {
            let found = if limits == 0 { "none" } else { "several" };
            return wrong("equals", "one of equals, above and below", found);
        }
        let Some(player) = &self.player else {
            return Ok(());
        };
        if self.entity.is_some() {
            let expected = "an entity or a player, or neither for the place of this player";
            return wrong("player", expected, "both");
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
        match self.finished {
            Some(count) if count > other.moves.len() => {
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
        let moves = moves.into_iter().map(|held| PlannedMove {
            held,
            until: None,
            say: None,
            channel: None,
        });
        Self::alone_with(start, moves.collect())
    }

    /// The same, with moves that can wait and write.
    pub fn alone_with(start: Option<Place>, moves: Vec<PlannedMove>) -> Self {
        Self {
            name: String::new(),
            start,
            moves,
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
        check_planned(&format!("players[{i}].moves"), plan, plans, controls)?;
    }
    Ok(())
}

/// The moves of the only player, who can wait and write as several can.
pub fn check_alone(plan: &Plan, controls: &Controls) -> Result<(), Error> {
    check_planned("moves", plan, std::slice::from_ref(plan), controls)
}

/// The moves of one player, which the input has in `field`.
fn check_planned(
    field: &str,
    plan: &Plan,
    plans: &[Plan],
    controls: &Controls,
) -> Result<(), Error> {
    for (j, planned) in plan.moves.iter().enumerate() {
        let field = format!("{field}[{j}]");
        check_move(&field, &planned.held, planned.until.is_some(), controls)?;
        if let Some(until) = &planned.until {
            until.check(&format!("{field}.until"), &plan.name, plans)?;
        }
        planned.check_said(&field)?;
    }
    let moves = plan.moves.iter().map(|planned| &planned.held);
    check_length(field, plan.joins_after, moves)
}
