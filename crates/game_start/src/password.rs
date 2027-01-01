// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Asks the player for the password of a server.

use game_client::Notice;
use game_shared::protocol::MAX_PASSWORD;
use net_api::Transport;
use platform_api::{Event, Window};
use std::net::SocketAddr;
use std::time::Duration;
use texts::Text;

use crate::says::*;

/// How long the connection is used again after that. A server forgets one that is silent
/// for 20 seconds.
const STAYS: Duration = Duration::from_secs(15);

/// It is never logged, and has no `Debug` so that it can't be by mistake.
pub(crate) struct Prompt {
    /// As the player wrote it.
    server: String,
    was_wrong: bool,
    typed: String,
    is_entered: bool,
    /// Through which the server asked, and when that showed first.
    connection: (Box<dyn Transport>, SocketAddr),
    since: Option<Duration>,
}

/// What the player entered.
pub(crate) struct Entered {
    pub password: String,
    /// `None` if the server may have forgotten it.
    pub connection: Option<(Box<dyn Transport>, SocketAddr)>,
}

impl Prompt {
    /// `server` can have a fingerprint. Without one, it is on this computer.
    pub fn new(
        server: Option<&str>,
        was_wrong: bool,
        connection: (Box<dyn Transport>, SocketAddr),
    ) -> Self {
        let server = server.map(|server| server.split('#').next().unwrap_or_default());
        Self {
            server: server.map_or_else(|| connection.1.to_string(), String::from),
            was_wrong,
            typed: String::new(),
            is_entered: false,
            connection,
            since: None,
        }
    }

    /// Returns whether the event was for the text.
    pub fn edit(&mut self, window: &mut dyn Window, event: Event) -> bool {
        match event {
            Event::Typed('\u{8}') => {
                self.typed.pop();
            }
            Event::Typed(c) => self.add(c),
            Event::Shortcut('V') => {
                let pasted = window.clipboard().unwrap_or_default();
                // It can be of any length.
                pasted.chars().take(MAX_PASSWORD).for_each(|c| self.add(c));
            }
            _ => return false,
        }
        true
    }

    fn add(&mut self, c: char) {
        if !c.is_control() && self.typed.len() + c.len_utf8() <= MAX_PASSWORD {
            self.typed.push(c);
        }
    }

    pub fn enter(&mut self) {
        self.is_entered = !self.typed.is_empty();
    }

    pub fn is_entered(&self) -> bool {
        self.is_entered
    }

    pub fn finish(self, now: Duration) -> Entered {
        let is_known = self.since.is_none_or(|since| now < since + STAYS);
        Entered {
            password: self.typed,
            connection: is_known.then_some(self.connection),
        }
    }

    /// It shows now.
    pub fn show(&mut self, now: Duration) {
        self.since.get_or_insert(now);
    }

    pub fn notice(&self) -> Notice {
        let wrong = self.was_wrong.then(|| WRONG_PASSWORD.into());
        let asks = Text::new(NEEDS_PASSWORD).with("server", &self.server);
        Notice {
            lines: wrong.into_iter().chain([asks, CAN_ENTER.into()]).collect(),
            progress: None,
            secret: Some(self.typed.chars().count()),
        }
    }
}
