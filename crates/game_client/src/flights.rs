// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Things that fly, as the server tells of them. Like other players, they are shown a
//! moment in the past, so that a bounce is usually known before it is seen.

use crate::session::Session;
use game_shared::protocol::{Blast, Flight};
use game_shared::{TICKS_PER_SECOND, tick_time};
use glam::{Mat3, Quat, Vec3};
use std::collections::BTreeMap;
use std::time::Duration;
use world::{Item, Path, ProjectileId};

/// Of one thing. More never happen between what is shown and what is known.
const MAX_PATHS: usize = 32;
/// Far more than fly at once. The rest is for those that ended lately.
const MAX_FLIGHTS: usize = 256;
/// The server tells of everything once in a second. What it has not told of for this
/// long, in ticks, is gone.
const SILENT: u32 = 4 * TICKS_PER_SECOND;
/// How long an explosion can be seen, in seconds.
pub const EXPLOSION_SECONDS: f32 = 0.7;

/// Something that flies, at the moment that is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Projectile {
    pub id: ProjectileId,
    pub model: Item,
    pub position: Vec3,
    /// In metres a second.
    pub velocity: Vec3,
    pub bounces: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Explosion {
    pub id: ProjectileId,
    pub place: Vec3,
    /// How far it does damage, in metres.
    pub radius: f32,
    /// How long ago it began, in seconds.
    pub age: f32,
}

/// What to draw of all that flies. What bounces tumbles, and the rest points where it
/// flies.
#[derive(Default)]
pub struct Shown {
    pub(crate) projectiles: Vec<(Projectile, Quat)>,
    pub(crate) explosions: Vec<Explosion>,
    last: Option<Duration>,
}

/// In radians for each metre, and at most in a second.
const TUMBLES: (f32, f32) = (1.5, 14.0);

impl Shown {
    /// Moves everything to this moment.
    pub fn follow(&mut self, session: &Session, now: Duration) {
        let passed = now.saturating_sub(self.last.replace(now).unwrap_or(now));
        let before = std::mem::take(&mut self.projectiles);
        self.explosions = session.explosions(now);
        let projectiles = session.projectiles(now).into_iter();
        self.projectiles = projectiles
            .map(|projectile| {
                let mut before = before.iter();
                let before = before.find(|(other, _)| other.id == projectile.id);
                let turned = match before {
                    Some((_, before)) => turn(&projectile, *before, passed),
                    None => ahead(projectile.velocity).unwrap_or_default(),
                };
                (projectile, turned)
            })
            .collect();
    }
}

/// How something is turned a little later.
fn turn(projectile: &Projectile, before: Quat, passed: Duration) -> Quat {
    let velocity = projectile.velocity;
    if !projectile.bounces {
        return ahead(velocity).unwrap_or(before);
    }
    let axis = Vec3::Z.cross(velocity).normalize_or_zero();
    let speed = (velocity.with_z(0.0).length() * TUMBLES.0).min(TUMBLES.1);
    let by = Quat::from_scaled_axis(axis * speed * passed.as_secs_f32());
    (by * before).normalize()
}

/// Turns the front of a model, which is -Y, to where it flies. `None` if it stands still.
fn ahead(velocity: Vec3) -> Option<Quat> {
    let ahead = velocity.try_normalize()?;
    let side = ahead.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::X);
    let up = side.cross(ahead);
    // The left of the model, seen from its front.
    let left = up.cross(ahead);
    Some(Quat::from_mat3(&Mat3::from_cols(left, -ahead, up)))
}

#[derive(Default)]
pub(crate) struct Flights(BTreeMap<ProjectileId, Known>);

#[derive(Default)]
struct Known {
    /// Its model, and whether it bounces. `None` if only its end is known.
    look: Option<(Item, bool)>,
    /// In the order in which they start.
    paths: Vec<Path>,
    /// In ticks, with what is seen of it.
    end: Option<(f64, Option<Blast>)>,
    /// The last tick at which the server told of it.
    heard: u32,
}

impl Flights {
    /// `now` is the tick of the newest snapshot.
    pub fn hear(&mut self, now: u32, id: ProjectileId, flight: Flight) {
        if !self.0.contains_key(&id) && self.0.len() >= MAX_FLIGHTS {
            // The oldest, but of what still flies only if there is nothing else.
            let over = self.0.iter().find(|(_, known)| known.end.is_some());
            let oldest = over.or(self.0.first_key_value()).map(|(id, _)| *id);
            oldest.and_then(|id| self.0.remove(&id));
        }
        let known = self.0.entry(id).or_default();
        known.heard = now;
        match flight {
            Flight::Path {
                path,
                model,
                bounces,
            } => {
                known.look = Some((model, bounces));
                let place = known.paths.partition_point(|p| p.starts() < path.starts());
                if known.paths.get(place).map(Path::starts) != Some(path.starts()) {
                    known.paths.insert(place, path);
                }
                if known.paths.len() > MAX_PATHS {
                    known.paths.remove(0);
                }
            }
            Flight::End {
                tick,
                part,
                explosion,
            } => known.end = Some((f64::from(tick) + f64::from(part) / 256.0, explosion)),
        }
    }

    /// Forgets what is long over.
    pub fn forget(&mut self, now: u32) {
        self.0
            .retain(|_, known| now.saturating_sub(known.heard) < SILENT);
    }

    /// `time` is in seconds by the server's clock.
    pub fn at(&self, time: f64) -> Vec<Projectile> {
        let ticks = time * f64::from(TICKS_PER_SECOND);
        let shown = self.0.iter().filter_map(|(id, known)| {
            if known.end.is_some_and(|(end, _)| end <= ticks) {
                return None;
            }
            let (model, bounces) = known.look.clone()?;
            let path = known.paths.iter().rfind(|path| path.starts() <= ticks)?;
            Some(Projectile {
                id: *id,
                model,
                position: path.at(ticks),
                velocity: path.velocity_at(ticks) * TICKS_PER_SECOND as f32,
                bounces,
            })
        });
        shown.collect()
    }

    pub fn explosions(&self, time: f64) -> Vec<Explosion> {
        let shown = self.0.iter().filter_map(|(id, known)| {
            let (end, blast) = known.end?;
            let Blast { place, radius } = blast?;
            let age = (time - end * tick_time(1)) as f32;
            (0.0..EXPLOSION_SECONDS)
                .contains(&age)
                .then_some(Explosion {
                    id: *id,
                    place,
                    radius,
                    age,
                })
        });
        shown.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_front_of_a_model_points_where_it_flies() {
        for way in [Vec3::X, Vec3::NEG_Y, Vec3::Z, Vec3::new(1.0, 2.0, -3.0)] {
            let turned = ahead(way * 7.0).unwrap();
            let front = turned * Vec3::NEG_Y;
            assert!(front.distance(way.normalize()) < 1e-5, "{way}: {front}");
            assert!((turned * Vec3::Z).z > -1e-5, "{way} is upside down");
        }
        assert_eq!(ahead(Vec3::ZERO), None);
    }

    #[test]
    fn many_that_ended_hide_nothing_that_still_flies() {
        let mut flights = Flights::default();
        let path = Path {
            from: Vec3::ZERO,
            velocity: Vec3::X,
            fall: 0.0,
            start: 0,
            part: 0,
        };
        for number in 0..2 * MAX_FLIGHTS as u32 {
            let path = Flight::Path {
                path,
                model: Item::new("a").unwrap(),
                bounces: false,
            };
            flights.hear(0, ProjectileId(number), path);
            if number > 0 {
                let end = Flight::End {
                    tick: 1,
                    part: 0,
                    explosion: None,
                };
                flights.hear(0, ProjectileId(number), end);
            }
        }
        assert_eq!(flights.0.len(), MAX_FLIGHTS);
        let shown: Vec<_> = flights.at(1.0).iter().map(|seen| seen.id).collect();
        assert_eq!(shown, [ProjectileId(0)]);
    }

    #[test]
    fn a_hostile_server_cannot_fill_the_memory() {
        let mut flights = Flights::default();
        let path = |start| Flight::Path {
            path: Path {
                from: Vec3::splat(1e5),
                velocity: Vec3::splat(-1e5),
                fall: 1e5,
                start,
                part: 0,
            },
            model: Item::new("a").unwrap(),
            bounces: false,
        };
        for number in 0..2000 {
            flights.hear(0, ProjectileId(number), path(0));
            flights.hear(0, ProjectileId(u32::MAX), path(number));
        }
        assert_eq!(flights.0.len(), MAX_FLIGHTS);
        assert_eq!(flights.0[&ProjectileId(u32::MAX)].paths.len(), MAX_PATHS);
        let shown = flights.at(f64::from(u32::MAX));
        assert!(shown.iter().all(|seen| seen.position.is_finite()));
        flights.forget(SILENT);
        assert!(flights.0.is_empty());
    }
}
