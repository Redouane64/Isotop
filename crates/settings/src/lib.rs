// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a player can choose: the settings of the engine and those that a game adds, all
//! by name, and where they are kept. `docs/settings.md` describes them.
//!
//! Nothing here is shown or applied. A menu shows the settings that the game names in
//! it, and whoever a setting is for looks at [`Settings::changed`] now and then.

mod edit;
mod engine;
mod file;
mod known;
mod store;

pub use engine::{AUTOMATIC_NAME, name};
pub use file::GameSettings;

use std::fmt;
use std::path::Path;
use std::time::Duration;

use project::{Error, Project};
use texts::Texts;

use known::{Kind, Known};
use store::Folders;

/// How long a setting is tried out before it goes back.
pub const TRIAL: Duration = Duration::from_secs(15);
/// How long no setting changes before they are written. Someone who drags a slider
/// changes one many times.
const QUIET: Duration = Duration::from_secs(1);

/// The value of a setting, and which others it can have. This decides how it looks.
#[derive(Clone, Debug, PartialEq)]
pub enum Setting {
    Switch(bool),
    /// `step` is above 0. Each press of a key changes the value by it.
    Number {
        value: f64,
        min: f64,
        max: f64,
        step: f64,
    },
    Choice {
        value: String,
        /// The values, each with what the person reads.
        choices: Vec<(String, String)>,
    },
    Text {
        value: String,
        max_chars: usize,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Switch(bool),
    Number(f64),
    /// Also one of the choices.
    Text(String),
}

/// Why a setting stays as it is.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// There is no setting with this name.
    Unknown,
    /// It can't have this value. The text says which ones it can have.
    Wrong(String),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Unknown => write!(f, "there is no such setting"),
            Self::Wrong(expected) => write!(f, "the setting needs {expected}"),
        }
    }
}

impl std::error::Error for Refused {}

/// One of [`Settings::list`].
#[derive(Clone, Debug, PartialEq)]
pub struct Listed<'a> {
    pub name: &'a str,
    /// What the game calls it. Its name if the game says nothing.
    pub label: &'a str,
    pub setting: Setting,
}

/// What someone has seen of the settings. The default is nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look(u64);

/// Applies until it is kept or its time is over. It is stored nowhere, so it is also
/// gone after a crash.
#[derive(Debug)]
struct Trial {
    name: String,
    value: Value,
    end: Duration,
}

/// All settings, with what this player chose. The default has only those of the engine,
/// and stores nothing.
#[derive(Debug)]
pub struct Settings {
    all: Vec<Known>,
    folders: Folders,
    trial: Option<Trial>,
    /// Counts the changes, for [`Look`].
    changes: u64,
    now: Duration,
    save_at: Option<Duration>,
}

impl Default for Settings {
    fn default() -> Self {
        Self::new(GameSettings::default())
    }
}

impl Settings {
    /// Stores nothing.
    pub fn new(game: GameSettings) -> Self {
        Self {
            all: game.0,
            folders: Folders::default(),
            trial: None,
            changes: 1,
            now: Duration::ZERO,
            save_at: None,
        }
    }

    /// Those of a project, or only the engine's, with what is stored in the
    /// [`project::user_folder`]. Mistakes in the files that hold for all games are
    /// errors. What makes no sense in the player's file for this game is left out.
    pub fn open(user_folder: Option<&Path>, project: Option<&Project>) -> Result<Self, Error> {
        let game = match project {
            Some(project) => GameSettings::of(project)?,
            None => GameSettings::default(),
        };
        let mut settings = Self::new(game);
        if let Some(user) = user_folder {
            let name = project.map(|project| &project.settings.name);
            settings.folders = Folders {
                user: Some(user.into()),
                game: name.map(|name| project::game_folder(user, name)),
            };
            settings.folders.load(&mut settings.all)?;
        }
        Ok(settings)
    }

    /// Those of a game that a server gave to this player. What they chose for all games
    /// applies too, but nothing that they do in this game changes it. What belongs to the
    /// game is in `game_folder`.
    pub fn open_visited(
        user_folder: Option<&Path>,
        game_folder: Option<&Path>,
        project: &Project,
    ) -> Result<Self, Error> {
        let mut settings = Self::new(GameSettings::of(project)?);
        settings.folders = Folders {
            user: user_folder.map(Into::into),
            game: game_folder.map(Into::into),
        };
        settings.folders.load(&mut settings.all)?;
        settings.folders.user = None;
        Ok(settings)
    }

    /// The renderers that people can choose from, by the names in this program.
    /// Before this, there is only the choice of none.
    pub fn offer_renderers<'a>(&mut self, names: impl IntoIterator<Item = &'a str>) {
        let Some(known) = self.find_mut(name::RENDERER) else {
            return;
        };
        let Kind::Choice(choices) = &mut known.kind else {
            return;
        };
        choices.truncate(1);
        choices.extend(names.into_iter().map(|name| (name.into(), name.into())));
        if let Some(chosen) = &known.stored
            && !known.kind.allows(chosen)
        {
            tracing::warn!(renderer = ?chosen, "this program has no such renderer");
        }
    }

    /// The languages that people can choose from. Before this, there is only the one that
    /// a game is written in.
    pub fn offer_languages(&mut self, texts: &Texts) {
        let old = self.value(name::LANGUAGE);
        let Some(known) = self.find_mut(name::LANGUAGE) else {
            return;
        };
        let languages = texts.languages();
        let languages = languages.map(|(code, name)| (code.into(), name.into()));
        known.kind = Kind::Choice(languages.collect());
        known.usual = Value::Text(texts.usual().into());
        if self.value(name::LANGUAGE) != old {
            self.mark(name::LANGUAGE);
        }
    }

    /// The value with everything that it can be, for a menu.
    pub fn get(&self, name: &str) -> Option<Setting> {
        let known = self.find(name)?;
        Some(known.kind.with(self.value_of(known)))
    }

    pub fn value(&self, name: &str) -> Option<Value> {
        Some(self.value_of(self.find(name)?))
    }

    /// For a setting that is known to be a number. Any other is 0.
    pub fn number(&self, name: &str) -> f64 {
        match self.value(name) {
            Some(Value::Number(number)) => number,
            _ => 0.0,
        }
    }

    /// For a setting that is known to be on or off. Any other is off.
    pub fn is_on(&self, name: &str) -> bool {
        self.value(name) == Some(Value::Switch(true))
    }

    /// For a setting that is known to be a text or a choice. Any other is empty.
    pub fn text(&self, name: &str) -> String {
        match self.value(name) {
            Some(Value::Text(text)) => text,
            _ => String::new(),
        }
    }

    /// The one of [`Settings::offer_languages`] that the player reads.
    pub fn language(&self) -> String {
        self.text(name::LANGUAGE)
    }

    /// The only renderer to use, if the player chose one that this program has.
    pub fn renderer(&self) -> Option<String> {
        match self.value(name::RENDERER)? {
            Value::Text(name) if name != engine::AUTOMATIC => Some(name),
            _ => None,
        }
    }

    /// Those of the engine first, and then those of the game in the order of its file.
    pub fn list(&self) -> impl Iterator<Item = Listed<'_>> {
        self.all.iter().map(|known| Listed {
            name: &known.name,
            label: known.label.as_deref().unwrap_or(&known.name),
            setting: known.kind.with(self.value_of(known)),
        })
    }

    /// Changes a setting for good. It is stored a second later, or with [`save`](Self::save).
    pub fn set(&mut self, name: &str, value: Value) -> Result<(), Refused> {
        let value = self.check(name, value)?;
        let is_none = name == name::RENDERER && value == Value::Text(engine::AUTOMATIC.into());
        self.store(name, (!is_none).then_some(value));
        Ok(())
    }

    /// Goes back to the value that the game chose, or else the engine.
    pub fn reset(&mut self, name: &str) -> Result<(), Refused> {
        self.find(name).ok_or(Refused::Unknown)?;
        self.store(name, None);
        Ok(())
    }

    /// Does what a menu should do with a new value: one that can make the game
    /// unusable is tried out, and any other is set.
    pub fn change(&mut self, name: &str, value: Value, now: Duration) -> Result<(), Refused> {
        match [name::RENDERER, name::FULL_SCREEN, name::TEXT_SIZE].contains(&name) {
            true => self.try_out(name, value, now),
            false => self.set(name, value),
        }
    }

    /// Changes a setting until [`TRIAL`] is over, or for good with [`keep`](Self::keep).
    /// Another one that is being tried out goes back at once.
    pub fn try_out(&mut self, name: &str, value: Value, now: Duration) -> Result<(), Refused> {
        let value = self.check(name, value)?;
        if self.trial.as_ref().is_some_and(|trial| trial.name != name) {
            self.end_trial();
        }
        self.now = now;
        self.trial = Some(Trial {
            name: name.into(),
            value,
            end: now + TRIAL,
        });
        self.mark(name);
        Ok(())
    }

    /// Stores what is being tried out, if anything.
    pub fn keep(&mut self) {
        if let Some(Trial { name, value, .. }) = self.trial.take() {
            // It was checked when the trial began.
            let _ = self.set(&name, value);
        }
    }

    /// The seconds until what is being tried out goes back. `None` if nothing is.
    pub fn trial(&self) -> Option<u32> {
        let left = self.trial.as_ref()?.end.saturating_sub(self.now);
        Some(left.as_secs_f32().ceil() as u32)
    }

    /// The settings that may have another value than at the last look: all of them at the
    /// first. Everybody who looks has their own `look`.
    pub fn changed(&self, look: &mut Look) -> Vec<&str> {
        let last = std::mem::replace(look, Look(self.changes));
        let changed = self.all.iter().filter(|known| known.changed > last.0);
        changed.map(|known| &*known.name).collect()
    }

    /// To be called now and then, such as in every frame, with the same clock as
    /// [`try_out`](Self::try_out). Ends a trial, and stores what changed.
    pub fn update(&mut self, now: Duration) {
        self.now = now;
        if self.trial.as_ref().is_some_and(|trial| trial.end <= now) {
            self.end_trial();
        }
        if self.save_at.is_some_and(|at| at <= now) {
            self.save();
        }
    }

    /// Stores at once what was set, such as before the program ends. What fails is
    /// reported and tried again with the next change.
    pub fn save(&mut self) {
        if self.save_at.take().is_some() {
            self.folders.save(&mut self.all);
        }
    }

    fn end_trial(&mut self) {
        if let Some(trial) = self.trial.take() {
            self.mark(&trial.name);
        }
    }

    fn check(&self, name: &str, value: Value) -> Result<Value, Refused> {
        let kind = &self.find(name).ok_or(Refused::Unknown)?.kind;
        let value = match value {
            // Without the tiny errors of adding many steps.
            Value::Number(n) => Value::Number((n * 1e6).round() / 1e6),
            value => value,
        };
        match kind.allows(&value) {
            true => Ok(value),
            false => Err(Refused::Wrong(kind.expected())),
        }
    }

    /// `name` is known. Whoever sets a setting no longer tries it out.
    fn store(&mut self, name: &str, value: Option<Value>) {
        self.trial.take_if(|trial| trial.name == name);
        if let Some(known) = self.find_mut(name) {
            known.stored = value;
            known.is_unsaved = true;
        }
        self.mark(name);
        self.save_at = Some(self.now + QUIET);
    }

    fn mark(&mut self, name: &str) {
        self.changes += 1;
        let changes = self.changes;
        if let Some(known) = self.find_mut(name) {
            known.changed = changes;
        }
    }

    fn find(&self, name: &str) -> Option<&Known> {
        self.all.iter().find(|known| known.name == name)
    }

    fn find_mut(&mut self, name: &str) -> Option<&mut Known> {
        self.all.iter_mut().find(|known| known.name == name)
    }

    fn value_of(&self, known: &Known) -> Value {
        match &self.trial {
            Some(trial) if trial.name == known.name => trial.value.clone(),
            _ => known.value(),
        }
    }
}
