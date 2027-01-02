// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the server writes on the screens of the players while `run-game` plays.

use game_client::session::Session;
use schemars::JsonSchema;
use serde::Serialize;
use std::time::Duration;
use world::{EffectKind, ScreenPlace, ScreenText};

/// Those that come back. Scripts that write all the time must not fill the result.
const MAX_TEXTS: usize = 50;
/// A line that comes again sooner than this only stays longer.
const AGAIN: Duration = Duration::from_secs(1);

#[derive(Serialize, JsonSchema)]
pub struct ShownText {
    /// When it arrived, in seconds after the first move of the game began.
    seconds: f64,
    /// Who got it. Only with several players.
    #[serde(skip_serializing_if = "Option::is_none")]
    player: Option<String>,
    /// `message` for a line of `show_message`, `chat` for one of `send_text`, or where
    /// `show_text` keeps it, such as `top left`.
    place: &'static str,
    /// What it says. Nothing if a place of `show_text` became empty again.
    text: Option<String>,
    /// The player who wrote a line of the chat, if one did.
    #[serde(skip_serializing_if = "Option::is_none")]
    from: Option<String>,
    /// What the game calls this kind of line in the chat, if it has a name.
    #[serde(skip_serializing_if = "Option::is_none")]
    channel: Option<String>,
}

/// What one player had on the screen a tick ago.
#[derive(Default)]
struct Screen {
    kept: Vec<(ScreenPlace, ScreenText)>,
    /// How many lines of the chat have arrived.
    heard: u64,
    /// The lines of `show_message` that may still be there, and when each came last.
    messages: Vec<(String, Duration)>,
}

/// Follows the screens of all players.
#[derive(Default)]
pub struct Screens {
    screens: Vec<Screen>,
    pub shown: Vec<ShownText>,
    /// How many there were that are not in the list.
    pub left_out: usize,
}

impl Screens {
    pub fn new(players: usize) -> Self {
        let mut screens = Vec::new();
        screens.resize_with(players, Screen::default);
        Self {
            screens,
            ..Self::default()
        }
    }

    /// After a tick of a player. `name` is empty for the only one, and `time` counts from
    /// the first move.
    pub fn look(&mut self, player: usize, name: &str, session: &mut Session, time: Duration) {
        let Some(screen) = self.screens.get_mut(player) else {
            return;
        };
        let mut new = Vec::new();
        let text = |place, text: Option<&str>| ShownText {
            seconds: (time.as_secs_f64() * 100.0).round() / 100.0,
            player: (!name.is_empty()).then(|| name.into()),
            place,
            text: text.map(Into::into),
            from: None,
            channel: None,
        };
        for effect in session.take_effects() {
            let EffectKind::Message(line) = effect.kind() else {
                continue;
            };
            screen.messages.retain(|(_, at)| time - *at < AGAIN);
            let mut messages = screen.messages.iter_mut();
            match messages.find(|(before, _)| before == line) {
                Some((_, at)) => *at = time,
                None => {
                    screen.messages.push((line.clone(), time));
                    new.push(text("message", Some(line)));
                }
            }
        }
        if session.texts() != screen.kept {
            let of = |kept: &[(ScreenPlace, ScreenText)], place| {
                let mut kept = kept.iter();
                let found = kept.find(|(other, _)| *other == place);
                found.map(|(_, text)| text.as_str().to_string())
            };
            for place in ScreenPlace::ALL {
                let now = of(session.texts(), place);
                if now != of(&screen.kept, place) {
                    new.push(text(place.name(), now.as_deref()));
                }
            }
            screen.kept = session.texts().to_vec();
        }
        let heard = session.heard();
        let count = session.forgotten_texts() + heard.len() as u64;
        let missed = usize::try_from(count - screen.heard.min(count)).unwrap_or(usize::MAX);
        screen.heard = count;
        for line in &heard[heard.len().saturating_sub(missed)..] {
            let channel = line.channel.as_str();
            new.push(ShownText {
                from: line.from.as_ref().map(|(_, name)| name.as_str().into()),
                channel: (!channel.is_empty()).then(|| channel.into()),
                ..text("chat", Some(line.text.as_str()))
            });
        }
        for text in new {
            match self.shown.len() < MAX_TEXTS {
                true => self.shown.push(text),
                false => self.left_out += 1,
            }
        }
    }
}
