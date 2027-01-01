// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, World};

/// Of each kind, so that logic that goes wrong can't fill the memory.
const MAX_HAPPENED: usize = 1024;

/// What happened since the last step began, for tools that watch a game. Nothing in the
/// game depends on it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Happened {
    /// What was started, by a link or by logic.
    pub activated: Vec<EntityId>,
    /// Whose logic began to fail, and why.
    pub failed: Vec<(EntityId, String)>,
    /// What logic wrote for whoever makes the game.
    pub logged: Vec<(EntityId, String)>,
}

impl World {
    /// What [`broken`](Self::broken) does not say.
    pub fn happened(&self) -> &Happened {
        &self.happened
    }

    /// Remembers that logic failed although it could go on, such as a script that was
    /// stopped.
    pub fn add_failure(&mut self, id: EntityId, why: String) {
        if self.happened.failed.len() < MAX_HAPPENED {
            self.happened.failed.push((id, why));
        }
    }

    /// For [`Happened::logged`]. Whoever calls this also writes the log of the program.
    pub fn add_logged(&mut self, id: EntityId, text: &str) {
        if self.happened.logged.len() < MAX_HAPPENED {
            self.happened.logged.push((id, text.into()));
        }
    }

    pub(crate) fn add_activated(&mut self, id: EntityId) {
        if self.happened.activated.len() < MAX_HAPPENED {
            self.happened.activated.push(id);
        }
    }
}
