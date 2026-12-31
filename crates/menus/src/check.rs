// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::collections::BTreeMap;

use project::Error;
use requests::Request;

use crate::file::{Kind, Menu, Step};

/// Something outside of the menus that one of them names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needed<'a> {
    /// A file in the folder `textures`, `sounds` or `music`, without its ending.
    Picture(&'a str),
    Sound(&'a str),
    Music(&'a str),
    /// Such as `maps/start.map`.
    Map(&'a str),
    Setting(&'a str),
    Action(&'a str),
}

/// Finds what menus name but the game doesn't have. `menus` have their names without
/// the folder and the ending, and `has` says what there is besides them.
pub fn check(menus: &BTreeMap<String, Menu>, has: impl Fn(Needed) -> bool) -> Vec<Error> {
    let mut mistakes = Vec::new();
    for (name, menu) in menus {
        let mut need = |line: Option<usize>, needed: Needed| {
            if has(needed) {
                return;
            }
            let (message, fix) = match needed {
                Needed::Picture(name) => missing_file("textures", name, "png"),
                Needed::Sound(name) => missing_file("sounds", name, "wav"),
                Needed::Music(name) => missing_file("music", name, "ogg"),
                Needed::Map(map) => (
                    format!("there is no {map}"),
                    "write the name of a map".into(),
                ),
                Needed::Setting(name) => missing("setting", name),
                Needed::Action(name) => missing("action", name),
            };
            mistakes.push(mistake(name, line, message, fix));
        };
        if let Some(picture) = &menu.background.picture {
            need(None, Needed::Picture(picture));
        }
        if let Some(music) = &menu.music {
            need(None, Needed::Music(music));
        }
        for sound in [&menu.sounds.moved, &menu.sounds.choose]
            .into_iter()
            .flatten()
        {
            need(None, Needed::Sound(sound));
        }
        let mut opened = Vec::new();
        for part in menu.parts() {
            let line = Some(menu.line(part));
            let does: Vec<&Request> = match &part.get_ref().kind {
                Kind::Picture { name, .. } => {
                    need(line, Needed::Picture(name));
                    continue;
                }
                Kind::Setting { name, .. } => {
                    need(line, Needed::Setting(name));
                    continue;
                }
                Kind::Key { action, .. } => {
                    need(line, Needed::Action(action));
                    continue;
                }
                Kind::Button { does, .. } => does.iter().collect(),
                Kind::Saves { does, .. } => {
                    let asked = does.iter().filter_map(|step| match step {
                        Step::Ask(request) => Some(request),
                        Step::SaveIt | Step::DeleteIt => None,
                    });
                    asked.collect()
                }
                Kind::Text(_) | Kind::Space(_) | Kind::Progress(_) => continue,
            };
            for request in does {
                match request {
                    Request::Open(other) => opened.push((line, other)),
                    Request::Play(Some(map)) => need(line, Needed::Map(map)),
                    Request::Press(action) => need(line, Needed::Action(action)),
                    _ => {}
                }
            }
        }
        for (line, other) in opened {
            if !menus.contains_key(&**other) {
                let (message, fix) = missing_file("menus", other, "toml");
                mistakes.push(mistake(name, line, message, fix));
            }
        }
    }
    mistakes
}

fn mistake(menu: &str, line: Option<usize>, message: String, fix: String) -> Error {
    Error {
        file: format!("menus/{menu}.toml"),
        line,
        message,
        fix: Some(fix),
    }
}

fn missing_file(folder: &str, name: &str, ending: &str) -> (String, String) {
    let file = format!("{folder}/{name}.{ending}");
    (
        format!("there is no {file}"),
        format!("add {file}, or write another name"),
    )
}

fn missing(what: &str, name: &str) -> (String, String) {
    (
        format!("the game has no {what} `{name}`"),
        format!("add the {what}, or write the name of another"),
    )
}
