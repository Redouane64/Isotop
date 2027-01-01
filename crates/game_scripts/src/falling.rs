// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How scripts let players go limp and stand up again, and leave bodies behind.

use crate::functions::{Host, List, Results, unexpected};
use glam::Vec3;
use script_api::{Kind, Parameter, Value};
use world::{MAX_LEFT_SECONDS, MAX_PUSH};

pub(crate) fn define(list: &mut List) {
    let input = Parameter::new;
    let player = || input("player", Kind::Player, "Which one");
    let at = || {
        let what = "Only the part of the body nearest to this place gets the push, like a blow. \
                    All parts unless given";
        input("at", Kind::Vector, what).optional()
    };
    list.while_running(
        "player_fall",
        "Lets a player go limp, so that their body falls and rolls like a thing, or pushes one \
         who has fallen already. Their keys don't move them then, and they are in nobody's way, \
         until `player_rise` or `teleport` lets them stand again. When that happens, and what it \
         means, is up to the game. 1024 pushes count in a step.",
        vec![
            player(),
            input(
                "push",
                Kind::Vector,
                "Speed on top of their own, in metres per second, at most 1000 in all. None unless \
                 given. No part gets faster than 40",
            )
            .optional(),
            at(),
        ],
        vec![input(
            "fell",
            Kind::Bool,
            "False if the game has no module that lets bodies fall. If their model has no parts \
             that could fall, they stand again in the next step",
        )],
        |host, inputs| match inputs {
            [Value::Player(id), push, at] => {
                host.player(*id)?;
                let (push, at) = (push_of(push)?, place_of(at));
                Ok(vec![Value::Bool(host.world.fall(*id, push, at))])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "player_rise",
        "Lets a player who has fallen stand up at once, at the nearest place with room, at most a \
         metre from the middle of their body. Without room, nothing happens, and the script can \
         try again in a later step. Nobody stands up by themselves: when they do is up to the \
         game.",
        vec![player()],
        vec![input(
            "stands",
            Kind::Bool,
            "False if there is no room, or if they have not fallen",
        )],
        |host, inputs| match inputs {
            [Value::Player(id)] => {
                host.player(*id)?;
                Ok(vec![Value::Bool(host.world.rise(*id))])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "player_fallen",
        "Tells whether a player has fallen, and where they lie.",
        vec![player()],
        vec![
            input(
                "place",
                Kind::Vector,
                "The middle of their body. Nothing while they stand",
            )
            .optional(),
        ],
        |host, inputs| match inputs {
            [Value::Player(id)] => {
                host.player(*id)?;
                let place = host.world.fallen(*id).map(Value::Vector);
                Ok(vec![place.unwrap_or(Value::Nothing)])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "player_leave_body",
        "Leaves a limp body behind that looks as the player does now. It belongs to nobody, and \
         nothing happens to the player. When to do that, and what the body means, is up to the \
         game. 16 can lie around at once, and then the oldest goes.",
        vec![
            player(),
            input("seconds", Kind::Number, "When it goes, from 0 to 600"),
            input("push", Kind::Vector, "As in `player_fall`").optional(),
            at(),
        ],
        vec![input(
            "left",
            Kind::Bool,
            "False if the game has no module that lets bodies fall. If the model of the player has \
             no parts that could fall, no body appears",
        )],
        leave_body,
    );
}

fn leave_body(host: &mut Host, inputs: &[Value]) -> Results {
    let [Value::Player(id), Value::Number(seconds), push, at] = inputs else {
        return unexpected();
    };
    host.player(*id)?;
    if !(0.0..=f64::from(MAX_LEFT_SECONDS)).contains(seconds) {
        return Err(format!("`seconds` must be from 0 to {MAX_LEFT_SECONDS}"));
    }
    let (push, at) = (push_of(push)?, place_of(at));
    let left = host.world.leave_body(*id, *seconds as f32, push, at);
    Ok(vec![Value::Bool(left)])
}

fn push_of(push: &Value) -> Result<Vec3, String> {
    match push {
        Value::Vector(push) if push.length() <= MAX_PUSH => Ok(*push),
        Value::Vector(_) => Err(format!("`push` can have {MAX_PUSH} metres per second")),
        _ => Ok(Vec3::ZERO),
    }
}

fn place_of(at: &Value) -> Option<Vec3> {
    match at {
        Value::Vector(at) => Some(*at),
        _ => None,
    }
}
