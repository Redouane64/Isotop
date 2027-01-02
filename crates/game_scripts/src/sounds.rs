// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Sounds that go on, which scripts give to players and to what moves.

use crate::functions::{List, text, unexpected};
use crate::lights::owner;
use crate::surroundings::SOUND_RANGE;
use script_api::{Kind, Parameter, Value};
use world::OngoingSound;

/// In seconds.
const FADE: f64 = 0.5;

pub fn define(list: &mut List) {
    let input = Parameter::new;
    list.while_running(
        "set_sound",
        "Gives something a sound that goes on without a pause and moves along with it, until \
         `take_sound` or until it is gone. Each has one at most. Setting another volume or \
         distance changes the one that is heard, without starting it again, and setting the same \
         one again changes nothing. 128 can go on at once, counting each `sound_source` of the \
         map, and one more is a mistake.",
        vec![
            input(
                "carrier",
                Kind::Any,
                "A player, an entity with shapes, or the number of a flight from `launch`",
            ),
            input("sound", Kind::Text, "As for `play_sound`"),
            input(
                "distance",
                Kind::Number,
                "How many metres away it becomes silent, up to 1000. 22 unless given",
            )
            .optional(),
            input(
                "volume",
                Kind::Number,
                "From 0 for silent to 1 for as loud as the file. 1 unless given",
            )
            .optional(),
            input(
                "fade",
                Kind::Number,
                "How many seconds it takes to come, to go and to change, up to 60. 0.5 unless \
                 given",
            )
            .optional(),
        ],
        vec![],
        |host, inputs| {
            let [carrier, Value::Text(name), distance, volume, fade] = inputs else {
                return unexpected();
            };
            let (owner, carrier) = owner(carrier)?;
            let number = |value: &Value, otherwise| match value {
                Value::Number(number) => *number as f32,
                _ => otherwise as f32,
            };
            let sound = OngoingSound::new(
                name,
                number(distance, SOUND_RANGE),
                number(volume, 1.0),
                number(fade, FADE),
            )?;
            let set = host.world.set_ongoing(owner, carrier, sound);
            set.map_err(text)?;
            Ok(vec![])
        },
    );
    list.while_running(
        "take_sound",
        "Ends the sound that `set_sound` gave, which fades out. Without one, nothing happens.",
        vec![input("carrier", Kind::Any, "As for `set_sound`")],
        vec![],
        |host, inputs| {
            let [carrier] = inputs else {
                return unexpected();
            };
            host.world.take_ongoing(owner(carrier)?.0);
            Ok(vec![])
        },
    );
}
