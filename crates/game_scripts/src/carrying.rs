// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What scripts know about things in the hands of players, and how they take them out.

use crate::functions::{List, text, unexpected};
use script_api::{Kind, Parameter, Value};

pub(crate) fn define(list: &mut List) {
    let input = Parameter::new;
    let player = || input("player", Kind::Player, "Which one");
    list.while_running(
        "carrier",
        "Tells which player carries an entity, such as a crate that they picked up.",
        vec![input("entity", Kind::Entity, "Which one")],
        vec![input("player", Kind::Player, "Nothing if nobody carries it").optional()],
        |host, inputs| match inputs {
            [Value::Entity(id)] => {
                let carrier = host.world.carrier(*id).map_err(text)?;
                Ok(vec![carrier.map_or(Value::Nothing, Value::Player)])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "player_carries",
        "Tells which entity a player carries. What they hold as an item, from `player_hold`, \
         does not count.",
        vec![player()],
        vec![input("entity", Kind::Entity, "Nothing if they carry none").optional()],
        |host, inputs| match inputs {
            [Value::Player(id)] => {
                host.player(*id)?;
                let carried = host.world.carried(*id);
                Ok(vec![carried.map_or(Value::Nothing, Value::Entity)])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "player_let_go",
        "Takes what a player carries out of their hands, without throwing it. It is then where \
         they held it, and goes on from there as its type decides: a `pushable` falls. They can \
         pick it up again at once, so when they may is up to the game.",
        vec![player()],
        vec![
            input(
                "entity",
                Kind::Entity,
                "What they carried. Nothing if they carried none",
            )
            .optional(),
        ],
        |host, inputs| match inputs {
            [Value::Player(id)] => {
                host.player(*id)?;
                let Some(carried) = host.world.carried(*id) else {
                    return Ok(vec![Value::Nothing]);
                };
                host.world.put_down(carried).map_err(text)?;
                Ok(vec![Value::Entity(carried)])
            }
            _ => unexpected(),
        },
    );
}
