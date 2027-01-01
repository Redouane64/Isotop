// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What scripts do with what players write to each other, and with the lists of players.

use crate::functions::{Host, List, Results, short, to_world, unexpected};
use script_api::{Kind, Parameter, Value};
use std::collections::BTreeSet;
use world::{Channel, PlayerId, Sent, TalkText, World};

pub(crate) fn define(list: &mut List) {
    let input = Parameter::new;
    let player = || input("player", Kind::Player, "Which one");
    list.while_running(
        "send_text",
        "Sends a line to players, such as one that a script heard of with `said`. The view \
         scripts and menus of the game show it, and without them nobody sees it. 256 can be \
         sent in a step, and more are left out.",
        vec![
            input(
                "text",
                Kind::Text,
                "One line. What comes after 200 bytes is cut off, and nothing is sent if \
                 there is nothing to read in it",
            ),
            input(
                "from",
                Kind::Player,
                "Who wrote it. Nothing if the game itself says it. From someone who has left, \
                 nothing is sent",
            )
            .optional(),
            input(
                "to",
                Kind::Any,
                "A player or a list of players. Those who have left are skipped, and an empty \
                 list is nobody. Whoever wrote the text only gets it if they are in it. Everyone \
                 unless given",
            )
            .optional(),
            input(
                "channel",
                Kind::Text,
                "What the game calls this kind of text, such as `team`: up to 32 small letters, \
                 digits, `-` and `_`. None unless given",
            )
            .optional(),
        ],
        vec![],
        send_text,
    );
    list.while_running(
        "player_name",
        "Tells what a player is called. Two players never have the same name at a time, but \
         names can look alike, and everyone can choose any. So never decide by a name who may do \
         something.",
        vec![player()],
        vec![input("name", Kind::Text, "One line of up to 32 bytes")],
        |host, inputs| {
            let [Value::Player(id)] = inputs else {
                return unexpected();
            };
            host.player(*id)?;
            // The server lists everyone who plays, but a world in a test has no server.
            let name = host.world.listed(*id).map(|listed| listed.name.as_str());
            Ok(vec![Value::Text(name.unwrap_or_default().into())])
        },
    );
    list.while_running(
        "player_delay",
        "Tells how long the connection of a player takes, there and back.",
        vec![player()],
        vec![input(
            "seconds",
            Kind::Number,
            "Until the server hears what they did about what it told them",
        )],
        |host, inputs| {
            let [Value::Player(id)] = inputs else {
                return unexpected();
            };
            host.player(*id)?;
            let delay = host.world.listed(*id).map_or(0.0, |listed| listed.delay);
            Ok(vec![Value::Number(delay.into())])
        },
    );
    list.while_running(
        "set_column",
        "Puts a value beside the name of a player in lists of players, such as points. The game \
         of everyone is told it, also of those who can't see the player. It ends when the player \
         leaves, and a saved game does not keep it.",
        vec![
            player(),
            input(
                "column",
                Kind::Text,
                "What view scripts and menus call it: up to 32 small letters, digits, `-` and \
                 `_`. A player can have 8",
            ),
            input(
                "value",
                Kind::Any,
                "A number, true or false, or a text of up to 32 bytes. Nothing takes it away",
            )
            .optional(),
        ],
        vec![],
        |host, inputs| {
            let [Value::Player(id), Value::Text(column), value] = inputs else {
                return unexpected();
            };
            let value = match value {
                Value::Nothing => None,
                Value::Player(_) | Value::Entity(_) | Value::List(_) => {
                    return Err("players, entities and lists can't be in a column".into());
                }
                value => Some(to_world(value)?),
            };
            host.world.set_column(*id, column, value)?;
            Ok(vec![])
        },
    );
}

fn send_text(host: &mut Host, inputs: &[Value]) -> Results {
    let [Value::Text(text), from, to, channel] = inputs else {
        return unexpected();
    };
    short(text)?;
    let channel = match channel {
        Value::Text(name) => {
            let channel = Channel::new(name);
            channel.ok_or_else(|| format!("`channel` needs {}", Channel::EXPECTED))?
        }
        _ => Channel::default(),
    };
    let to = match to {
        Value::Nothing => None,
        Value::Player(id) => Some(there(&host.world, [*id].into())),
        Value::List(players) => {
            let players = players.iter().map(|player| match player {
                Value::Player(id) => Ok(*id),
                _ => Err("`to` can only have players in its list"),
            });
            Some(there(&host.world, players.collect::<Result<_, _>>()?))
        }
        _ => return Err("`to` must be: player or list of players".into()),
    };
    let from = match from {
        // It must not look as if the game said it, and nobody could mute them any more.
        Value::Player(id) if host.world.player(*id).is_none() => return Ok(vec![]),
        Value::Player(id) => Some(*id),
        _ => None,
    };
    if let Some(text) = TalkText::new(text) {
        // More than fits in a step is left out.
        host.world.send_text(Sent {
            from,
            channel,
            text,
            to,
        });
    }
    Ok(vec![])
}

/// Those of them who still play, each once.
fn there(world: &World, players: BTreeSet<PlayerId>) -> Vec<PlayerId> {
    let there = world.players().iter().map(|player| player.id);
    there.filter(|id| players.contains(id)).collect()
}
