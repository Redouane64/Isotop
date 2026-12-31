// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{PlayerId, World};
use std::collections::BTreeMap;

/// Where on the screen a text stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ScreenPlace {
    TopLeft,
    Top,
    TopRight,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl ScreenPlace {
    pub const ALL: [Self; 6] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::BottomLeft,
        Self::Bottom,
        Self::BottomRight,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::TopLeft => "top left",
            Self::Top => "top",
            Self::TopRight => "top right",
            Self::BottomLeft => "bottom left",
            Self::Bottom => "bottom",
            Self::BottomRight => "bottom right",
        }
    }
}

/// A few lines of plain text that stay on the screen, such as a score.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenText(String);

impl ScreenText {
    /// In bytes. One for every place fits into a packet.
    pub const MAX_BYTES: usize = 150;
    pub const MAX_LINES: usize = 6;

    /// Removes what is not text. The text can come from a stranger.
    pub fn new(text: &str) -> Result<Self, String> {
        if text.len() > Self::MAX_BYTES {
            let max = Self::MAX_BYTES;
            return Err(format!("a text on the screen can have {max} bytes at most"));
        }
        if text.split('\n').count() > Self::MAX_LINES {
            let max = Self::MAX_LINES;
            return Err(format!("a text on the screen can have {max} lines at most"));
        }
        let plain = text.replace('\t', " ");
        let is_plain = |c: &char| *c == '\n' || !c.is_control();
        let plain: String = plain.chars().filter(is_plain).collect();
        if plain.trim().is_empty() {
            return Err("a text on the screen needs letters".into());
        }
        Ok(Self(plain))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What stays on the screens of players: for everyone, and for some of them.
#[derive(Default)]
pub(crate) struct Screens(pub BTreeMap<(Option<PlayerId>, ScreenPlace), ScreenText>);

impl Screens {
    /// Forgets those who have left.
    pub fn keep(&mut self, is_there: impl Fn(PlayerId) -> bool) {
        self.0.retain(|(player, _), _| player.is_none_or(&is_there));
    }
}

impl World {
    /// Puts a text on the screen of one player or of everyone, instead of the last
    /// one in this place, or takes it away. What one player gets covers what
    /// everyone does.
    pub fn write(&mut self, place: ScreenPlace, text: Option<ScreenText>, to: Option<PlayerId>) {
        match text {
            Some(text) => self.screens.0.insert((to, place), text),
            None => self.screens.0.remove(&(to, place)),
        };
    }

    /// What this player sees, in the order of the places.
    pub fn written(&self, player: PlayerId) -> Vec<(ScreenPlace, ScreenText)> {
        let text = |place| {
            let own = self.screens.0.get(&(Some(player), place));
            let text = own.or_else(|| self.screens.0.get(&(None, place)))?;
            Some((place, text.clone()))
        };
        ScreenPlace::ALL.into_iter().filter_map(text).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_a_few_plain_lines() {
        let plain = ScreenText::new("a\tb\n\u{1b}[31mc\0").unwrap();
        assert_eq!(plain.as_str(), "a b\n[31mc");
        assert!(ScreenText::new(&"é".repeat(75)).is_ok());
        assert!(ScreenText::new("1\n2\n3\n4\n5\n6").is_ok());
        for bad in ["", " \n", "1\n2\n3\n4\n5\n6\n7", &"é".repeat(76)] {
            assert!(ScreenText::new(bad).is_err(), "{bad:?}");
        }
    }
}
