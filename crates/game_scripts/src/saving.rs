// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What scripts ask of the program around the world, to save, load and change the map,
//! what they keep meanwhile, and the rules of the server.

use crate::functions::{List, short, text, to_script, to_world, unexpected};
use project::{Checked, MapPath, Rule, ShortName};
use script_api::{Kind, Parameter, Value};
use world::Ask;

/// `checked` is what became of the text.
fn check<R: Rule>(input: &str, checked: Option<Checked<R>>) -> Result<String, String> {
    match checked {
        Some(text) => Ok((*text).into()),
        None => Err(format!("`{input}` needs {}", R::EXPECTED)),
    }
}

pub(crate) fn define(list: &mut List) {
    let input = Parameter::new;
    let game = || input("name", Kind::Text, "The game chooses it, such as `quick`");
    let short_name = || {
        input(
            "name",
            Kind::Text,
            "Up to 32 small letters, digits, `-` and `_`",
        )
    };
    list.while_running(
        "save_game",
        "Saves the game after this step, instead of what was saved under the same name. Only for \
         someone who plays alone. On a server for several players it does nothing.",
        vec![game()],
        vec![],
        |host, inputs| {
            let [Value::Text(name)] = inputs else {
                return unexpected();
            };
            let name = check("name", ShortName::new(name))?;
            host.world.ask(Ask::Save(name));
            Ok(vec![])
        },
    );
    list.while_running(
        "load_game",
        "Goes on from a saved game after this step, for example when the player has died. Only for \
         someone who plays alone. If there is no such game, nothing happens.",
        vec![input("name", Kind::Text, "The newest unless given").optional()],
        vec![],
        |host, inputs| {
            let name = match inputs {
                [Value::Text(name)] => Some(check("name", ShortName::new(name))?),
                [Value::Nothing] => None,
                _ => return unexpected(),
            };
            host.world.ask(Ask::Load(name));
            Ok(vec![])
        },
    );
    list.while_running(
        "change_map",
        "Ends this map after this step and starts another. What `keep` keeps goes along, and so \
         does what the player holds if they play alone. Everything else on the new map is new. On a \
         server it changes the map for everyone once it is loaded, which can take seconds. Until then \
         this map goes on, but what `keep` keeps later is lost. If it fails, the game goes on and the \
         server doesn't try this map again.",
        vec![
            input("map", Kind::Text, "Its file, such as `maps/next.map`"),
            input(
                "place",
                Kind::Text,
                "The name of an entity on that map. The player appears where its property `place` \
                 says, or else on top of its shapes, and goes on looking and moving the same way. \
                 At a spawn unless given, and always on a server for several players",
            )
            .optional(),
        ],
        vec![],
        |host, inputs| {
            let [Value::Text(map), place] = inputs else {
                return unexpected();
            };
            let map = check("map", MapPath::new(map))?;
            let place = match place {
                Value::Text(place) => {
                    short(place)?;
                    Some(place.clone())
                }
                _ => None,
            };
            host.world.ask(Ask::ChangeMap { map, place });
            Ok(vec![])
        },
    );
    list.while_running(
        "keep",
        "Keeps a value for the whole game: on the next maps, and in saved games. All scripts share \
         these values, up to 256.",
        vec![
            short_name(),
            input(
                "value",
                Kind::Any,
                "A number, a vector, true or false, or a text of up to 256 bytes. Forgets the \
                 name unless given",
            )
            .optional(),
        ],
        vec![],
        |host, inputs| {
            let [Value::Text(name), value] = inputs else {
                return unexpected();
            };
            let name = check("name", ShortName::new(name))?;
            let value = match value {
                Value::Nothing => None,
                Value::Player(_) | Value::Entity(_) | Value::List(_) => {
                    return Err("players, entities and lists can't be kept".into());
                }
                value => Some(to_world(value)?),
            };
            host.world.keep(&name, value).map_err(text)?;
            Ok(vec![])
        },
    );
    list.while_running(
        "kept",
        "Tells a value that `keep` has kept, on this map or an earlier one.",
        vec![short_name()],
        vec![input("value", Kind::Any, "Nothing if there is none").optional()],
        |host, inputs| {
            let [Value::Text(name)] = inputs else {
                return unexpected();
            };
            let value = host.world.kept().get(name);
            Ok(vec![value.map_or(Value::Nothing, to_script)])
        },
    );
    list.while_running(
        "server_rule",
        "Tells what the owner of the server chose for a rule of the game, in the settings of the \
         server under `[rules]`. The game gives each rule its name and its meaning. Nothing if \
         the owner didn't set it, and always for someone who plays alone, so add the usual value \
         with `or`. For a rule that can be `false`, compare with `nil` instead.",
        vec![short_name()],
        vec![input("value", Kind::Any, "A number, true or false, or a text").optional()],
        |host, inputs| {
            let [Value::Text(name)] = inputs else {
                return unexpected();
            };
            let name = check("name", ShortName::new(name))?;
            let value = host.world.rule(&name);
            Ok(vec![value.map_or(Value::Nothing, to_script)])
        },
    );
}
