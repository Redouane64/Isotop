// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where players are for others, who only know about some moments. Clients show them
//! so, and the server finds out in the same way what someone aimed at.

use crate::Figure;
use crate::gait::Animations;
use crate::protocol::Other;
use glam::Vec3;
use physics_api::Motion;
use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};

/// A player at a moment that others know about.
#[derive(Clone)]
pub struct Seen {
    /// By the server's clock, in seconds.
    pub time: f64,
    pub player: Other,
    /// The mover under the player, and where that was.
    pub riding: Option<(usize, Vec3)>,
    /// How the player got here.
    pub animations: Animations,
}

impl Seen {
    /// How far the mover has taken the player since, unless it was or is hidden.
    pub fn carried(&self, place: impl Fn(usize) -> Vec3) -> Vec3 {
        let gone = Motion::gone().end();
        match self.riding {
            Some((mover, before)) if before != gone && place(mover) != gone => {
                place(mover) - before
            }
            _ => Vec3::ZERO,
        }
    }
}

/// A player at a time, between the two known moments around it. `carried` says how far
/// a mover has taken the player since one of them. What the player does on top of
/// moving, and holds, is left out.
pub fn between(
    track: &VecDeque<Seen>,
    time: f64,
    carried: impl Fn(&Seen) -> Vec3,
) -> Option<Figure> {
    let after = track.partition_point(|seen| seen.time <= time);
    let a = track.get(after.saturating_sub(1))?;
    // Nobody is on the way to where they were put at once.
    let next = track
        .get(after)
        .filter(|b| b.player.jumps == a.player.jumps);
    let b = next.unwrap_or(a);
    let share = if b.time > a.time {
        ((time - a.time) / (b.time - a.time)).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    // The short way around.
    let (from, to) = (a.player.yaw.radians(), b.player.yaw.radians());
    let turn = (to - from + PI).rem_euclid(TAU) - PI;
    let shown = |seen: &Seen| seen.player.position + carried(seen);
    Some(Figure {
        position: shown(a).lerp(shown(b), share),
        yaw: from + turn * share,
        ducked: a.player.ducked,
        animations: b.animations.playing(time),
        acting: Vec::new(),
        item: None,
    })
}
