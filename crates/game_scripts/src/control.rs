// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How scripts let players control something other than themselves.

use crate::functions::{Host, List, Results, text, unexpected};
use glam::Vec3;
use script_api::{Kind, Parameter, Value};
use std::f32::consts::PI;
use world::{LookLimits, View};

pub(crate) fn define(list: &mut List) {
    let input = Parameter::new;
    let player = || input("player", Kind::Player, "Which one");
    list.while_running(
        "player_control",
        "Lets a player control an entity instead of themselves, such as a camera or a crane, \
         until they leave, the entity is gone or a script ends it. They stand still meanwhile \
         and hold nothing that reacts to keys. What the entity does is up to its script, with \
         `player_look`, `player_wish`, `is_held` and `was_pressed`. The use key reaches the \
         entity as `used`, wherever the player looks, even if the map says `use false`. \
         Calling this again for the same entity only changes their view.",
        vec![
            player(),
            input(
                "entity",
                Kind::Entity,
                "What they control, instead of what they did before. Nothing ends it",
            )
            .optional(),
            input(
                "camera",
                Kind::Vector,
                "The place from where they see, which then moves and turns with the entity. \
                 The direction stays up to them. At the end, they look where they did before. \
                 Unless given, they see as always",
            )
            .optional(),
            input(
                "direction",
                Kind::Vector,
                "Where they look at first, and the middle of what the next two allow. As before \
                 unless given",
            )
            .optional(),
            input(
                "aside",
                Kind::Number,
                "How far they can look to each side of it, in degrees. All around unless given",
            )
            .optional(),
            input(
                "upward",
                Kind::Number,
                "The same up and down. As far as always unless given",
            )
            .optional(),
        ],
        vec![input(
            "controls",
            Kind::Bool,
            "Whether they control it now. False if someone else does, and then nothing changes",
        )],
        control,
    );
    list.while_running(
        "player_controls",
        "Tells what a player controls.",
        vec![player()],
        vec![
            input(
                "entity",
                Kind::Entity,
                "As in `player_control`. Nothing if they control only themselves",
            )
            .optional(),
        ],
        |host, inputs| match inputs {
            [Value::Player(id)] => {
                host.player(*id)?;
                let control = host.world.controlled(*id);
                let entity = control.map(|control| Value::Entity(control.entity));
                Ok(vec![entity.unwrap_or(Value::Nothing)])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "controller",
        "Tells who controls an entity.",
        vec![input("entity", Kind::Entity, "Which one")],
        vec![input("player", Kind::Player, "Nothing if nobody does").optional()],
        |host, inputs| match inputs {
            [Value::Entity(id)] => {
                host.world.name(*id).map_err(text)?;
                let player = host.world.controller(*id).map(Value::Player);
                Ok(vec![player.unwrap_or(Value::Nothing)])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "player_wish",
        "Tells where a player wants to go with their keys, also while they can't.",
        vec![player()],
        vec![
            input(
                "forward",
                Kind::Number,
                "1 at full speed where they look, seen from above, and -1 back",
            ),
            input("right", Kind::Number, "The same to the right"),
        ],
        |host, inputs| match inputs {
            [Value::Player(id)] => {
                let player = host.player(*id)?;
                let (sin, cos) = player.yaw.sin_cos();
                let ways = [Vec3::new(cos, sin, 0.0), Vec3::new(sin, -cos, 0.0)];
                let share = |way: Vec3| Value::Number(player.wish.dot(way).into());
                Ok(ways.map(share).to_vec())
            }
            _ => unexpected(),
        },
    );
}

fn control(host: &mut Host, inputs: &[Value]) -> Results {
    let [Value::Player(id), entity, camera, direction, aside, upward] = inputs else {
        return unexpected();
    };
    host.player(*id)?;
    let Value::Entity(entity) = entity else {
        host.world.end_control(*id);
        return Ok(vec![Value::Bool(false)]);
    };
    let degrees = |value: &Value, name: &str| match value {
        Value::Number(degrees) if (0.0..=180.0).contains(degrees) => {
            Ok((*degrees as f32).to_radians().min(PI))
        }
        Value::Number(_) => Err(format!("`{name}` must be from 0 to 180")),
        _ => Ok(PI),
    };
    let (aside, upward) = (degrees(aside, "aside")?, degrees(upward, "upward")?);
    let middle = match direction {
        Value::Vector(direction) => Some(*direction),
        _ if aside < PI || upward < PI => Some(host.player(*id)?.direction),
        _ => None,
    };
    let limits = |middle| {
        let limits = LookLimits::new(middle, aside, upward);
        limits.ok_or("`direction` has no length")
    };
    let view = View {
        camera: match camera {
            Value::Vector(place) => Some(*place),
            _ => None,
        },
        limits: middle.map(limits).transpose()?,
    };
    let controls = host.world.control(*id, *entity, view).map_err(text)?;
    Ok(vec![Value::Bool(controls)])
}
