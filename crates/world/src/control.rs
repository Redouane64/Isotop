// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Players who control an entity instead of themselves, such as a camera or a crane. What
//! their keys and looks do with it is up to logic.

use crate::{EntityId, Error, Player, PlayerId, World};
use glam::Vec3;
use map_api::MAX_COORDINATE;
use physics_api::{Command, PlayerState};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// How far a player can turn their look, in radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LookLimits {
    pub yaw: f32,
    pub pitch: f32,
    /// To each side of `yaw`, up to half a turn, which is no limit.
    pub aside: f32,
    /// Up and down from `pitch`, up to half a turn.
    pub upward: f32,
}

impl LookLimits {
    /// Around a direction, which needs a length. `None` if the numbers make no sense.
    pub fn new(middle: Vec3, aside: f32, upward: f32) -> Option<Self> {
        let (yaw, pitch) = angles(middle.try_normalize()?);
        let limits = Self {
            yaw,
            pitch,
            aside,
            upward,
        };
        limits.is_possible().then_some(limits)
    }

    /// For numbers from a stranger.
    pub fn is_possible(&self) -> bool {
        self.yaw.abs() <= TAU
            && self.pitch.abs() <= FRAC_PI_2
            && (0.0..=PI).contains(&self.aside)
            && (0.0..=PI).contains(&self.upward)
    }

    /// The look that is allowed and closest to this one.
    pub fn limit(&self, yaw: f32, pitch: f32) -> (f32, f32) {
        let off = (yaw - self.yaw + PI).rem_euclid(TAU) - PI;
        let allowed = off.clamp(-self.aside, self.aside);
        let yaw = match allowed == off {
            // Exactly as it was, without rounding.
            true => yaw,
            false => self.yaw + allowed,
        };
        let low = (self.pitch - self.upward).max(-FRAC_PI_2);
        let high = (self.pitch + self.upward).min(FRAC_PI_2);
        (yaw, pitch.clamp(low, high))
    }
}

/// What a player controls, and how they see meanwhile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Control {
    pub entity: EntityId,
    /// Where the view is, as if the shapes of the entity were where the map puts them. It
    /// goes along with them. `None` leaves the view to the player's own camera.
    pub camera: Option<Vec3>,
    pub limits: Option<LookLimits>,
    /// Where the player looked before, in yaw and pitch, as long as the view is somewhere
    /// else.
    pub before: Option<[f32; 2]>,
}

/// For [`World::control`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct View {
    /// Where the view is now. From there, it goes along with the entity.
    pub camera: Option<Vec3>,
    /// The look begins in the middle of them.
    pub limits: Option<LookLimits>,
}

/// What is left of a command for a player who controls something: they stand still.
pub fn standing(command: Command, state: &PlayerState) -> Command {
    Command {
        forward: 0,
        side: 0,
        jump: false,
        duck: state.ducked,
        ..command
    }
}

fn angles(direction: Vec3) -> (f32, f32) {
    let pitch = direction.z.clamp(-1.0, 1.0).asin();
    (direction.y.atan2(direction.x), pitch)
}

impl Player {
    /// How far up they look, in radians.
    pub fn pitch(&self) -> f32 {
        angles(self.direction).1
    }

    fn look_to(&mut self, [yaw, pitch]: [f32; 2]) {
        let look = Command {
            yaw,
            pitch,
            ..Command::default()
        };
        self.yaw = yaw;
        self.direction = look.direction();
        self.was_turned = true;
    }
}

impl World {
    /// Lets a player control an entity, instead of what they controlled before, until
    /// [`end_control`](Self::end_control), or until one of both is gone. Returns `false`,
    /// and changes nothing, if someone else controls it already. For who does already,
    /// only the view changes.
    pub fn control(&mut self, id: PlayerId, entity: EntityId, view: View) -> Result<bool, Error> {
        self.entity(entity)?;
        let other = self.controller(entity).is_some_and(|other| other != id);
        if other || self.player(id).is_none() {
            return Ok(false);
        }
        let camera = view.camera.map(|place| match self.pose(entity) {
            Ok(pose) => pose.undo(place),
            Err(_) => place,
        });
        // It can't follow what is not there.
        let camera = camera.filter(|place| is_near(*place));
        let present = self.controls.get(&id).copied();
        let goes_on = present.filter(|control| control.entity == entity);
        if goes_on.is_none() {
            self.end_control(id);
        }
        let Some(player) = self.players.iter_mut().find(|player| player.id == id) else {
            return Ok(false);
        };
        let look = [player.yaw, player.pitch()];
        let mut before = goes_on.and_then(|control| control.before);
        if camera.is_some() {
            before = before.or(Some(look));
        } else if let Some(look) = before.take() {
            // They see with their own eyes again.
            player.look_to(look);
        }
        if let Some(limits) = view.limits.filter(|_| goes_on.is_none()) {
            player.look_to([limits.yaw, limits.pitch]);
        }
        let control = Control {
            entity,
            camera,
            limits: view.limits,
            before,
        };
        self.controls.insert(id, control);
        Ok(true)
    }

    /// The player controls themselves again. If their view was somewhere else, they look
    /// where they did before.
    pub fn end_control(&mut self, id: PlayerId) {
        let before = self.controls.remove(&id).and_then(|control| control.before);
        let player = self.players.iter_mut().find(|player| player.id == id);
        if let (Some(before), Some(player)) = (before, player) {
            player.look_to(before);
        }
    }

    /// What a player controls.
    pub fn controlled(&self, id: PlayerId) -> Option<&Control> {
        self.controls.get(&id)
    }

    /// Who controls an entity.
    pub fn controller(&self, entity: EntityId) -> Option<PlayerId> {
        let mut controls = self.controls.iter();
        controls
            .find(|(_, control)| control.entity == entity)
            .map(|(id, _)| *id)
    }

    /// Where the view of a player is that is not at their eyes, as after the last step.
    pub fn camera_of(&self, id: PlayerId) -> Option<Vec3> {
        let control = self.controls.get(&id)?;
        let place = control.camera?;
        let pose = self.pose(control.entity);
        Some(pose.map_or(place, |pose| pose.apply(place)))
    }
}

/// Far enough for everything in a map, even if it is at the edge and was moved there from
/// the other one. `false` for what is not a number.
pub(crate) fn is_near(place: Vec3) -> bool {
    place.abs().cmple(Vec3::splat(4.0 * MAX_COORDINATE)).all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_stays_within_its_limits() {
        let limits = LookLimits::new(Vec3::NEG_X, 0.5, 0.25).unwrap();
        // The middle is at half a turn, where the numbers of the angles jump.
        for (yaw, allowed) in [(3.0, 3.0), (-3.0, -3.0), (0.1, PI - 0.5), (-0.1, PI + 0.5)] {
            let (limited, _) = limits.limit(yaw, 0.0);
            let off = (limited - allowed + PI).rem_euclid(TAU) - PI;
            assert!(off.abs() < 1e-5, "{yaw}: {limited}, not {allowed}");
        }
        assert_eq!(limits.limit(3.0, 1.0), (3.0, 0.25));
        assert_eq!(limits.limit(3.0, -1.0), (3.0, -0.25));
        let free = LookLimits::new(Vec3::Z, PI, PI).unwrap();
        assert_eq!(free.limit(5.0, -1.5), (5.0, -1.5));
        for bad in [-0.1, 4.0, f32::NAN] {
            assert_eq!(LookLimits::new(Vec3::X, bad, 0.0), None);
            assert_eq!(LookLimits::new(Vec3::X, 0.0, bad), None);
        }
        assert_eq!(LookLimits::new(Vec3::ZERO, 0.0, 0.0), None);
    }
}
