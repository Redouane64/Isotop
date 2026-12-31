// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The text file about the actions of a game. It can come from a stranger.

use std::collections::{BTreeMap, HashMap};

use assets::{Name, Source};
use project::{Error, Line, MAX_SETTINGS_BYTES, Project, SettingsFile, ShortName};
use requests::Request;
use serde::Deserialize;

use crate::Key;

pub const MAX_ACTIONS: usize = 64;
/// Actions that only mean something to the game.
pub const MAX_OWN: usize = 16;
const MAX_KEYS: usize = 8;

/// The actions of a game. No key belongs to two of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Controls {
    pub(crate) actions: BTreeMap<ShortName, Action>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    /// For players to read.
    pub label: String,
    /// The first one is what players are told.
    pub keys: Vec<Key>,
    pub effect: Effect,
    /// Whether players can choose other keys.
    pub is_changeable: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Engine(Does),
    Asks(Request),
    /// Nothing by itself: the game reacts to it. These have the numbers from 0, in the
    /// order of their names.
    Own(u8),
}

/// What the movement and the view of the engine understand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Does {
    Forward,
    Back,
    Left,
    Right,
    Walk,
    Jump,
    Duck,
    Use,
    NextCamera,
    /// This and `Reload` go away when weapons move to scripts.
    Fire,
    Reload,
}

#[derive(Deserialize)]
struct File(BTreeMap<ShortName, Written>);

impl SettingsFile for File {
    const FILE: &str = "controls";
}

/// An action as the file has it.
#[derive(Deserialize)]
#[serde(try_from = "Fields")]
struct Written {
    label: Option<Line>,
    keys: Vec<Key>,
    /// Without one, it is the game's own.
    effect: Option<Effect>,
    is_changeable: bool,
}

#[derive(Deserialize)]
#[serde(
    deny_unknown_fields,
    expecting = "a table for an action, such as [jump]"
)]
struct Fields {
    label: Option<Line>,
    #[serde(default)]
    keys: Vec<Key>,
    does: Option<Does>,
    request: Option<Request>,
    #[serde(default = "yes")]
    changeable: bool,
}

fn yes() -> bool {
    true
}

impl TryFrom<Fields> for Written {
    type Error = String;

    fn try_from(file: Fields) -> Result<Self, String> {
        if file.keys.len() > MAX_KEYS {
            return Err(format!("too many keys, expected at most {MAX_KEYS}"));
        }
        let effect = match (file.does, file.request) {
            (Some(_), Some(_)) => {
                return Err("an action can't do two things, expected `does` or `request`".into());
            }
            // Two of them could press each other forever.
            (_, Some(Request::Press(_))) => {
                return Err("a key can't press another action, expected another request".into());
            }
            (does, request) => does.map(Effect::Engine).or(request.map(Effect::Asks)),
        };
        Ok(Self {
            label: file.label,
            keys: file.keys,
            effect,
            is_changeable: file.changeable,
        })
    }
}

/// The controls of the engine, for games that have none of their own.
impl Default for Controls {
    fn default() -> Self {
        Self::read(include_bytes!("default.toml")).expect("a test reads this file")
    }
}

impl Controls {
    pub fn read(file: &[u8]) -> Result<Self, Error> {
        let mistake = |message: String, fix: &str| Error {
            file: File::FILE.into(),
            line: None,
            message,
            fix: Some(fix.into()),
        };
        let File(written) = project::parse(file)?;
        if written.len() > MAX_ACTIONS {
            let message = format!("a game can have {MAX_ACTIONS} actions, and these are more");
            return Err(mistake(message, "remove some"));
        }
        let mut owners: HashMap<Key, &ShortName> = HashMap::new();
        for (name, action) in &written {
            for key in &action.keys {
                if let Some(other) = owners.insert(*key, name) {
                    let (other, name) = (&**other, &**name);
                    let message =
                        format!("the key `{key}` is there twice, for `{other}` and `{name}`");
                    return Err(mistake(message, "choose another key for one of them"));
                }
            }
        }
        let mut own = 0;
        let actions = written.into_iter().map(|(name, action)| {
            let effect = action.effect.unwrap_or_else(|| {
                own += 1;
                Effect::Own((own - 1) as u8)
            });
            let action = Action {
                label: action.label.as_deref().unwrap_or(&name).into(),
                keys: action.keys,
                effect,
                is_changeable: action.is_changeable,
            };
            (name, action)
        });
        let actions = actions.collect();
        if own > MAX_OWN {
            let message = format!(
                "{own} actions have neither `does` nor `request`, and a game can have {MAX_OWN}"
            );
            return Err(mistake(message, "remove some, or say what they do"));
        }
        Ok(Self { actions })
    }

    /// Sorted by name.
    pub fn actions(&self) -> impl Iterator<Item = (&ShortName, &Action)> {
        self.actions.iter()
    }

    pub fn get(&self, name: &ShortName) -> Option<&Action> {
        self.actions.get(name)
    }

    /// The action that has this key.
    pub fn with_key(&self, key: Key) -> Option<(&ShortName, &Action)> {
        self.actions()
            .find(|(_, action)| action.keys.contains(&key))
    }

    /// The names of the game's own actions, by their numbers.
    pub fn own(&self) -> impl Iterator<Item = &ShortName> {
        let own = |action: &Action| matches!(action.effect, Effect::Own(_));
        self.actions()
            .filter(move |(_, action)| own(action))
            .map(|(name, _)| name)
    }

    /// The key to tell players about.
    pub fn key_that(&self, does: Does) -> Option<Key> {
        let mut actions = self.actions.values();
        actions.find_map(|action| match action.effect == Effect::Engine(does) {
            true => action.keys.first().copied(),
            false => None,
        })
    }
}

/// The controls that a project chose for this map, or for all maps without one, and the
/// name of their file. If there is no such file, or if it can't be read, they are those
/// of the engine and have no name. The error and the log then say why.
pub fn load(
    project: Option<&Project>,
    map: Option<&str>,
) -> (Option<ShortName>, Controls, Option<Error>) {
    // No map has an empty name.
    let chosen = project.and_then(|project| {
        let play = project.settings.play(map.unwrap_or_default());
        Some((project, play.controls?))
    });
    let Some((project, name)) = chosen else {
        return Default::default();
    };
    let file = format!("controls/{}.toml", &*name);
    let bytes = Name::new(&file).and_then(|name| project.files().read(&name, MAX_SETTINGS_BYTES));
    let read = match bytes {
        Ok(bytes) => Controls::read(&bytes),
        Err(error) => Err(Error {
            file: String::new(),
            line: None,
            message: error.to_string(),
            fix: Some("add it, or name another file as `controls` in isotope.toml".into()),
        }),
    };
    match read {
        Ok(controls) => (Some(name), controls, None),
        Err(error) => {
            let error = Error { file, ..error };
            tracing::warn!(
                file = error.file,
                line = error.line,
                error = error.message,
                "the keys are those of the engine"
            );
            (None, Controls::default(), Some(error))
        }
    }
}
