// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a server says of itself to people who look for one. It travels in a
//! [`net_api::ask::answer`].
//!
//! All versions must understand this, so that people see why they can't join a server. So
//! its layout stays, and newer versions may only add something at its end.

use crate::protocol::VERSION;
use net_api::ask::MAX_ABOUT;

/// Bytes of each text. Longer ones are cut off.
pub const MAX_TEXT: usize = 64;
const PASSWORD: u8 = 1;

const _: () = assert!(2 + 3 + 3 * (1 + MAX_TEXT) <= MAX_ABOUT);

/// Everything in it can be a lie.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct About {
    /// As [`VERSION`]. Only those with the same can play together.
    pub version: u16,
    /// The name of the project.
    pub game: String,
    /// What people call the server. Empty if it has no name.
    pub name: String,
    pub map: String,
    pub players: u8,
    /// How many can play at the same time.
    pub places: u8,
    pub has_password: bool,
}

impl About {
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = self.version.to_le_bytes().to_vec();
        let flags = if self.has_password { PASSWORD } else { 0 };
        bytes.extend([flags, self.players, self.places]);
        for text in [&self.game, &self.name, &self.map] {
            let text = shorten(text);
            bytes.push(text.len() as u8);
            bytes.extend(text.as_bytes());
        }
        bytes
    }

    /// `None` if no server says this.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let (version, rest) = bytes.split_first_chunk()?;
        let (&[flags, players, places], mut rest) = rest.split_first_chunk()?;
        let mut text = || {
            let (&size, after) = rest.split_first()?;
            let (text, after) = after.split_at_checked(size.into())?;
            rest = after;
            let text = std::str::from_utf8(text).ok()?;
            let is_plain = text.len() <= MAX_TEXT && !text.contains(char::is_control);
            is_plain.then(|| text.to_string())
        };
        let about = Self {
            version: u16::from_le_bytes(*version),
            game: text()?,
            name: text()?,
            map: text()?,
            players,
            places,
            has_password: flags & PASSWORD != 0,
        };
        (players <= places).then_some(about)
    }

    pub fn can_be_joined(&self) -> bool {
        self.version == VERSION
    }

    pub fn is_of(&self, game: &str) -> bool {
        self.game == shorten(game)
    }
}

fn shorten(text: &str) -> &str {
    &text[..text.floor_char_boundary(MAX_TEXT)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_server_says_arrives() {
        let about = About {
            version: VERSION,
            game: "é".repeat(40),
            name: "Friday night".into(),
            map: "maps/hill.map".into(),
            players: 3,
            places: 16,
            has_password: true,
        };
        let mut bytes = about.encode();
        // Something new of a later version.
        bytes.push(7);
        let read = About::decode(&bytes).unwrap();
        assert!(read.is_of(&about.game));
        let game = "é".repeat(MAX_TEXT / 2);
        assert_eq!(read, About { game, ..about });
    }

    #[test]
    fn nonsense_is_refused() {
        let bytes = |players, text: &[u8]| {
            [&[30, 0, 0, players, 4, text.len() as u8], text, &[0, 0]].concat()
        };
        assert!(About::decode(&bytes(4, b"game")).is_some());
        assert!(About::decode(&bytes(5, b"game")).is_none());
        assert!(About::decode(&bytes(4, b"two\nlines")).is_none());
        assert!(About::decode(&bytes(4, &[0xff])).is_none());
        assert!(About::decode(&bytes(4, &[b'a'; 65])).is_none());
        assert!(About::decode(&bytes(4, b"game")[..8]).is_none());
        assert!(About::decode(&[]).is_none());
    }
}
