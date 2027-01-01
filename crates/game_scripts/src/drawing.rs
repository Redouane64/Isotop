// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What scripts show in the view `scripts` to whoever develops the game.

use crate::functions::{List, Results, unexpected};
use crate::surroundings::rgb;
use debug_shapes::{SCRIPTS, Shape, WHITE};
use script_api::{Kind, Parameter, Value};
use std::time::Duration;

const MAX_SECONDS: f64 = 60.0;

pub(crate) fn define(list: &mut List) {
    let input = Parameter::new;
    let place = |name, description| input(name, Kind::Vector, description);
    // What every one of them has at the end.
    let with_rest = |mut inputs: Vec<Parameter>| {
        let color = "Red, green and blue from 0 to 255. White unless given";
        let seconds = "How long it stays, up to 60. Only in this step unless given, which is \
                       enough for what `tick` draws each time";
        inputs.push(input("color", Kind::Vector, color).optional());
        inputs.push(input("seconds", Kind::Number, seconds).optional());
        inputs
    };
    list.while_running(
        "debug_line",
        "Draws a line in the world for whoever develops the game. Only players who may cheat and \
         look at the view `scripts` see it. For all others it does nothing, so it can stay in a \
         finished game.",
        with_rest(vec![
            place("from", "Where it starts"),
            place("to", "Where it ends"),
        ]),
        vec![],
        |_, inputs| match inputs {
            [Value::Vector(from), Value::Vector(to), color, seconds] => {
                show(color, seconds, || Shape::line(*from, *to))
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "debug_box",
        "Draws the edges of an upright box in the world, as `debug_line` does.",
        with_rest(vec![
            place("min", "Its lowest corner"),
            place("max", "Its highest corner"),
        ]),
        vec![],
        |_, inputs| match inputs {
            [Value::Vector(min), Value::Vector(max), color, seconds] => {
                show(color, seconds, || Shape::cuboid(*min, *max))
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "debug_sphere",
        "Draws a sphere in the world, as `debug_line` does.",
        with_rest(vec![
            place("center", "Its middle"),
            input("radius", Kind::Number, "In metres"),
        ]),
        vec![],
        |_, inputs| match inputs {
            [Value::Vector(center), Value::Number(radius), color, seconds] => {
                show(color, seconds, || Shape::sphere(*center, *radius as f32))
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "debug_label",
        "Writes a short text at a place in the world, as `debug_line` draws. Walls don't hide it.",
        with_rest(vec![
            place("place", "Where its middle is"),
            input(
                "text",
                Kind::Text,
                "One line. What comes after 64 bytes is cut off",
            ),
        ]),
        vec![],
        |_, inputs| match inputs {
            [Value::Vector(place), Value::Text(text), color, seconds] => {
                show(color, seconds, || Shape::label(*place, text))
            }
            _ => unexpected(),
        },
    );
}

/// Mistakes are found also while nobody looks.
fn show(color: &Value, seconds: &Value, shape: impl FnOnce() -> Shape) -> Results {
    let color = match color {
        Value::Vector(color) => rgb(*color)?,
        _ => WHITE,
    };
    let time = match seconds {
        Value::Number(seconds) if (0.0..=MAX_SECONDS).contains(seconds) => {
            Some(Duration::from_secs_f64(*seconds))
        }
        Value::Number(_) => return Err(format!("`seconds` must be from 0 to {MAX_SECONDS}")),
        _ => None,
    };
    if debug_shapes::is_on(SCRIPTS) {
        let shape = shape().color(color);
        match time {
            Some(time) => debug_shapes::keep(SCRIPTS, shape, time),
            None => debug_shapes::draw(SCRIPTS, shape),
        }
    }
    Ok(vec![])
}
