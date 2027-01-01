// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What view scripts know about everyone in the game, and what they wrote.

use crate::functions::{Host, List, Results, to_script, unexpected};
use script_api::{Kind, Parameter, Value};
use world::ListedPlayer;

pub(crate) fn define(list: &mut List) {
    let input = Parameter::new;
    let number = || input("number", Kind::Number, "As in `players`");
    list.add(
        "players",
        "Lists everyone in the game, also those whom this player can't see. Each has a number, \
         which nobody else gets later.",
        vec![],
        vec![input(
            "numbers",
            Kind::List(&Kind::Number),
            "The smallest first",
        )],
        |host, _, _| {
            let players = host.known()?.players.iter();
            let numbers = players.map(|player| Value::Number(player.number.into()));
            Ok(vec![Value::List(numbers.collect())])
        },
    );
    list.add(
        "own_number",
        "Tells which of the `players` this one is.",
        vec![],
        vec![
            input(
                "number",
                Kind::Number,
                "Nothing until the server has told it",
            )
            .optional(),
        ],
        |host, _, _| {
            let mut players = host.known()?.players.iter();
            let own = players.find(|player| player.is_you);
            Ok(vec![own.map_or(Value::Nothing, |own| {
                Value::Number(own.number.into())
            })])
        },
    );
    list.add(
        "player_name",
        "Tells what a player is called. They chose it, so it can be anything.",
        vec![number()],
        vec![
            input(
                "name",
                Kind::Text,
                "One line of up to 32 bytes. Nothing for someone who has left",
            )
            .optional(),
        ],
        |host, inputs, _| {
            let player = player(host, inputs)?;
            let name = player.map(|player| Value::Text(player.name.as_str().into()));
            Ok(vec![name.unwrap_or(Value::Nothing)])
        },
    );
    list.add(
        "player_delay",
        "Tells how long the connection of a player takes, there and back.",
        vec![number()],
        vec![
            input(
                "seconds",
                Kind::Number,
                "Nothing until it is known, and for someone who has left",
            )
            .optional(),
        ],
        |host, inputs, _| {
            let delay = player(host, inputs)?.and_then(|player| player.delay);
            let delay = delay.map(|delay| Value::Number(delay.into()));
            Ok(vec![delay.unwrap_or(Value::Nothing)])
        },
    );
    list.add(
        "player_column",
        "Reads what a script on the server puts beside the name of a player with `set_column`, \
         such as points.",
        vec![number(), input("column", Kind::Text, "As in `set_column`")],
        vec![
            input(
                "value",
                Kind::Any,
                "A number, a text, or true or false. Nothing if the player has none, or has left",
            )
            .optional(),
        ],
        |host, inputs, _| {
            let [number, Value::Text(column)] = inputs else {
                return unexpected();
            };
            let player = player(host, std::slice::from_ref(number))?;
            let value = player.and_then(|player| player.columns.get(column));
            Ok(vec![value.map_or(Value::Nothing, to_script)])
        },
    );
    list.add(
        "is_muted",
        "Tells whether this player wants no texts from another one. A menu can change that.",
        vec![number()],
        vec![input("muted", Kind::Bool, "False for someone who has left")],
        |host, inputs, _| {
            let is_muted = player(host, inputs)?.is_some_and(|player| player.is_muted);
            Ok(vec![Value::Bool(is_muted)])
        },
    );
    list.add(
        "heard_text",
        "Reads one of the last texts that a script on the server sent to this player with \
         `send_text`. Strangers can have written the text and the name, so be ready for \
         anything. `add_text` and `add_part` can show all of them. `draw_text` fails for more \
         than 150 bytes, and `translate` for a text with `{` and `}` in it.",
        vec![input(
            "place",
            Kind::Number,
            "1 for the newest, 2 for the one before it, and so on",
        )],
        vec![
            input(
                "text",
                Kind::Text,
                "One line of up to 200 bytes. Nothing if there are not so many",
            )
            .optional(),
            input(
                "from",
                Kind::Number,
                "The number of who wrote it, who can have left. Nothing if the game said it",
            )
            .optional(),
            input(
                "name",
                Kind::Text,
                "What they were called. Nothing if the game said it",
            )
            .optional(),
            input(
                "channel",
                Kind::Text,
                "What the game calls this kind of text, such as `team`. Empty if it has no name",
            )
            .optional(),
            input("seconds", Kind::Number, "How long ago it arrived").optional(),
        ],
        heard_text,
    );
}

/// `None` for someone who has left.
fn player<'a>(host: &'a Host, inputs: &[Value]) -> Result<Option<&'a ListedPlayer>, String> {
    let [Value::Number(number)] = inputs else {
        return unexpected();
    };
    let mut players = host.known()?.players.iter();
    Ok(players.find(|player| f64::from(player.number) == *number))
}

fn heard_text(host: &mut Host, inputs: &[Value], _: script_api::Line) -> Results {
    let [Value::Number(place)] = inputs else {
        return unexpected();
    };
    if *place < 1.0 || place.fract() != 0.0 {
        return Err("`place` must be a whole number from 1".into());
    }
    // A number that is too large becomes the largest.
    let heard = &host.known()?.heard;
    let place = heard.len().checked_sub(*place as usize);
    let Some(heard) = place.and_then(|place| heard.get(place)) else {
        return Ok(vec![Value::Nothing; 5]);
    };
    let (from, name) = match &heard.from {
        Some((number, name)) => (
            Value::Number((*number).into()),
            Value::Text(name.as_str().into()),
        ),
        None => (Value::Nothing, Value::Nothing),
    };
    Ok(vec![
        Value::Text(heard.text.as_str().into()),
        from,
        name,
        Value::Text(heard.channel.as_str().into()),
        Value::Number(host.now.saturating_sub(heard.at).as_secs_f64()),
    ])
}
