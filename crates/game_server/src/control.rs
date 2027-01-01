// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Players who control something other than themselves.

use crate::sightlines::LEAD_TICKS;
use crate::{Player, Server};
use game_shared::protocol::{Angle, Controlling};
use glam::Vec3;
use physics_api::{Bounds, Command};
use std::f32::consts::TAU;
use world::{Control, EntityId, standing};

/// A little around a camera, for what a client calculates with other roundings.
const AROUND: f32 = 0.25;

impl Player {
    /// Logic chose where the player looks. The commands on their way turn along.
    pub(crate) fn turn_to(&mut self, yaw: f32) {
        self.turned = (self.turned + yaw - self.yaw).rem_euclid(TAU);
        self.yaw = yaw;
    }

    pub(crate) fn tilt_to(&mut self, pitch: f32, tick: u32) {
        let number = self.tilt.map_or(0, |(number, _)| number);
        self.tilt = Some((number.wrapping_add(1), Angle::new(pitch)));
        self.tilted = tick;
        self.knows_tilt = u32::MAX;
        self.pitch = pitch;
    }

    /// The client has the snapshot of the tick `seen`, and knew that when it gave the
    /// command `last`. Returns whether this is news.
    pub(crate) fn confirm_tilt(&mut self, seen: u32, last: u32) -> bool {
        let is_news = self.knows_tilt == u32::MAX && seen >= self.tilted;
        if is_news {
            self.knows_tilt = last;
        }
        is_news
    }

    /// How far up a command looks, unless the client didn't know of the tilt yet.
    pub(crate) fn pitch_of(&self, number: u32, command: &Command) -> f32 {
        match number < self.knows_tilt {
            true => self.pitch,
            false => command.pitch,
        }
    }
}

impl Server {
    /// The command as the player can give it now, and how it moves them.
    pub(crate) fn allowed(&self, player: &Player, command: Command) -> (Command, Command) {
        let Some(control) = self.world.controlled(player.id) else {
            return (command, command);
        };
        let (yaw, pitch) = match control.limits {
            Some(limits) => limits.limit(command.yaw, command.pitch),
            None => (command.yaw, command.pitch),
        };
        let command = Command {
            yaw,
            pitch,
            ..command
        };
        (command, standing(command, &player.state))
    }

    /// For someone who controls something: what the use key does then. Returns whether
    /// they do.
    pub(crate) fn use_controlled(&mut self, player: &mut Player, pressed: bool) -> bool {
        let Some(entity) = self.world.controlled(player.id).map(|c| c.entity) else {
            return false;
        };
        if pressed {
            // It may not react to a key.
            let _ = self.world.press(entity, player.id);
            let _ = self.world.release(entity);
        }
        true
    }

    /// For the client of this player.
    pub(crate) fn controlling(&self, player: &Player) -> Option<Controlling> {
        let Control {
            entity,
            camera,
            limits,
            ..
        } = self.world.controlled(player.id)?;
        Some(Controlling {
            camera: camera.map(|place| (self.mover_of(*entity), place)),
            limits: *limits,
        })
    }

    /// The mover that this player controls.
    pub(crate) fn controlled_mover(&self, player: &Player) -> Option<u16> {
        self.mover_of(self.world.controlled(player.id)?.entity)
    }

    fn mover_of(&self, entity: EntityId) -> Option<u16> {
        u16::try_from(self.world.body(entity).ok()?.mover).ok()
    }

    /// Around where the view of this player is and soon will be, if not at their eyes.
    pub(crate) fn camera_bounds(&self, player: &Player) -> Option<Bounds> {
        let now = self.world.camera_of(player.id)?;
        let control = self.world.controlled(player.id)?;
        let soon = control.camera.zip(self.world.body(control.entity).ok());
        let soon = soon.map_or(now, |(place, body)| {
            let tick = self.tick.wrapping_add(LEAD_TICKS);
            body.motion.at(tick, self.world.paths()).apply(place)
        });
        Some(Bounds {
            min: now.min(soon) - Vec3::splat(AROUND),
            max: now.max(soon) + Vec3::splat(AROUND),
        })
    }
}
