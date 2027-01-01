// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What players ask for that the rules of the game don't allow.

use crate::abuse::Dropped;
use crate::{Player, Server};
use game_shared::protocol::{Cheat, CheatAnswer, ToClient};
use glam::Vec3;
use net_api::limit::{Allowance, Rate};
use physics_api::{Bounds, PlayerState};
use recordings::Event;
use std::time::Duration;
use world::EntityId;

/// Packets of one player. A real client sends 5 per second while it waits for an
/// answer, and the next cheat at once after it.
const CHEATS: Rate = Rate {
    burst: 20.0,
    per_second: 10.0,
};

/// The cheats of one player. There is only one at a time, so nothing piles up.
pub struct Cheats {
    /// Of the last one. Those with a lower number are old.
    number: u32,
    pub waiting: Option<Cheat>,
    answer: Option<CheatAnswer>,
    packets: Allowance,
}

impl Cheats {
    pub fn new(now: Duration) -> Self {
        Self {
            number: 0,
            waiting: None,
            answer: None,
            packets: Allowance::new(CHEATS, now),
        }
    }

    /// Keeps a new one for the next tick. Returns the answer if it was given before,
    /// because it got lost.
    pub fn accept(
        &mut self,
        number: u32,
        cheat: Cheat,
        now: Duration,
    ) -> Result<Option<CheatAnswer>, Dropped> {
        if !self.packets.take(CHEATS, now) {
            return Err(Dropped::Excessive);
        }
        if number <= self.number {
            return Ok(self.answer.filter(|_| number == self.number));
        }
        if self.waiting.is_some() {
            return Err(Dropped::Excessive);
        }
        (self.number, self.waiting, self.answer) = (number, Some(cheat), None);
        Ok(None)
    }
}

impl Server {
    /// Whether players can cheat. By default, they can't. Call this before anyone joins,
    /// because clients are told only then.
    pub fn allow_cheats(&mut self, allowed: bool) {
        self.allows_cheats = allowed;
        self.recorder.add(|| Event::AllowCheats(allowed));
    }

    /// Does what a player asked for, if this is allowed. `others` are where the other
    /// players are.
    pub(crate) fn cheat(&mut self, index: usize, player: &mut Player, others: &[Bounds]) {
        let Some(cheat) = player.cheats.waiting.take() else {
            return;
        };
        let kind = match &cheat {
            Cheat::GoTo(_) => "go to",
            Cheat::Activate(_) => "activate",
        };
        let answer = match cheat {
            _ if !self.allows_cheats => CheatAnswer::NotAllowed,
            Cheat::GoTo(place) => self.go_to(player, place, others),
            Cheat::Activate(name) => self.activate(player, &name),
        };
        match answer {
            CheatAnswer::Done => tracing::info!(player = index, kind, "cheated"),
            _ => tracing::debug!(player = index, kind, %answer, "a cheat was refused"),
        }
        player.cheats.answer = Some(answer);
        self.answer_cheat(player, answer);
    }

    pub(crate) fn answer_cheat(&mut self, player: &mut Player, answer: CheatAnswer) {
        let message = ToClient::CheatAnswer {
            session: player.session,
            number: player.cheats.number,
            answer,
        };
        player.outbox.count(&message, self.now);
        let (address, packet) = player.pack(message);
        self.send_packet(address, &packet);
    }

    fn go_to(&mut self, player: &mut Player, place: Vec3, others: &[Bounds]) -> CheatAnswer {
        let state = PlayerState {
            // Or a held key would count as a new press.
            jump_held: player.state.jump_held,
            ..PlayerState::at(place)
        };
        let bounds = state.bounds();
        let is_in_map = place
            .abs()
            .cmple(Vec3::splat(map_api::MAX_COORDINATE))
            .all();
        let has_room = is_in_map
            && !others.iter().any(|other| other.overlaps(&bounds))
            && self.physics.borrow().check_start(place).is_ok();
        if !has_room {
            return CheatAnswer::NoRoom;
        }
        // What the player carries comes along by itself.
        self.release(player.using.take());
        player.appear(state);
        self.get_up(player.id);
        // Who saw them a moment ago must not learn where they are now.
        if let Some(sightlines) = &mut self.sightlines {
            sightlines.forget(player.id);
        }
        CheatAnswer::Done
    }

    fn activate(&mut self, player: &Player, name: &str) -> CheatAnswer {
        let world = &mut self.world;
        let can_start = |id: &EntityId| world.type_of(*id).is_ok_and(|t| t.is_activatable());
        let found: Vec<EntityId> = world.find(name).filter(can_start).collect();
        if found.is_empty() {
            return CheatAnswer::NoEntity;
        }
        for id in found {
            // It was just there.
            let _ = world.activate_by(id, Some(player.id));
        }
        CheatAnswer::Done
    }
}
