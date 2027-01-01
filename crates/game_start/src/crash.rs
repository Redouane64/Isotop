// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Tells the player that the game crashed earlier, and where the report is.

use game_client::Notice;
use platform_api::{ControllerButton, Event, Key};
use std::io;
use std::time::Duration;
use texts::Text;

use crate::says::*;
use crate::visits::READ_FIRST;

/// A crash in an earlier run that the player has not heard of.
pub struct UntoldCrash {
    /// The name of the file with the report, without its folder.
    pub report: String,
    /// Shows the player the folder that it is in.
    pub show_folder: Box<dyn FnOnce() -> io::Result<()>>,
}

/// Whether to show that folder. Nothing else happens until the player has answered.
pub(crate) struct Question {
    crash: UntoldCrash,
    /// When the player saw it first, and last.
    seen: Option<[Duration; 2]>,
}

impl Question {
    pub fn new(crash: UntoldCrash) -> Self {
        Self { crash, seen: None }
    }

    /// It shows now.
    pub fn show(&mut self, now: Duration) {
        let [since, _] = self.seen.unwrap_or([now; 2]);
        self.seen = Some([since, now]);
    }

    /// Whether the player wants to see the folder, if the event says so. Just after the
    /// question shows, nobody can have read it.
    pub fn answer(&self, event: Event) -> Option<bool> {
        let wants = match event {
            Event::Key {
                key: Key::Enter | Key::NumpadEnter,
                pressed: true,
            }
            | Event::Controller {
                button: ControllerButton::South,
                pressed: true,
            } => true,
            Event::Key {
                key: Key::Escape,
                pressed: true,
            }
            | Event::Controller {
                button: ControllerButton::East,
                pressed: true,
            } => false,
            _ => return None,
        };
        let [since, now] = self.seen?;
        (now >= since + READ_FIRST).then_some(wants)
    }

    pub fn show_folder(self) {
        if let Err(error) = (self.crash.show_folder)() {
            tracing::warn!(%error, "the folder with the crash report can't be shown");
        }
    }

    pub fn notice(&self) -> Notice {
        let report = Text::new(CRASH_REPORT).with("report", &self.crash.report);
        Notice {
            lines: vec![
                HAS_CRASHED.into(),
                report,
                CAN_SHOW_REPORT.into(),
                ANSWERS.into(),
            ],
            progress: None,
            secret: None,
        }
    }
}
