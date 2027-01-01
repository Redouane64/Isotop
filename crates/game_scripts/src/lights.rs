// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lights that scripts give to players and to what moves.

use crate::functions::{List, text, unexpected};
use crate::surroundings::rgb;
use glam::Vec3;
use script_api::{Kind, Parameter, Value};
use world::{Carrier, Light, LightOwner, ProjectileId};

pub fn define(list: &mut List) {
    let input = Parameter::new;
    let radius = || {
        let what = "Where its light ends, in metres, from 0.1 to 50";
        input("radius", Kind::Number, what)
    };
    let color = || {
        let what = "Red, green and blue from 0 to 255. White unless given";
        input("color", Kind::Vector, what).optional()
    };
    let brightness = || {
        let what = "As for a [`light` of a map](maps.md#light), up to 100. 1 unless given";
        input("brightness", Kind::Number, what).optional()
    };
    let offset = || {
        let what = "How far it is from the eyes of a player, in metres: forward, to the left and \
                    up, as they look. For an entity, from the middle of its shapes: along the \
                    axes of the map, and turning with them. For anything else, along these axes";
        input("offset", Kind::Vector, what).optional()
    };
    list.while_running(
        "set_light",
        "Gives something a light that moves along with it, until `take_light` or until it is \
         gone. Each has one at most, so this replaces the last one. It casts no shadows. 64 can \
         shine at once, counting each `moving-light` of the map, and one more is a mistake. \
         Saved games don't keep it, but `tick` can set it again and again: the same light goes \
         on as it is.",
        vec![
            input(
                "carrier",
                Kind::Any,
                "A player, an entity with shapes, or the number of a flight from `launch`",
            ),
            radius(),
            color(),
            brightness(),
            input(
                "angle",
                Kind::Number,
                "Makes it a spotlight, this wide from edge to edge: 1 to 170 degrees. It shines \
                 all around unless given",
            )
            .optional(),
            input(
                "direction",
                Kind::Vector,
                "Where a spotlight points, with the axes of `offset`. Along the first one \
                 unless given, which for a player is where they look",
            )
            .optional(),
            offset(),
        ],
        vec![],
        |host, inputs| {
            let [
                carrier,
                Value::Number(radius),
                color,
                brightness,
                angle,
                direction,
                offset,
            ] = inputs
            else {
                return unexpected();
            };
            let (owner, carrier) = owner(carrier)?;
            let mut light = light(*radius, color, brightness, offset)?;
            light = match (angle, direction) {
                (Value::Number(angle), Value::Vector(way)) => light.spot(*angle as f32, *way)?,
                (Value::Number(angle), _) => light.spot(*angle as f32, Vec3::X)?,
                (_, Value::Vector(_)) => return Err("`direction` needs an `angle`".into()),
                _ => light,
            };
            let set = host.world.set_light(owner, carrier, light);
            set.map_err(text)?;
            Ok(vec![])
        },
    );
    list.while_running(
        "take_light",
        "Takes away the light that `set_light` gave. Without one, nothing happens.",
        vec![input("carrier", Kind::Any, "As for `set_light`")],
        vec![],
        |host, inputs| {
            let [carrier] = inputs else {
                return unexpected();
            };
            host.world.take_light(owner(carrier)?.0);
            Ok(vec![])
        },
    );
    list.while_running(
        "flash_light",
        "Shows a light for a moment, which fades evenly and casts no shadows. 32 can be seen at \
         once, and then the oldest ends.",
        vec![
            input(
                "carrier",
                Kind::Any,
                "A place in the world where it stays, or what it moves along with, as for \
                 `set_light`",
            ),
            input("seconds", Kind::Number, "Until it is dark again, up to 10"),
            radius(),
            color(),
            brightness(),
            offset(),
        ],
        vec![],
        |host, inputs| {
            let [
                carrier,
                Value::Number(seconds),
                Value::Number(radius),
                color,
                brightness,
                offset,
            ] = inputs
            else {
                return unexpected();
            };
            let carrier = match carrier {
                Value::Vector(place) => Carrier::Place(*place),
                other => match owner(other) {
                    Ok((_, carrier)) => carrier,
                    Err(why) => return Err(format!("{why}, or a vector")),
                },
            };
            let light = light(*radius, color, brightness, offset)?;
            let shown = host.world.flash_light(carrier, light, *seconds as f32);
            shown.map_err(text)?;
            Ok(vec![])
        },
    );
}

/// What has the light, and moves it.
fn owner(carrier: &Value) -> Result<(LightOwner, Carrier), String> {
    match carrier {
        Value::Player(id) => Ok((LightOwner::Player(*id), Carrier::Player(*id))),
        Value::Entity(id) => Ok((LightOwner::Entity(*id), Carrier::Entity(*id))),
        Value::Number(number) => {
            let id = *number as u32;
            if f64::from(id) != *number {
                return Err("no flight has this number".into());
            }
            let id = ProjectileId(id);
            Ok((LightOwner::Flight(id), Carrier::Flight(id)))
        }
        _ => Err("`carrier` must be: player, entity or the number of a flight".into()),
    }
}

/// One that shines all around.
fn light(radius: f64, color: &Value, brightness: &Value, offset: &Value) -> Result<Light, String> {
    let color = match color {
        Value::Vector(color) => rgb(*color)?,
        _ => [255; 3],
    };
    let brightness = match brightness {
        Value::Number(brightness) => *brightness as f32,
        _ => 1.0,
    };
    let light = Light::new(color, brightness, radius as f32)?;
    match offset {
        Value::Vector(offset) => light.at(*offset),
        _ => Ok(light),
    }
}
