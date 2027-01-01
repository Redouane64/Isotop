// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, Error, World};
use glam::{Quat, Vec3};
use physics_api::{Bounds, MAX_PER_TICK, Motion, Pose, Turn, Way};
use std::f32::consts::{PI, TAU};

/// Smaller than this, a turn is only what rounding left.
const NO_TURN: f32 = 1e-5;

impl World {
    /// Turns the shapes of an entity. They are slower than they should be if their
    /// furthest corner would otherwise be faster than anything may move.
    pub fn turn_to(&mut self, id: EntityId, turn: Turn) -> Result<(), Error> {
        let body = self.body_mut(id)?;
        let axis = turn.axis.normalize_or_zero();
        let radius = radius(&body.bounds, turn.base.pivot(), axis);
        let speed = turn.speed.min(MAX_PER_TICK / radius.max(f32::MIN_POSITIVE));
        let motion = Motion::turning(Turn { speed, ..turn });
        body.motion = motion.ok_or_else(|| {
            let needs = "a turn needs an axis that is not 0 0 0, and an angle";
            Error::Logic(needs.into())
        })?;
        Ok(())
    }

    /// Where the shapes of an entity are now, as an angle in radians around an axis of a
    /// place, which is where the map puts it. Change `to`, `start` and `speed` to go on
    /// from there. `None` if the place is out of reach or the axis is 0.
    pub fn turned(&self, id: EntityId, pivot: Vec3, axis: Vec3) -> Result<Option<Turn>, Error> {
        let Some(axis) = axis.try_normalize() else {
            return Ok(None);
        };
        let (now, body) = (self.tick(), self.body(id)?);
        if let Way::Turn(turn) = body.motion.way()
            && turn.axis.distance_squared(axis) < NO_TURN * NO_TURN
            && turn.base.pivot() == pivot
        {
            // Exact, and knows of more than one turn.
            let angle = turn.angle(now.saturating_sub(turn.start));
            return Ok(Some(Turn {
                from: angle,
                to: angle,
                ..turn
            }));
        }
        let pose = self.pose(id)?.around(pivot);
        let turn = pose.turn();
        // The part of its turn that is around the axis. The rest stays as it is.
        // Turned over by half a turn, it has no such part, and rounding must not make one up.
        let (around, rest) = (turn.xyz().dot(axis), turn.w);
        let angle = match around.hypot(rest) < NO_TURN {
            true => 0.0,
            false => 2.0 * around.atan2(rest),
        };
        let angle = (angle + PI).rem_euclid(TAU) - PI;
        let rest = (Quat::from_axis_angle(axis, -angle) * turn).normalize();
        let rest = match rest.xyz().length() < NO_TURN {
            true => Quat::IDENTITY,
            false => rest,
        };
        let base = Pose::new(pose.place(), rest, pivot);
        Ok(base.map(|base| Turn {
            base,
            axis,
            from: angle,
            to: angle,
            start: now,
            speed: 0.0,
        }))
    }
}

/// How far the corners of a box get from a line through `pivot`.
fn radius(bounds: &Bounds, pivot: Vec3, axis: Vec3) -> f32 {
    let corners = (0..8).map(|i| {
        let side = |axis: usize| {
            if i >> axis & 1 == 0 {
                bounds.min
            } else {
                bounds.max
            }
        };
        Vec3::new(side(0).x, side(1).y, side(2).z)
    });
    let away = corners.map(|corner| (corner - pivot).cross(axis).length());
    away.fold(0.0, f32::max)
}
