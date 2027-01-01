// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The text file about the animations of a model.

use crate::{
    Action, AnimationSet, Entry, Event, FADE, MAX_ACTIONS, MAX_ADJUSTMENTS, MAX_EVENTS, MAX_FADE,
    MAX_SHARED, MAX_SPEED, MOVES,
};
use assets::{Animation, Skeleton};
use project::{Error, ModelPath, SettingsFile, number_within};
use serde::{Deserialize, Deserializer};
use std::collections::BTreeMap;

const MAX_NAME: usize = 32;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationFile {
    #[serde(default)]
    share: Vec<ModelPath>,
    #[serde(default)]
    moves: BTreeMap<MoveName, MoveEntry>,
    #[serde(default)]
    actions: BTreeMap<Name, ActionEntry>,
    #[serde(default)]
    adjust: Vec<Entry>,
}

impl SettingsFile for AnimationFile {
    const FILE: &str = "animations";
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, expecting = "a table")]
struct MoveEntry {
    animation: Option<String>,
    speed: Option<Speed>,
    fade: Option<Fade>,
    #[serde(default)]
    fade_from: BTreeMap<MoveName, Fade>,
    events: Option<Vec<EventEntry>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, expecting = "a table")]
struct ActionEntry {
    animation: Option<String>,
    #[serde(default)]
    bones: Vec<String>,
    repeats: Option<bool>,
    fade: Option<Fade>,
    events: Option<Vec<EventEntry>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, expecting = "a table")]
struct EventEntry {
    at: Second,
    sound: Name,
}

/// What the markers of an animation play, if the text file doesn't say it. They can
/// also have names that no sound can have.
pub fn events(animation: &Animation) -> Vec<Event> {
    let events = animation.events.iter().filter_map(|event| {
        let Name(sound) = event.name.clone().try_into().ok()?;
        let at = event.at.into();
        Some(Event { at, sound })
    });
    let events: Vec<_> = events.take(MAX_EVENTS).collect();
    let ignored = animation.events.len() - events.len();
    if ignored > 0 {
        let animation = &animation.name;
        tracing::warn!(
            animation,
            ignored,
            "markers play nothing without the name of a sound, or after the first {MAX_EVENTS}"
        );
    }
    events
}

/// The position in [`MOVES`].
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(try_from = "String")]
pub struct MoveName(pub usize);

impl TryFrom<String> for MoveName {
    type Error = String;

    fn try_from(name: String) -> Result<Self, String> {
        let index = MOVES.iter().position(|other| *other == name);
        index.map(Self).ok_or_else(|| {
            let shown: String = name.escape_debug().take(100).collect();
            format!("there is no move \"{shown}\", expected one of {MOVES:?}")
        })
    }
}

/// Of a sound or an action.
#[derive(Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(try_from = "String")]
struct Name(String);

impl TryFrom<String> for Name {
    type Error = String;

    fn try_from(name: String) -> Result<Self, String> {
        let valid = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_';
        let starts = name.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit());
        match starts && name.len() <= MAX_NAME && name.chars().all(valid) {
            true => Ok(Self(name)),
            false => Err(format!(
                "a name needs small letters, digits, `-` and `_`, at most {MAX_NAME}"
            )),
        }
    }
}

macro_rules! number {
    ($name:ident, $range:expr) => {
        struct $name(f64);

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                number_within(deserializer, $range).map(Self)
            }
        }
    };
}

number!(Fade, 0.0..=MAX_FADE);
number!(Speed, 0.01..=MAX_SPEED);
number!(Second, 0.0..=f64::from(Skeleton::MAX_SECONDS));

pub fn changed(set: &AnimationSet, file: &[u8]) -> Result<AnimationSet, Error> {
    let AnimationFile {
        share,
        moves,
        actions,
        adjust,
    } = project::parse(file)?;
    let fail = |message: String, fix: &str| Error {
        file: AnimationFile::FILE.into(),
        line: None,
        message,
        fix: Some(fix.into()),
    };
    let events = |entries: Vec<EventEntry>| match entries.len() <= MAX_EVENTS {
        true => {
            let events = entries.into_iter().map(|entry| Event {
                at: entry.at.0,
                sound: entry.sound.0,
            });
            Ok(events.collect::<Vec<_>>())
        }
        false => Err(fail(
            format!("an animation has more than {MAX_EVENTS} events"),
            "leave some out",
        )),
    };
    if share.len() > MAX_SHARED {
        let message = format!("more than {MAX_SHARED} models share their animations");
        return Err(fail(message, "put the animations into fewer models"));
    }
    if actions.len() > MAX_ACTIONS {
        let message = format!("there are more than {MAX_ACTIONS} actions");
        return Err(fail(message, "leave some out"));
    }
    if adjust.len() > MAX_ADJUSTMENTS {
        let message = format!("there are more than {MAX_ADJUSTMENTS} entries of `adjust`");
        return Err(fail(message, "leave some out"));
    }
    let mut new = set.clone();
    new.adjust = adjust;
    new.adjustments.clear();
    new.shared = share.iter().map(|name| name.to_string()).collect();
    for (MoveName(index), entry) in moves {
        let shown = &mut new.moves[index];
        if let Some(animation) = entry.animation {
            shown.animation = animation;
        }
        if let Some(Speed(speed)) = entry.speed {
            if shown.speed == 0.0 {
                let message = format!("the speed of \"{}\" does nothing", MOVES[index]);
                return Err(fail(message, "remove it"));
            }
            shown.speed = speed;
        }
        shown.fade = entry.fade.map_or(shown.fade, |fade| fade.0);
        for (MoveName(from), Fade(fade)) in entry.fade_from {
            shown.fade_from[from] = Some(fade);
        }
        shown.events = entry.events.map(events).transpose()?;
    }
    new.actions.clear();
    for (Name(name), entry) in actions {
        new.actions.push(Action {
            animation: entry.animation.unwrap_or_else(|| name.clone()),
            name,
            bones: entry.bones,
            repeats: entry.repeats,
            fade: entry.fade.map_or(FADE, |fade| fade.0),
            events: entry.events.map(events).transpose()?,
            seconds: 0.0,
            moves: Vec::new(),
        });
    }
    Ok(new)
}
