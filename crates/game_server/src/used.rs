// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a press of the use key reached, for programs that test a game.

use crate::{Server, USE_AIM, closest_to_look};
use game_shared::USE_REACH;
use glam::Vec3;
use world::{EntityId, PlayerId};

/// What a press of the use key reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Used {
    /// This entity, which hears of the press. Whether it reacts is up to its logic.
    Reached(EntityId),
    /// Nothing, because the player looked at this entity, which says `use false`.
    Refused(EntityId),
    /// Nothing, because something is between the player and this entity, which is in reach
    /// and close to where they looked.
    Hidden(EntityId),
    /// Nothing, because the player looked past this entity, which is in reach.
    Past(EntityId),
    /// Nothing, because nothing to use was in reach.
    Nothing,
    /// Nothing, because the player has fallen.
    Fallen,
}

impl Server {
    /// From now on, the server keeps what each press of the use key reached, for
    /// [`take_used`](Self::take_used). Only programs that test a game need that, and
    /// finding out why a press reached nothing takes time, so other servers leave it out.
    pub fn explain_use(&mut self) {
        self.explains_use = true;
    }

    /// What the last press of the use key of a player reached, once for each press. `None`
    /// also without [`explain_use`](Self::explain_use).
    pub fn take_used(&mut self, player: PlayerId) -> Option<Used> {
        let mut players = self.players.iter_mut().flatten();
        players.find(|other| other.id == player)?.used.take()
    }

    /// Why a press from here found nothing.
    pub(crate) fn unused(&self, eye: Vec3, direction: Vec3) -> Used {
        let says = |id| self.world.get::<bool>(id, "use").ok();
        let ahead = self.physics.borrow().looked_at(eye, direction * USE_REACH);
        let ahead = ahead.and_then(|mover| self.movers.entity(mover));
        if let Some(id) = ahead.filter(|id| says(*id) == Some(false)) {
            return Used::Refused(id);
        }
        let usable = self.movers.places(&self.world);
        let near = usable.filter(|(id, ..)| says(*id) == Some(true));
        let near = near.filter_map(|(id, bounds, pose)| {
            let (from, ahead) = (pose.undo(eye), pose.turn().inverse() * direction);
            let way = pose.apply(closest_to_look(&bounds, from, ahead)) - eye;
            let straight = way.normalize_or_zero().dot(direction);
            (way.length() <= USE_REACH).then_some((straight, id))
        });
        match near.max_by(|a, b| a.0.total_cmp(&b.0)) {
            Some((straight, id)) if straight >= USE_AIM => Used::Hidden(id),
            Some((_, id)) => Used::Past(id),
            None => Used::Nothing,
        }
    }
}
