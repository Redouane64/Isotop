// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The file in which a game adds settings of its own and changes those of the engine. It
//! can come from a stranger.

use std::fmt;
use std::marker::PhantomData;
use std::ops::Range;

use project::{Error, Line, MAX_SETTINGS_BYTES, Project, SettingsFile, ShortName, line_at};
use serde::de::{self, Deserialize, Deserializer, MapAccess, Visitor};
use serde_spanned::Spanned;

use crate::known::{Home, Kind, Known};
use crate::{Value, engine, name};

/// In a project, and in the folder for one game of a person.
pub const FILE: &str = "settings.toml";
const MAX_SETTINGS: usize = 64;
const MAX_CHOICES: usize = 64;
/// Numbers beyond this say nothing to anybody.
const MAX_NUMBER: f64 = 1e9;
/// How many steps a slider can have.
const MAX_STEPS: f64 = 10_000.0;

/// The settings that a game has: those of the engine as it wants them, and its own. The
/// default has only the engine's.
#[derive(Clone, Debug)]
pub struct GameSettings(pub(crate) Vec<Known>);

impl Default for GameSettings {
    fn default() -> Self {
        Self(engine::settings())
    }
}

impl GameSettings {
    /// A project without the file only has those of the engine.
    pub fn of(project: &Project) -> Result<Self, Error> {
        let file = project.read_own(FILE, MAX_SETTINGS_BYTES)?;
        file.map_or(Ok(Self::default()), |file| Self::read(&file))
    }

    pub fn read(file: &[u8]) -> Result<Self, Error> {
        let File(tables) = project::parse(file)?;
        let mut all = engine::settings();
        for (name, table) in tables.0 {
            let (place, table) = (table.span(), table.into_inner());
            let known = all.iter_mut().find(|known| known.name == *name);
            let added = match known {
                Some(known) => table.change(known).map(|()| None),
                None => table.own(&name, place).map(Some),
            };
            all.extend(added.map_err(|wrong| Error {
                file: FILE.into(),
                line: Some(line_at(file, wrong.place.start)),
                message: format!("{}: {}", &*name, wrong.message),
                fix: Some(wrong.fix),
            })?);
        }
        Ok(Self(all))
    }
}

struct File(Pairs<Spanned<Table>, MAX_SETTINGS>);

impl<'de> Deserialize<'de> for File {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Pairs::deserialize(deserializer).map(Self)
    }
}

impl SettingsFile for File {
    const FILE: &str = FILE;
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, expecting = "a table")]
struct Table {
    label: Option<Line>,
    usual: Option<Spanned<Value>>,
    from: Option<Spanned<Number>>,
    to: Option<Spanned<Number>>,
    step: Option<Spanned<Number>>,
    choices: Option<Spanned<Pairs<Line, MAX_CHOICES>>>,
}

struct Wrong {
    place: Range<usize>,
    message: String,
    fix: String,
}

fn wrong(place: Range<usize>, message: &str, fix: impl Into<String>) -> Wrong {
    Wrong {
        place,
        message: message.into(),
        fix: fix.into(),
    }
}

impl Table {
    /// A setting of the game.
    fn own(self, name: &str, place: Range<usize>) -> Result<Known, Wrong> {
        let Some(usual) = &self.usual else {
            let fix = "add usual: true or false, a number or a text";
            return Err(wrong(place, "has no usual value", fix));
        };
        let kind = match usual.get_ref() {
            Value::Switch(_) => Kind::Switch,
            Value::Text(_) => Kind::Text,
            Value::Number(_) => {
                let (Some(from), Some(to)) = (&self.from, &self.to) else {
                    let message = "a number needs from and to";
                    let fix = "add the smallest number as from, and the largest as to";
                    return Err(wrong(usual.span(), message, fix));
                };
                let (min, max) = (from.get_ref().0, to.get_ref().0);
                let step = (max - min) / 20.0;
                Kind::Number { min, max, step }
            }
        };
        let usual = usual.get_ref().clone();
        let mut known = Known::new(name, kind, usual, Home::Game, &[name]);
        self.change(&mut known)?;
        Ok(known)
    }

    /// Narrows what a setting can be, and gives it another usual value.
    fn change(self, known: &mut Known) -> Result<(), Wrong> {
        let limits = [&self.from, &self.to, &self.step].into_iter().flatten();
        let limits = limits.map(Spanned::span).next();
        let choices = self.choices.as_ref().map(Spanned::span);
        let usual = self.usual.as_ref().map(Spanned::span);
        let depends_on = match &*known.name {
            name::RENDERER => Some("the computer"),
            name::LANGUAGE => Some("the files in the folder texts"),
            _ => None,
        };
        if let Some(depends_on) = depends_on
            && let Some(place) = usual.or(limits.clone()).or(choices.clone())
        {
            let message = format!("it depends on {depends_on}, so a game can only give it a label");
            return Err(wrong(place, &message, "remove this"));
        }
        match (&mut known.kind, limits, choices) {
            (Kind::Number { min, max, step }, _, None) => {
                [*min, *max, *step] = self.limits([*min, *max, *step])?;
            }
            (Kind::Number { .. } | Kind::Switch, _, Some(place)) => {
                let fix = "remove them, or write a text as usual";
                return Err(wrong(place, "choices are only for texts", fix));
            }
            (_, Some(place), _) => {
                let message = "from, to and step are only for numbers";
                let fix = "remove them, or write a number as usual";
                return Err(wrong(place, message, fix));
            }
            (_, None, _) => {}
        }
        if let Some(choices) = self.choices {
            let place = choices.span();
            let choices = choices.into_inner().0.into_iter();
            let choices = choices.map(|(name, label)| (name.to_string(), label.to_string()));
            known.kind = Kind::Choice(choices.collect());
            if known.kind == Kind::Choice(Vec::new()) {
                return Err(wrong(place, "there are no choices", "add at least one"));
            }
        }
        match (self.usual, &known.kind, &mut known.usual) {
            (Some(usual), kind, _) if !kind.allows(usual.get_ref()) => {
                let expected = kind.expected();
                let message = format!("the usual value must be {expected}");
                return Err(wrong(usual.span(), &message, format!("write {expected}")));
            }
            (Some(new), _, usual) => *usual = new.into_inner(),
            // What is usual in the engine can be too much for this game.
            (None, Kind::Number { min, max, .. }, Value::Number(n)) => *n = n.max(*min).min(*max),
            (None, kind @ Kind::Choice(choices), usual) if !kind.allows(usual) => {
                *usual = Value::Text(choices[0].0.clone());
            }
            _ => {}
        }
        known.label = self.label.map(|label| label.to_string());
        Ok(())
    }

    /// The smallest number, the largest and the step, within those that there are.
    fn limits(&self, [least, most, usual_step]: [f64; 3]) -> Result<[f64; 3], Wrong> {
        let ends = [&self.from, &self.to];
        for end in ends.into_iter().flatten() {
            if least < most && !(least..=most).contains(&end.get_ref().0) {
                let message = format!("the engine takes only {least} to {most}");
                let fix = format!("write a number from {least} to {most}");
                return Err(wrong(end.span(), &message, fix));
            }
        }
        let or = |new: &Option<Spanned<Number>>, old| new.as_ref().map_or(old, |n| n.get_ref().0);
        let (from, to) = (or(&self.from, least), or(&self.to, most));
        if let Some(end) = self.to.as_ref().or(self.from.as_ref())
            && from >= to
        {
            let fix = "write a larger number as to";
            return Err(wrong(end.span(), "from must be less than to", fix));
        }
        let range = to - from;
        let Some(step) = &self.step else {
            return Ok([from, to, usual_step.min(range)]);
        };
        let smallest = range / MAX_STEPS;
        if !(smallest..=range).contains(&step.get_ref().0) {
            let message = format!("the step must be from {smallest} to {range}");
            let fix = "write a twentieth of what is between from and to";
            return Err(wrong(step.span(), &message, fix));
        }
        Ok([from, to, step.get_ref().0])
    }
}

/// One that is not too large.
#[derive(Clone, Copy)]
struct Number(f64);

impl<'de> Deserialize<'de> for Number {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        project::number_within(deserializer, -MAX_NUMBER..=MAX_NUMBER).map(Self)
    }
}

impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Any;
        impl Visitor<'_> for Any {
            type Value = Value;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("true, false, a number or a text")
            }

            fn visit_bool<E: de::Error>(self, value: bool) -> Result<Value, E> {
                Ok(Value::Switch(value))
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Value, E> {
                Ok(Value::Number(value as f64))
            }

            fn visit_f64<E: de::Error>(self, value: f64) -> Result<Value, E> {
                Ok(Value::Number(value))
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<Value, E> {
                Ok(Value::Text(value.into()))
            }
        }
        deserializer.deserialize_any(Any)
    }
}

/// A table of up to `MAX` things that a game names, in the order of the file.
struct Pairs<T, const MAX: usize>(Vec<(ShortName, T)>);

impl<'de, T: Deserialize<'de>, const MAX: usize> Deserialize<'de> for Pairs<T, MAX> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct All<T, const MAX: usize>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>, const MAX: usize> Visitor<'de> for All<T, MAX> {
            type Value = Pairs<T, MAX>;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                write!(f, "a table of up to {MAX}")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut pairs = Vec::new();
                while let Some(pair) = map.next_entry()? {
                    if pairs.len() == MAX {
                        return Err(de::Error::invalid_length(MAX + 1, &self));
                    }
                    pairs.push(pair);
                }
                Ok(Pairs(pairs))
            }
        }
        deserializer.deserialize_map(All(PhantomData))
    }
}
