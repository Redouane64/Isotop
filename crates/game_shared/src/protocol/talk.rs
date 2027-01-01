// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What players write, and who plays. Both must arrive, and in order, so each side repeats
//! its part until the other says that it got it.

use super::{Invalid, Reader, Writer};
use crate::protocol::MAX_PLAYERS;
use world::{Channel, Columns, PlayerName, TalkText, Value, World, is_column_value};

/// Texts in one packet. There can be room for fewer.
pub const MAX_TALK_TEXTS: usize = 16;

/// What a player asks for about the others.
#[derive(Clone, Debug, PartialEq)]
pub enum TalkAsk {
    /// The rules of the game decide who gets it.
    Say { channel: Channel, text: TalkText },
    /// To get no more texts from this player, by [`Row::number`], or to get them again.
    Mute { player: u32, is_muted: bool },
}

/// A text for a player.
#[derive(Clone, Debug, PartialEq)]
pub struct TalkLine {
    /// Who wrote it. `None` if it comes from the game itself. They may have left.
    pub from: Option<Author>,
    pub channel: Channel,
    pub text: TalkText,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Author {
    /// As in [`Row::number`].
    pub number: u32,
    pub name: PlayerName,
}

/// What one player knows about one who plays, themselves included.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Nobody else gets it, also after this player has left.
    pub number: u32,
    pub name: PlayerName,
    /// This is the player who gets it.
    pub is_you: bool,
    /// Whoever gets this has muted them.
    pub is_muted: bool,
    /// What the game shows beside the name.
    pub columns: Columns,
}

impl TalkLine {
    /// The bytes that it takes in a packet.
    pub fn size(&self) -> usize {
        let from = self.from.as_ref();
        let from = from.map_or(0, |author| 4 + 1 + author.name.as_str().len());
        1 + from + 1 + self.channel.as_str().len() + 1 + self.text.as_str().len()
    }
}

impl Row {
    /// The bytes that it takes in a packet, with its place.
    pub fn size(&self) -> usize {
        let columns = self.columns.iter().map(|(name, value)| {
            let value = match value {
                Value::Number(_) => 8,
                Value::Text(text) => 1 + text.len(),
                _ => 0,
            };
            1 + name.len() + 1 + value
        });
        1 + 1 + 4 + 1 + self.name.as_str().len() + 1 + columns.sum::<usize>()
    }
}

/// The bits of the byte before a row.
const THERE: u8 = 1;
const IS_YOU: u8 = 2;
const IS_MUTED: u8 = 4;

impl Writer {
    pub(super) fn ask(self, ask: &TalkAsk) -> Self {
        match ask {
            TalkAsk::Say { channel, text } => self.u8(1).text(channel.as_str()).text(text.as_str()),
            TalkAsk::Mute { player, is_muted } => self.u8(2).u32(*player).u8(u8::from(*is_muted)),
        }
    }

    pub(super) fn talk_line(self, line: &TalkLine) -> Self {
        let w = match &line.from {
            None => self.u8(0),
            Some(author) => self.u8(1).u32(author.number).text(author.name.as_str()),
        };
        w.text(line.channel.as_str()).text(line.text.as_str())
    }

    /// `None` if nobody has this place any more.
    pub(super) fn row(self, place: u8, row: Option<&Row>) -> Self {
        let w = self.u8(place);
        let Some(row) = row else {
            return w.u8(0);
        };
        let flag = |is_so, flag| if is_so { flag } else { 0 };
        let w = w.u8(THERE | flag(row.is_you, IS_YOU) | flag(row.is_muted, IS_MUTED));
        let w = w.u32(row.number).text(row.name.as_str());
        let w = w.u8(row.columns.len() as u8);
        row.columns.iter().fold(w, |w, (name, value)| {
            let w = w.text(name);
            match value {
                Value::Bool(value) => w.u8((*value).into()),
                Value::Number(number) => w.u8(2).f64(*number),
                Value::Text(text) => w.u8(3).text(text),
                _ => unreachable!("`World::set_column` refuses it"),
            }
        })
    }
}

impl Reader<'_> {
    fn channel(&mut self) -> Result<Channel, Invalid> {
        Channel::new(self.text(Channel::MAX_BYTES)?).ok_or(Invalid::Malformed)
    }

    /// The other side has already removed what could be hidden in it.
    fn talk_text(&mut self) -> Result<TalkText, Invalid> {
        let text = self.text(TalkText::MAX_BYTES)?;
        let plain = TalkText::new(text).filter(|plain| plain.as_str() == text);
        plain.ok_or(Invalid::Malformed)
    }

    pub(super) fn player_name(&mut self) -> Result<PlayerName, Invalid> {
        let name = self.text(PlayerName::MAX_BYTES)?;
        let plain = PlayerName::new(name).filter(|plain| plain.as_str() == name);
        plain.ok_or(Invalid::Malformed)
    }

    /// `None` for nothing to ask.
    pub(super) fn ask(&mut self) -> Result<Option<TalkAsk>, Invalid> {
        Ok(Some(match self.u8()? {
            0 => return Ok(None),
            1 => TalkAsk::Say {
                channel: self.channel()?,
                text: self.talk_text()?,
            },
            2 => TalkAsk::Mute {
                player: self.u32()?,
                is_muted: self.flags(1)? != 0,
            },
            _ => return Err(Invalid::Malformed),
        }))
    }

    pub(super) fn talk_line(&mut self) -> Result<TalkLine, Invalid> {
        let from = match self.flags(1)? {
            0 => None,
            _ => Some(Author {
                number: self.u32()?,
                name: self.player_name()?,
            }),
        };
        Ok(TalkLine {
            from,
            channel: self.channel()?,
            text: self.talk_text()?,
        })
    }

    pub(super) fn row(&mut self) -> Result<(u8, Option<Row>), Invalid> {
        let place = self.u8()?;
        if usize::from(place) >= MAX_PLAYERS {
            return Err(Invalid::Malformed);
        }
        let flags = self.flags(THERE | IS_YOU | IS_MUTED)?;
        if flags & THERE == 0 {
            return match flags {
                0 => Ok((place, None)),
                _ => Err(Invalid::Malformed),
            };
        }
        let (number, name) = (self.u32()?, self.player_name()?);
        let count = self.count(World::MAX_COLUMNS)?;
        let mut columns = Columns::new();
        for _ in 0..count {
            let name = self.text(World::MAX_COLUMN_NAME)?;
            let value = match self.u8()? {
                0 => Value::Bool(false),
                1 => Value::Bool(true),
                2 => Value::Number(f64::from_le_bytes(self.array()?)),
                3 => Value::Text(self.text(World::MAX_COLUMN_TEXT)?.into()),
                _ => return Err(Invalid::Malformed),
            };
            let is_next = columns
                .last_key_value()
                .is_none_or(|(last, _)| &**last < name);
            if !is_next || !world::is_name(name, World::MAX_COLUMN_NAME) || !is_column_value(&value)
            {
                return Err(Invalid::Malformed);
            }
            columns.insert(name.into(), value);
        }
        let row = Row {
            number,
            name,
            is_you: flags & IS_YOU != 0,
            is_muted: flags & IS_MUTED != 0,
            columns,
        };
        Ok((place, Some(row)))
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub fn line(text: &str) -> TalkLine {
        TalkLine {
            from: Some(Author {
                number: 7,
                name: PlayerName::new("Zoë").unwrap(),
            }),
            channel: Channel::new("team").unwrap(),
            text: TalkText::new(text).unwrap(),
        }
    }

    pub fn row() -> Row {
        let columns = [
            ("leads", true.into()),
            ("points", 3.5.into()),
            ("team", "red".to_string().into()),
        ];
        Row {
            number: 7,
            name: PlayerName::new("Zoë").unwrap(),
            is_you: true,
            is_muted: false,
            columns: columns.map(|(name, value)| (name.into(), value)).into(),
        }
    }

    #[test]
    fn sizes_are_right() {
        let nameless = TalkLine {
            from: None,
            channel: Channel::default(),
            ..line("a")
        };
        for line in [line("hello"), nameless] {
            let bytes = Writer(Vec::new()).talk_line(&line).0;
            assert_eq!(bytes.len(), line.size());
        }
        let bytes = Writer(Vec::new()).row(3, Some(&row())).0;
        assert_eq!(bytes.len(), row().size());
    }

    #[test]
    fn hidden_letters_and_wrong_columns_are_refused() {
        let text = |text: &str| Reader(&Writer(Vec::new()).text(text).0).talk_text().is_ok();
        assert!(text("hello you"));
        for bad in ["", " a", "a  b", "a\nb", "a\u{202e}b", "\u{200b}"] {
            assert!(!text(bad), "{bad:?}");
        }
        let columns = |names: &[&str]| {
            let w = Writer(Vec::new()).u8(0).u8(THERE).u32(1).text("a");
            let w = w.u8(names.len() as u8);
            let w = names.iter().fold(w, |w, name| w.text(name).u8(1));
            Reader(&w.0).row().is_ok()
        };
        assert!(columns(&["a", "b"]));
        for bad in [&["b", "a"][..], &["a", "a"], &["A"], &[""]] {
            assert!(!columns(bad), "{bad:?}");
        }
    }
}
