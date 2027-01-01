// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, PlayerId, World};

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
    /// The last [user](World::user) of what was taken out, if it was a player who is there.
    pub removed: Vec<(EntityId, PlayerId)>,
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

    pub(crate) fn add_removed(&mut self, id: EntityId) {
        if let Ok(Some(user)) = self.user(id)
            && self.happened.removed.len() < MAX_HAPPENED
        {
            self.happened.removed.push((id, user));
        }
    }

    pub(crate) fn add_activated(&mut self, id: EntityId) {
        if self.happened.activated.len() < MAX_HAPPENED {
            self.happened.activated.push(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{EntityType, EntityTypes, Player, PlayerId, World};
    use glam::Vec3;
    use physics_api::PlayerState;
    use std::time::Duration;

    #[test]
    fn the_last_user_of_what_was_removed_is_known_for_one_step() {
        let mut types = EntityTypes::default();
        types.register(EntityType::new("pane", "")).unwrap();
        let mut world = World::new(types, Duration::from_millis(10));
        let [a, b] = [1, 2].map(PlayerId::from_bits);
        let player = Player::new(a, PlayerState::at(Vec3::ZERO), Vec3::X);
        world.set_players(vec![player]);
        // Nobody, somebody, and somebody who has left.
        let ids = [None, Some(a), Some(b)].map(|user| {
            let id = world.create("pane").unwrap();
            world.set_user(id, user).unwrap();
            id
        });
        for id in ids {
            world.remove(id).unwrap();
        }
        assert_eq!(world.happened().removed, [(ids[1], a)]);
        world.step();
        assert_eq!(world.happened().removed, []);
    }
}
