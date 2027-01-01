// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The history of messages in the text file about a menu.

use project::{Number, ShortName};
use serde::Deserialize;
use world::{Channel, HeardText};

use super::{ChannelName, Color, Few, Text, missing};

pub const MAX_CHANNELS: usize = 16;
/// Of the part, if the file doesn't say it.
const HEIGHT: f32 = 200.0;
const GAP: f32 = 8.0;
/// What changes in the texts about time and about what is new.
const COUNT: &str = "count";

/// What others wrote, the newest at the bottom.
#[derive(Clone, Debug)]
pub struct Messages {
    pub height: f32,
    /// Between two messages.
    pub gap: f32,
    /// The only ones to show. Without any, all are shown.
    pub channels: Vec<ShownChannel>,
    pub names: Writing,
    pub names_above: bool,
    /// What the game itself says.
    pub game: Writing,
    /// With the number of minutes since a message came.
    pub time: Option<String>,
    /// With the number of messages that came while someone read older ones.
    pub new: String,
    pub empty: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ShownChannel {
    pub channel: Channel,
    pub label: Option<String>,
    /// Of the label and the names.
    pub color: Option<Color>,
}

/// How some of the texts differ from the others in the part.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, expecting = "a table")]
pub struct Writing {
    pub font: Option<ShortName>,
    pub size: Option<Number<6, 200>>,
    pub color: Option<Color>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, expecting = "a table")]
pub(super) struct ChannelFile {
    channel: ChannelName,
    label: Option<Text>,
    color: Option<Color>,
}

/// What the file says about it.
pub(super) struct MessagesFile {
    pub height: Option<f32>,
    pub channels: Option<Few<ChannelFile, MAX_CHANNELS>>,
    pub gap: Option<f32>,
    pub names: Option<Writing>,
    pub names_above: Option<bool>,
    pub game: Option<Writing>,
    pub time: Option<Text>,
    pub new: Option<Text>,
    pub empty: Option<Text>,
}

impl Messages {
    pub(super) fn read(file: MessagesFile) -> Result<Self, String> {
        let channels = match file.channels {
            None => Vec::new(),
            Some(channels) if channels.0.is_empty() => {
                return Err(missing(
                    "channels",
                    "a list of the channels to show, or leave it out to show all",
                ));
            }
            Some(channels) => channels.0,
        };
        let channels = channels.into_iter().map(|one| ShownChannel {
            channel: one.channel.0,
            label: one.label.map(|label| label.0),
            color: one.color,
        });
        let channels: Vec<_> = channels.collect();
        let is_twin = |i: usize| {
            let mut before = channels[..i].iter();
            before.any(|other| other.channel == channels[i].channel)
        };
        if (1..channels.len()).any(is_twin) {
            return Err("a channel is there twice, expected different ones".into());
        }
        let counts = |field: &str, text: Option<Text>| match text {
            Some(Text(text)) if !texts::placeholders(&text).eq([COUNT]) => Err(format!(
                "`{field}` has no place for the number, expected a text with {{{COUNT}}} once"
            )),
            text => Ok(text.map(|text| text.0)),
        };
        Ok(Self {
            height: file.height.unwrap_or(HEIGHT),
            gap: file.gap.unwrap_or(GAP),
            channels,
            names: file.names.unwrap_or_default(),
            names_above: file.names_above.unwrap_or_default(),
            game: file.game.unwrap_or_default(),
            time: counts("time", file.time)?,
            new: counts("new", file.new)?.unwrap_or_else(|| format!("{{{COUNT}}}")),
            empty: file.empty.map(|text| text.0),
        })
    }

    /// Everything in it that people read.
    pub fn texts(&self) -> impl Iterator<Item = &String> {
        let labels = self
            .channels
            .iter()
            .filter_map(|shown| shown.label.as_ref());
        let others = self.time.iter().chain([&self.new]).chain(&self.empty);
        labels.chain(others)
    }

    /// The fonts that it names besides that of its style.
    pub fn fonts(&self) -> impl Iterator<Item = &ShortName> {
        [&self.names, &self.game]
            .into_iter()
            .filter_map(|writing| writing.font.as_ref())
    }

    pub fn shows(&self, heard: &HeardText) -> bool {
        self.channels.is_empty() || self.channel(heard).is_some()
    }

    /// The place of its channel in the file.
    pub fn channel(&self, heard: &HeardText) -> Option<usize> {
        let mut channels = self.channels.iter();
        channels.position(|shown| shown.channel == heard.channel)
    }

    /// Puts the number into a translated text of this part.
    pub fn with_count(text: &str, count: u64) -> String {
        texts::fill(text, |name| (name == COUNT).then(|| count.to_string()))
    }
}
