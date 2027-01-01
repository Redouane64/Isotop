// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::collections::BTreeMap;

use project::Error;
use requests::Request;

use crate::file::{Kind, Menu, Players, Question, Servers, Step};
use crate::style::StyleFile;

/// Something that a menu names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needed<'a> {
    /// Without the folder and the ending.
    Menu(&'a str),
    /// A file in the folder `textures`, `sounds` or `music`, without its ending.
    Picture(&'a str),
    Sound(&'a str),
    Music(&'a str),
    /// A file in the folder `fonts`, without its ending, or one of the engine's own.
    Font(&'a str),
    /// Such as `maps/start.map`.
    Map(&'a str),
    Setting(&'a str),
    Action(&'a str),
}

impl Menu {
    /// Everything that it names, with the lines of its parts.
    pub fn needs(&self) -> Vec<(Option<usize>, Needed<'_>)> {
        let mut needs = Vec::new();
        needs.extend(self.like.as_deref().map(Needed::Menu));
        let background = self.background.as_ref();
        let picture = background.and_then(|background| background.picture.as_deref());
        needs.extend(picture.map(Needed::Picture));
        needs.extend(self.music.as_deref().map(Needed::Music));
        let style = self.style.as_ref();
        needs.extend(style.and_then(font).map(Needed::Font));
        let sounds = self.sounds.iter();
        let sounds = sounds.flat_map(|sounds| [&sounds.moved, &sounds.choose]);
        needs.extend(sounds.flatten().map(|name| Needed::Sound(name)));
        let mut needs: Vec<_> = needs.into_iter().map(|needed| (None, needed)).collect();
        for part in self.parts() {
            let line = Some(self.line(part));
            let mut asked: Vec<&Request> = Vec::new();
            let part = part.get_ref();
            needs.extend(font(&part.style).map(|font| (line, Needed::Font(font))));
            match &part.kind {
                Kind::Messages(messages) => {
                    needs.extend(messages.fonts().map(|font| (line, Needed::Font(font))));
                }
                Kind::Picture { name, .. } => needs.push((line, Needed::Picture(name))),
                Kind::Setting { name, .. } => needs.push((line, Needed::Setting(name))),
                Kind::Key { action, .. } => needs.push((line, Needed::Action(action))),
                Kind::Button { does, .. } | Kind::Say { does, .. } => asked.extend(does),
                Kind::Saves { does, .. } => {
                    asked.extend(does.iter().filter_map(|step| match step {
                        Step::Ask(request) => Some(request),
                        Step::SaveIt | Step::DeleteIt => None,
                    }))
                }
                Kind::Text(_)
                | Kind::Space(_)
                | Kind::Progress(_)
                | Kind::Players(_)
                | Kind::Servers(_)
                | Kind::Address(_) => {}
            }
            needs.extend(asked.into_iter().filter_map(|request| {
                let needed = match request {
                    Request::Open(menu) => Needed::Menu(menu),
                    Request::Play(Some(map)) => Needed::Map(map),
                    Request::Press(action) => Needed::Action(action),
                    _ => return None,
                };
                Some((line, needed))
            }));
        }
        needs
    }

    /// Everything in it that people read, with the lines of its parts.
    pub fn texts(&self) -> Vec<(usize, &str)> {
        let mut texts = Vec::new();
        for part in self.parts() {
            let line = self.line(part);
            let mut add = |text| texts.push((line, String::as_str(text)));
            let question = match &part.get_ref().kind {
                Kind::Text(text) | Kind::Setting { text, .. } => {
                    add(text);
                    &None
                }
                Kind::Button { text, question, .. } => {
                    add(text);
                    question
                }
                Kind::Key { text, waiting, .. } => {
                    text.iter().for_each(&mut add);
                    add(waiting);
                    &None
                }
                Kind::Saves {
                    question, empty, ..
                } => {
                    empty.iter().for_each(&mut add);
                    question
                }
                Kind::Say { text, .. } | Kind::Address(text) => {
                    text.iter().for_each(&mut add);
                    &None
                }
                Kind::Players(Players { table, .. }) => {
                    table.texts().for_each(&mut add);
                    &None
                }
                Kind::Messages(messages) => {
                    messages.texts().for_each(&mut add);
                    &None
                }
                Kind::Servers(Servers { table, .. }) => {
                    table.texts().for_each(&mut add);
                    &None
                }
                Kind::Picture { .. } | Kind::Space(_) | Kind::Progress(_) => &None,
            };
            if let Some(Question { asks, yes, no }) = question {
                [asks, yes, no].into_iter().for_each(&mut add);
            }
        }
        texts
    }
}

fn font(style: &StyleFile) -> Option<&str> {
    style.font.as_deref()
}

/// Finds what menus name but the game doesn't have. `menus` have their names without
/// the folder and the ending, and `has` says what there is besides them. It is also
/// asked for menus that are missing here, because their files may have a mistake.
pub fn check(menus: &BTreeMap<String, Menu>, has: impl Fn(Needed) -> bool) -> Vec<Error> {
    let mut mistakes = Vec::new();
    for (name, menu) in menus {
        for (line, needed) in menu.needs() {
            let is_there = matches!(needed, Needed::Menu(other) if menus.contains_key(other));
            if is_there || has(needed) {
                continue;
            }
            let (message, fix) = match needed {
                Needed::Menu(name) => missing_file("menus", name, "toml"),
                Needed::Picture(name) => missing_file("textures", name, "png"),
                Needed::Sound(name) => missing_file("sounds", name, "wav"),
                Needed::Music(name) => missing_file("music", name, "ogg"),
                Needed::Font(name) => missing_file("fonts", name, "ttf"),
                Needed::Map(map) => (
                    format!("there is no {map}"),
                    "write the name of a map".into(),
                ),
                Needed::Setting(name) => missing("setting", name),
                Needed::Action(name) => missing("action", name),
            };
            mistakes.push(mistake(name, line, message, fix));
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
