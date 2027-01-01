// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where players are for others, who only know about some moments. Clients show them
//! so, and the server finds out in the same way what someone aimed at.

use crate::Figure;
use crate::gait::Animations;
use crate::protocol::{Other, SeenBody};
use glam::{Quat, Vec3};
use physics_api::Pose;
use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

/// A player at a moment that others know about.
#[derive(Clone)]
pub struct Seen {
    /// By the server's clock, in seconds.
    pub time: f64,
    pub player: Other,
    /// The mover under the player, and where that was.
    pub riding: Option<(usize, Pose)>,
    /// How the player got here.
    pub animations: Animations,
    /// How the player lies while they are a ragdoll.
    pub limp: Option<Arc<SeenBody>>,
}

impl Seen {
    /// Where the mover has taken the player since, and where they look then, in radians.
    /// It takes nobody along if it was or is hidden.
    pub fn carried(&self, pose: impl Fn(usize) -> Pose) -> (Vec3, f32) {
        let (position, yaw) = (self.player.position, self.player.yaw.radians());
        let ways = self.riding.map(|(mover, before)| (before, pose(mover)));
        match ways.filter(|(before, now)| !before.is_gone() && !now.is_gone()) {
            Some((before, now)) => (before.carry(now, position), yaw + before.yaw_to(now)),
            None => (position, yaw),
        }
    }
}

/// The known moments around a time. The second one is `None` if nobody is on the way from
/// one to the other: after the last one, if the player was put somewhere at once, and when
/// they fell or got up.
fn around(track: &VecDeque<Seen>, time: f64) -> Option<(&Seen, Option<&Seen>)> {
    let after = track.partition_point(|seen| seen.time <= time);
    let a = track.get(after.saturating_sub(1))?;
    let fall = |seen: &Seen| seen.limp.as_ref().map(|limp| (limp.number, limp.began));
    let next = track.get(after);
    let next = next.filter(|b| b.player.jumps == a.player.jumps && fall(a) == fall(b));
    Some((a, next))
}

fn share(a: &Seen, b: &Seen, time: f64) -> f32 {
    if b.time <= a.time {
        return 0.0;
    }
    ((time - a.time) / (b.time - a.time)).clamp(0.0, 1.0) as f32
}

/// The place of the first part of a player who was a ragdoll at this time, and how each
/// part was turned.
pub fn lying(track: &VecDeque<Seen>, time: f64) -> Option<(Vec3, Vec<Quat>)> {
    let (a, next) = around(track, time)?;
    let limp = a.limp.as_ref()?;
    let b = next.unwrap_or(a);
    Some(limp.between(b.limp.as_ref()?, share(a, b, time)))
}

/// A player at a time, between the two known moments around it. `carried` is
/// [`Seen::carried`] with the movers of that time. What the player does on top of
/// moving, and holds, is left out, and so is how they [lie](lying).
pub fn between(
    track: &VecDeque<Seen>,
    time: f64,
    carried: impl Fn(&Seen) -> (Vec3, f32),
) -> Option<Figure> {
    let (a, next) = around(track, time)?;
    let b = next.unwrap_or(a);
    let share = share(a, b, time);
    let ((start, from), (end, to)) = (carried(a), carried(b));
    // The short way around.
    let turn = (to - from + PI).rem_euclid(TAU) - PI;
    let up = a.player.pitch.radians();
    Some(Figure {
        position: start.lerp(end, share),
        yaw: from + turn * share,
        pitch: up + (b.player.pitch.radians() - up) * share,
        ducked: a.player.ducked,
        animations: b.animations.playing(time),
        acting: Vec::new(),
        item: None,
        limp: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gait::Stride;
    use crate::protocol::Angle;

    #[test]
    fn whoever_stands_on_something_that_turns_goes_and_looks_around_with_it() {
        let pose = |yaw| Pose::new(Vec3::ZERO, Quat::from_rotation_z(yaw), Vec3::X * 10.0);
        let moment = |time: f64, yaw: f32| Seen {
            time,
            player: Other {
                position: Vec3::new(10.0 + 2.0 * yaw.cos(), 2.0 * yaw.sin(), 1.0),
                yaw: Angle::new(yaw + 3.0),
                ..Other::unknown(1)
            },
            riding: Some((0, pose(yaw).unwrap())),
            animations: Animations::new(&Arc::default(), Stride::default(), time),
            limp: None,
        };
        let track = VecDeque::from([moment(1.0, 0.1), moment(2.0, 0.3)]);
        let seen = |time, yaw| {
            let now = pose(yaw).unwrap();
            between(&track, time, |seen| seen.carried(|_| now)).unwrap()
        };
        // Also later than anything known.
        for (time, yaw) in [(1.0, 0.1), (1.5, 0.2), (1.9, 0.6), (3.0, 1.5)] {
            let figure = seen(time, yaw);
            let expected = moment(time, yaw).player.position;
            assert!(figure.position.distance(expected) < 1e-3, "{time}");
            assert!((figure.yaw - yaw - 3.0).cos() > 1.0 - 1e-5, "{time}");
        }
        let hidden = between(&track, 3.0, |seen| seen.carried(|_| Pose::GONE)).unwrap();
        assert_eq!(hidden.position, track[1].player.position);
    }
}
