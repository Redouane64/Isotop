// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What players write to each other, and what everyone may know about them. Logic decides
//! who gets what a player wrote. Without such logic, nobody does.

use crate::messages::Messages;
use crate::{EntityId, Error, PlayerId, Value, World, is_name};
use std::collections::BTreeMap;
use std::mem;
use std::time::Duration;

/// Texts that wait for logic or for the server. It bounds what they take.
const MAX_WAITING: usize = 256;

/// Whether a stranger could use it to look like something else: to write another line, to
/// turn around the rest of the line, or to have a name that only seems to be another one.
fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}'
            | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}')
}

/// One line without what is hidden, with one space between words, cut off after so many
/// bytes.
fn line(text: &str, max: usize) -> Option<String> {
    let mut line = String::new();
    for word in text.split(char::is_whitespace) {
        let mut is_first = true;
        for c in word.chars().filter(|c| !is_hidden(*c)) {
            let space = usize::from(is_first && !line.is_empty());
            if line.len() + space + c.len_utf8() > max {
                return Some(line);
            }
            if space == 1 {
                line.push(' ');
            }
            line.push(c);
            is_first = false;
        }
    }
    (!line.is_empty()).then_some(line)
}

/// What a player is called: one line in which nothing is hidden. It can look like a name
/// with letters of another script, so it proves nothing.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PlayerName(String);

impl PlayerName {
    pub const MAX_BYTES: usize = 32;

    /// Makes one of a stranger's text, or `None` if nothing is left of it.
    pub fn new(text: &str) -> Option<Self> {
        line(text, Self::MAX_BYTES).map(Self)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One line that someone wrote, in which nothing is hidden.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TalkText(String);

impl TalkText {
    pub const MAX_BYTES: usize = 200;

    /// Makes one of a stranger's text, or `None` if nothing is left of it.
    pub fn new(text: &str) -> Option<Self> {
        line(text, Self::MAX_BYTES).map(Self)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What a game calls a kind of text, such as `team`. It can be empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Channel(String);

impl Channel {
    pub const MAX_BYTES: usize = 32;
    pub const EXPECTED: &str = "up to 32 small letters, digits, `-` and `_`";

    pub fn new(name: &str) -> Option<Self> {
        (name.is_empty() || is_name(name, Self::MAX_BYTES)).then(|| Self(name.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What a player wrote. They may have left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub player: PlayerId,
    pub channel: Channel,
    pub text: TalkText,
}

/// What logic sends to players.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    /// Who wrote it. `None` if it comes from the game itself.
    pub from: Option<PlayerId>,
    pub channel: Channel,
    pub text: TalkText,
    /// `None` is everyone.
    pub to: Option<Vec<PlayerId>>,
}

/// What everyone may know about a player.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub name: PlayerName,
    /// How long it takes until the server hears what they did about what it told them, in
    /// seconds.
    pub delay: f32,
}

/// Values that a game shows beside the names of players, such as points.
pub type Columns = BTreeMap<String, Value>;

/// What a player's own game knows about someone who plays, for its view scripts and menus.
#[derive(Clone, Debug, PartialEq)]
pub struct ListedPlayer {
    /// Nobody else gets it, also after this player has left.
    pub number: u32,
    pub name: PlayerName,
    pub is_you: bool,
    /// This player gets no texts from them.
    pub is_muted: bool,
    /// In seconds. `None` until it is known.
    pub delay: Option<f32>,
    pub columns: Columns,
}

/// A text that arrived in a player's own game.
#[derive(Clone, Debug, PartialEq)]
pub struct HeardText {
    /// [`ListedPlayer::number`] and the name of who wrote it, who may have left. `None` if
    /// it comes from the game itself.
    pub from: Option<(u32, PlayerName)>,
    pub channel: Channel,
    pub text: TalkText,
    /// When it arrived, by the clock that the session gets.
    pub at: Duration,
}

#[derive(Default)]
pub(crate) struct Talk {
    said: Messages<Said>,
    sent: Vec<Sent>,
    listed: BTreeMap<PlayerId, Listed>,
    columns: BTreeMap<PlayerId, Columns>,
}

impl Talk {
    /// Forgets those who have left.
    pub fn keep(&mut self, is_there: impl Fn(&PlayerId) -> bool) {
        self.listed.retain(|id, _| is_there(id));
        self.columns.retain(|id, _| is_there(id));
    }

    pub fn count(&self) -> u64 {
        self.said.count
    }
}

impl World {
    /// For one player.
    pub const MAX_COLUMNS: usize = 8;
    /// Bytes in the name of a column.
    pub const MAX_COLUMN_NAME: usize = 32;
    /// Bytes of a text in a column.
    pub const MAX_COLUMN_TEXT: usize = 32;

    /// Tells every entity whose logic asks with [`take_said`](Self::take_said) what a player
    /// wrote. If too many wait, the oldest is lost.
    pub fn add_said(&mut self, said: Said) {
        self.talk.said.push(said, MAX_WAITING);
    }

    /// The next that this entity has not heard, among those since it was created.
    pub fn take_said(&mut self, id: EntityId) -> Result<Option<Said>, Error> {
        let heard = self.entity(id)?.said_heard;
        let (said, heard) = self.talk.said.after(heard);
        self.entity_mut(id)?.said_heard = heard;
        Ok(said)
    }

    /// How many of these this entity has not heard.
    pub fn said_waiting(&self, id: EntityId) -> Result<usize, Error> {
        Ok(self.talk.said.waiting(self.entity(id)?.said_heard))
    }

    /// Sends a text to players. Returns `false` if this is too much for one step.
    pub fn send_text(&mut self, text: Sent) -> bool {
        let has_room = self.talk.sent.len() < MAX_WAITING;
        if has_room {
            self.talk.sent.push(text);
        }
        has_room
    }

    /// What was sent since the last call, for the server.
    pub fn take_sent(&mut self) -> Vec<Sent> {
        mem::take(&mut self.talk.sent)
    }

    /// The program that runs the world says this about those who play, whenever it changes.
    pub fn set_listed(&mut self, player: PlayerId, listed: Listed) {
        self.talk.listed.insert(player, listed);
    }

    /// `None` once they have left.
    pub fn listed(&self, player: PlayerId) -> Option<&Listed> {
        self.talk.listed.get(&player)
    }

    /// Shows a value beside the name of a player, or none any more. Everyone is told it.
    pub fn set_column(
        &mut self,
        player: PlayerId,
        name: &str,
        value: Option<Value>,
    ) -> Result<(), String> {
        if !is_name(name, Self::MAX_COLUMN_NAME) {
            return Err(format!(
                "the name of a column can have up to {} small letters, digits, `-` and `_`",
                Self::MAX_COLUMN_NAME
            ));
        }
        if self.player(player).is_none() {
            return Err("this player has left".into());
        }
        let columns = self.talk.columns.entry(player).or_default();
        let Some(value) = value else {
            columns.remove(name);
            return Ok(());
        };
        if !is_column_value(&value) {
            return Err(format!(
                "a column can have a finite number, `true`, `false` or a text of up to {} bytes",
                Self::MAX_COLUMN_TEXT
            ));
        }
        if columns.len() == Self::MAX_COLUMNS && !columns.contains_key(name) {
            return Err(format!(
                "a player can have {} columns at most",
                Self::MAX_COLUMNS
            ));
        }
        columns.insert(name.into(), value);
        Ok(())
    }

    pub fn columns(&self, player: PlayerId) -> Option<&Columns> {
        self.talk.columns.get(&player)
    }
}

/// Whether a column can have this value. The client asks it about what a server says.
pub fn is_column_value(value: &Value) -> bool {
    match value {
        Value::Bool(_) => true,
        Value::Number(number) => number.is_finite(),
        Value::Text(text) => text.len() <= World::MAX_COLUMN_TEXT && !text.chars().any(is_hidden),
        Value::Vector(_) | Value::Entity(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EntityType, EntityTypes, Player};
    use glam::Vec3;
    use physics_api::PlayerState;

    fn world() -> World {
        let mut types = EntityTypes::default();
        types.register(EntityType::new("listener", "")).unwrap();
        let mut world = World::new(types, Duration::from_millis(10));
        let state = PlayerState::at(Vec3::ZERO);
        world.set_players(vec![Player::new(PlayerId::from_bits(1), state, Vec3::X)]);
        world
    }

    #[test]
    fn nothing_is_hidden_in_a_name() {
        let name = |text| PlayerName::new(text).map(|name| name.0);
        for (text, expected) in [
            ("  Anna\t Bell \n", "Anna Bell"),
            ("An\u{200b}na\u{202e}", "Anna"),
            ("Anna\u{1bca0}", "Anna"),
            ("\u{200b} Zoë \u{3000} 2", "Zoë 2"),
            ("a\nserver: b", "a server: b"),
            ("\u{1b}[31mred", "[31mred"),
        ] {
            assert_eq!(name(text).as_deref(), Some(expected), "{text:?}");
        }
        for nothing in ["", " \t", "\u{200b}", "\u{2800}\u{3164}"] {
            assert_eq!(name(nothing), None, "{nothing:?}");
        }
    }

    #[test]
    fn what_is_too_long_is_cut_between_letters_and_then_stays() {
        for text in ["é".repeat(40), "ab ".repeat(40), "a".repeat(32) + " b"] {
            let name = PlayerName::new(&text).unwrap();
            assert!((31..=32).contains(&name.0.len()), "{name:?}");
            assert_eq!(PlayerName::new(&name.0), Some(name));
        }
        let text = TalkText::new(&"x".repeat(300)).unwrap();
        assert_eq!(text.as_str().len(), TalkText::MAX_BYTES);
    }

    #[test]
    fn an_entity_hears_each_text_once() {
        let mut world = world();
        let id = world.create("listener").unwrap();
        let said = |text| Said {
            player: PlayerId::from_bits(1),
            channel: Channel::default(),
            text: TalkText::new(text).unwrap(),
        };
        world.add_said(said("a"));
        world.add_said(said("b"));
        let late = world.create("listener").unwrap();
        assert_eq!(world.said_waiting(id), Ok(2));
        assert_eq!(world.take_said(id), Ok(Some(said("a"))));
        assert_eq!(world.take_said(id), Ok(Some(said("b"))));
        assert_eq!(world.take_said(id), Ok(None));
        assert_eq!(world.take_said(late), Ok(None));
    }

    #[test]
    fn columns_have_limits_and_go_with_their_player() {
        let mut world = world();
        let player = PlayerId::from_bits(1);
        let mut set = |name: &str, value| world.set_column(player, name, value).is_ok();
        for i in 0..World::MAX_COLUMNS {
            assert!(set(&format!("c{i}"), Some(1.0.into())));
        }
        assert!(!set("more", Some(1.0.into())));
        assert!(set("c0", Some("red".to_string().into())));
        assert!(!set("c0", Some("x".repeat(33).into())));
        assert!(!set("c0", Some(f64::NAN.into())));
        assert!(!set("C0", Some(true.into())));
        assert!(set("c1", None) && set("more", Some(true.into())));
        world.set_players(Vec::new());
        assert_eq!(world.columns(player), None);
        assert!(world.set_column(player, "c0", None).is_err());
    }
}
