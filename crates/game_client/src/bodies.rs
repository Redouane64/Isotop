// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Shows players who have fallen and the bodies that were left behind, from what the server
//! says about ragdolls.
//!
//! They are shown a moment in the past, as other players are. Commands don't move someone who
//! has fallen, so this player sees that of themselves a moment late, too.

use animations::Ground;
use game_shared::protocol::{MAX_BODIES, SeenBody, YOU};
use game_shared::{Figure, Limp, tick_time};
use glam::{Quat, Vec3};
use hitboxes::{Body, BodyPart};
use physics_api::{Physics, PlayerState};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

/// Moments to remember of each body. They cover more than half a second.
const MOMENTS: usize = 32;
/// The server says nothing of a body that lies still. One that moves after more than this
/// time without news, in ticks, lay still until then.
const LONGEST_WAY: u32 = 6;
/// How long someone who stands up is on the way from how they lay, in seconds.
const STANDING_UP: f32 = 0.3;
/// Who gets on their feet farther than this from how they lay was put there, such as at a
/// spawn, and is there at once. In metres.
const FARTHEST: f32 = 4.0;
/// How long the eye is on its way into the ragdoll, in seconds. It goes back with the body.
const EYE_MOVES: f32 = 0.15;
/// A ragdoll is shown later than the player hears that they have fallen. If none comes for
/// this long, in seconds, there is none.
const PATIENCE: f32 = 0.5;
/// Where the eye is above the middle of a body without a head, in metres.
const ABOVE: f32 = 0.5;
/// How far the eye stays away from walls, in metres. The camera sees nothing that is closer
/// than half of it.
const FROM_WALLS: f32 = 0.1;
/// The middle of a body is this far above the place that the server gives a player who has
/// fallen, in metres.
const MIDDLE: f32 = 0.15;

/// What a server said about one number, by tick, oldest first. `None` once there is no body
/// with it any more.
type Track = VecDeque<(u32, Option<SeenBody>)>;

#[derive(Default)]
pub struct Bodies {
    /// Of the player model.
    model: Arc<Body>,
    /// The tick of the newest packet, and which numbers it has.
    newest: (u32, u64),
    /// By number, as far as needed.
    tracks: Vec<Track>,
    own: Own,
}

/// What the last snapshot said about this player.
#[derive(Default)]
struct Own {
    has_fallen: bool,
    /// When this changed last.
    since: Duration,
    /// The time at which others were shown then.
    shown: f64,
    /// Where the eye was then, and how the player looked. `None` if they were not there yet.
    before: Option<(Vec3, Figure)>,
}

/// The place of the first part, and how all are turned.
type Parts = (Vec3, Vec<Quat>);

fn is_same(a: &SeenBody, b: &SeenBody) -> bool {
    (a.number, a.began) == (b.number, b.began)
}

/// Slowly at both ends.
fn smooth(share: f32) -> f32 {
    let share = share.clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

/// The body that is there at a time, and how it lies.
fn lies(track: &Track, time: f64) -> Option<(&SeenBody, Parts)> {
    let after = track.partition_point(|(tick, _)| tick_time(*tick) <= time);
    let (from, body) = track.get(after.checked_sub(1)?)?;
    let body = body.as_ref()?;
    let same = |next: &SeenBody| is_same(body, next) && body.turns.len() == next.turns.len();
    let next = track.get(after).and_then(|(tick, next)| {
        let next = next.as_ref().filter(|next| same(next))?;
        let from = tick_time((*from).max(tick.saturating_sub(LONGEST_WAY)));
        let share = (time - from) / (tick_time(*tick) - from);
        Some((next, share.clamp(0.0, 1.0) as f32))
    });
    Some((
        body,
        match next {
            Some((next, share)) => body.between(next, share),
            None => body.between(body, 0.0),
        },
    ))
}

/// When the last body of a player ended that is there no longer, and how it lay then.
fn lay(track: &Track, player: u8, time: f64) -> Option<(f64, Parts)> {
    let moments = track.iter().zip(track.iter().skip(1)).rev();
    let mut ends = moments.filter_map(|((_, body), (tick, next))| {
        let body = body.as_ref().filter(|body| body.of == Some(player))?;
        let goes_on = next.as_ref().is_some_and(|next| is_same(body, next));
        let ended = tick_time(*tick);
        (!goes_on && ended <= time).then(|| (ended, body.between(body, 0.0)))
    });
    ends.next()
}

/// The point on the straight way from `from` to `to` that is as far as nothing is between,
/// and a little away from what is.
fn without_walls(physics: &dyn Physics, from: Vec3, to: Vec3) -> Vec3 {
    let Some(way) = (to - from).try_normalize() else {
        return to;
    };
    let by = to - from + way * FROM_WALLS;
    match physics.trace(from, by) {
        Some(wall) => from + way * (by.length() * wall.share - FROM_WALLS).max(0.0),
        None => to,
    }
}

impl Bodies {
    /// With the body of the player model, which the server also has to use.
    pub fn of(model: &Arc<Body>) -> Self {
        Self {
            model: Arc::clone(model),
            ..Self::default()
        }
    }

    /// Another version of it.
    pub fn set_model(&mut self, model: &Arc<Body>) {
        self.model = Arc::clone(model);
    }

    /// The server says which bodies there are at a tick, by the bits of `all`, and how some
    /// of them lie.
    pub fn hear(&mut self, tick: u32, all: u64, bodies: Vec<SeenBody>) {
        self.tracks.resize_with(MAX_BODIES, Track::new);
        for body in bodies {
            let Some(track) = self.tracks.get_mut(usize::from(body.number)) else {
                continue;
            };
            let place = track.partition_point(|(known, _)| *known < tick);
            if track.get(place).is_none_or(|(known, _)| *known != tick) {
                track.insert(place, (tick, Some(body)));
            }
        }
        if tick >= self.newest.0 {
            self.newest = (tick, all);
        }
        let (tick, all) = self.newest;
        for (number, track) in self.tracks.iter_mut().enumerate() {
            let is_gone = all >> number & 1 == 0;
            if is_gone && track.back().is_some_and(|(_, body)| body.is_some()) {
                track.push_back((tick, None));
            }
            while track.len() > MOMENTS {
                track.pop_front();
            }
        }
    }

    pub fn has_fallen(&self) -> bool {
        self.own.has_fallen
    }

    /// A snapshot says whether this player has fallen, which was different before. `shown` is
    /// the time at which others are shown now, and `before` where the eye is and how the
    /// player looks.
    pub fn change(&mut self, now: Duration, shown: f64, before: Option<(Vec3, Figure)>) {
        self.own = Own {
            has_fallen: !self.own.has_fallen,
            since: now,
            shown,
            before,
        };
    }

    /// Whether another player has fallen, as last heard. They are then in nobody's way.
    pub fn is_down(&self, player: u8) -> bool {
        let mut newest = self.tracks.iter().filter_map(|track| track.back());
        newest.any(|(_, body)| body.as_ref().is_some_and(|body| body.of == Some(player)))
    }

    /// `None` if the model has more or fewer parts, such as while its file changes.
    fn limp(&self, (first, turns): &Parts) -> Option<Arc<Limp>> {
        self.model.limp_from_turns(*first, turns).map(Arc::new)
    }

    /// How a player lies, and since when.
    fn fallen(&self, player: u8, time: f64) -> Option<(Arc<Limp>, f64)> {
        let found = self.tracks.iter().filter_map(|track| lies(track, time));
        let of_player = found.filter(|(body, _)| body.of == Some(player));
        let (body, parts) = of_player.max_by_key(|(body, _)| body.began)?;
        Some((self.limp(&parts)?, tick_time(body.began)))
    }

    /// Someone who stands up, after so many seconds.
    fn standing_up(
        &self,
        figure: Figure,
        lay: &Parts,
        seconds: f32,
        ground: Option<&dyn Ground>,
    ) -> Figure {
        let share = smooth(seconds / STANDING_UP);
        let stands = (share < 1.0)
            .then(|| self.model.assembly(&figure, ground, Vec3::ZERO))
            .flatten();
        let (first, turns) = lay;
        let limp = stands
            .filter(|s| s.parts.len() == turns.len())
            .and_then(|s| {
                let to = s.parts[0].moving.place.position;
                if first.distance(to) > FARTHEST {
                    return None;
                }
                let first = first.lerp(to, share);
                let turns = turns.iter().zip(&s.parts);
                let turns = turns.map(|(from, to)| from.slerp(to.moving.place.turn, share));
                self.limp(&(first, turns.collect()))
            });
        Figure { limp, ..figure }
    }

    /// Another player at a time. `figure` is how they would stand there.
    pub fn show(
        &self,
        player: u8,
        figure: Figure,
        time: f64,
        ground: Option<&dyn Ground>,
    ) -> Figure {
        if let Some((limp, _)) = self.fallen(player, time) {
            return lying(limp, figure);
        }
        let lay = self.tracks.iter().filter_map(|t| lay(t, player, time));
        match lay.max_by(|a, b| a.0.total_cmp(&b.0)) {
            Some((ended, lay)) => self.standing_up(figure, &lay, (time - ended) as f32, ground),
            None => figure,
        }
    }

    /// The same for this player. `time` is the one at which others are shown.
    pub fn show_own(
        &self,
        figure: Figure,
        now: Duration,
        time: f64,
        ground: Option<&dyn Ground>,
    ) -> Figure {
        let since = now.saturating_sub(self.own.since).as_secs_f32();
        if !self.own.has_fallen {
            // As they were shown when they began to stand up.
            let mut found = self.tracks.iter().filter_map(|t| lies(t, self.own.shown));
            let lay = found.find(|(body, _)| body.of == Some(YOU));
            return match lay.filter(|_| self.own.before.is_some()) {
                Some((_, lay)) => self.standing_up(figure, &lay, since, ground),
                None => figure,
            };
        }
        let figure = Figure {
            item: None,
            ..figure
        };
        match (self.fallen(YOU, time), &self.own.before) {
            (Some((limp, _)), _) => lying(limp, figure),
            (None, Some((_, before))) if since < PATIENCE => Figure {
                item: None,
                ..before.clone()
            },
            (None, _) => figure,
        }
    }

    /// The bodies that were left behind.
    pub fn left(&self, time: f64) -> impl Iterator<Item = Figure> {
        let found = self.tracks.iter().filter_map(move |t| lies(t, time));
        let left = found.filter(|(body, _)| body.of.is_none());
        left.filter_map(|(_, parts)| Some(lying(self.limp(&parts)?, nobody())))
    }

    /// Where this player sees from, if they would do so from `standing` on their feet.
    pub fn eye(&self, standing: Vec3, now: Duration, time: f64, physics: &dyn Physics) -> Vec3 {
        let own = &self.own;
        let since = now.saturating_sub(own.since).as_secs_f32();
        let lies = own.has_fallen.then(|| self.fallen(YOU, time)).flatten();
        // What nothing may be between, where the eye goes, and for how long it has gone.
        let (from, to, seconds, takes) = match lies {
            Some((limp, began)) => {
                let seconds = time - began.max(own.shown);
                (limp.position, self.head(&limp), seconds as f32, EYE_MOVES)
            }
            None if own.has_fallen => (standing, standing, since - PATIENCE, EYE_MOVES),
            None => (standing, standing, since, STANDING_UP),
        };
        let share = smooth(seconds / takes);
        let is_near = |before: Vec3| own.has_fallen || before.distance(to) < FARTHEST;
        match own.before.as_ref().filter(|(before, _)| is_near(*before)) {
            Some((before, _)) if share <= 0.0 => *before,
            Some((before, _)) if share < 1.0 => {
                without_walls(physics, from, before.lerp(to, share))
            }
            _ => without_walls(physics, from, to),
        }
    }

    /// Where someone sees from who is shown like this.
    pub fn eye_of(&self, figure: &Figure, physics: &dyn Physics) -> Vec3 {
        match &figure.limp {
            Some(limp) => without_walls(physics, limp.position, self.head(limp)),
            None => {
                let player = PlayerState {
                    ducked: figure.ducked,
                    ..PlayerState::at(figure.position)
                };
                player.eye()
            }
        }
    }

    fn head(&self, limp: &Arc<Limp>) -> Vec3 {
        let above = limp.position + Vec3::Z * ABOVE;
        let hitboxes = self.model.hitboxes();
        let head = hitboxes.iter().position(|h| h.part == BodyPart::Head);
        let Some(head) = head else {
            return above;
        };
        let middle = (hitboxes[head].min + hitboxes[head].max) / 2.0;
        let figure = lying(Arc::clone(limp), nobody());
        let places = self.model.places(&figure, None);
        let eye = places[head].transform_point3(middle);
        if eye.is_finite() { eye } else { above }
    }
}

/// A figure that lies like this. It holds nothing.
fn lying(limp: Arc<Limp>, figure: Figure) -> Figure {
    Figure {
        position: limp.position - Vec3::Z * MIDDLE,
        ducked: true,
        item: None,
        limp: Some(limp),
        ..figure
    }
}

fn nobody() -> Figure {
    Figure {
        position: Vec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        ducked: true,
        animations: Vec::new(),
        acting: Vec::new(),
        item: None,
        limp: None,
    }
}
