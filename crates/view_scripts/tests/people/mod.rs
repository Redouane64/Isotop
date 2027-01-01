// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::time::Duration;
use world::{Channel, Columns, HeardText, ListedPlayer, PlayerName, TalkText};

pub fn player(number: u32, name: &str) -> ListedPlayer {
    ListedPlayer {
        number,
        name: PlayerName::new(name).unwrap(),
        is_you: false,
        is_muted: false,
        delay: Some(0.25),
        columns: Columns::new(),
    }
}

/// It arrived after so many milliseconds.
pub fn heard(from: Option<(u32, &str)>, text: &str, at: u64) -> HeardText {
    HeardText {
        from: from.map(|(number, name)| (number, PlayerName::new(name).unwrap())),
        channel: Channel::default(),
        text: TalkText::new(text).unwrap(),
        at: Duration::from_millis(at),
    }
}
