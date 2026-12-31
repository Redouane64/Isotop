// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Things that fly, such as grenades and rockets. They are state of the world but
//! no entities, because they need no name, no logic and no shapes of the map.

use crate::trace::enter;
use crate::{EntityId, Error, Item, PlayerId, Sound, World};
use glam::Vec3;
use map_api::MAX_COORDINATE;
use physics_api::{Contact, Motion};
use std::collections::VecDeque;
use std::mem;

/// At once. When there are more, the oldest disappear.
pub const MAX_PROJECTILES: usize = 64;

/// Half of its size in each direction, in metres, whatever its model looks like.
const HALF: f32 = 0.05;
/// In metres per second, for each second.
const GRAVITY: f32 = 20.0;
/// The speed that a hit gives, in metres a second.
const HIT_PUSH: f32 = 1.0;
/// It passes through whoever launched it for this many seconds.
const PASSES: f32 = 0.25;
/// The part of the speed that a surface throws back, and the part along it that is
/// left.
const BOUNCE: f32 = 0.45;
const GRIP: f32 = 0.7;
/// It leaves a surface at least this fast, in metres a second. Otherwise the bounces
/// would become ever smaller and never end.
const LEAST_BOUNCE: f32 = 1.0;
/// Slower than this along a floor, in metres a second, it comes to rest.
const REST_SPEED: f32 = 1.5;
/// It rests on slopes up to 45 degrees, as players do.
const LEVEL: f32 = 0.7;
/// Surfaces that it touches in one tick. In a narrower corner it stays where it is.
const MAX_BOUNCES: usize = 4;
/// How far below it a floor still holds it, and how far a lift can rise into it in
/// one tick, in metres.
const HELD: f32 = 0.03;
const LIFTED: f32 = 0.15;
/// Hits, and also ends, that wait for the logic of one owner, which may never ask. The
/// oldest are forgotten.
pub(crate) const MAX_WAITING: usize = 256;

/// Something to launch with [`World::launch`].
#[derive(Clone, Debug, PartialEq)]
pub struct Projectile {
    /// In the folder `models`. Its front is where it flies.
    pub model: Item,
    pub position: Vec3,
    /// In metres a second.
    pub velocity: Vec3,
    /// Who launched it. It passes through them at first.
    pub by: Option<PlayerId>,
    /// The entity whose logic hears of its hits and its end.
    pub owner: Option<EntityId>,
    pub falls: bool,
    /// Otherwise the first thing that it hits ends its flight.
    pub bounces: bool,
    /// Ticks until it ends by itself.
    pub after_ticks: Option<u32>,
    /// What each hit does, without the explosion.
    pub damage: f32,
    pub explosion: Option<Explosion>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Explosion {
    /// Ticks until it explodes by itself. A hit also sets it off, unless it bounces.
    pub after_ticks: Option<u32>,
    /// In metres.
    pub radius: f32,
    /// In its middle. It gets less towards the radius.
    pub damage: f32,
    /// The name of a sound of the project.
    pub sound: Option<String>,
}

impl Projectile {
    /// In metres a second.
    pub const MAX_SPEED: f32 = 200.0;
    pub const MAX_DAMAGE: f32 = 1000.0;
    /// In metres.
    pub const MAX_RADIUS: f32 = 50.0;
    /// It never flies for longer, in seconds.
    pub const MAX_SECONDS: f32 = 60.0;

    /// Every value can come from a stranger.
    pub(crate) fn check(&self) -> Result<(), String> {
        // All of these are false for what is not a number.
        if !is_in_map(self.position) {
            return Err(format!(
                "it can start at most {MAX_COORDINATE} metres from the middle of the map"
            ));
        }
        let max = Self::MAX_SPEED;
        // A direction can be a little longer than 1.
        if !(0.0..=max * 1.001).contains(&self.velocity.length()) {
            return Err(format!("it can fly at most {max} metres a second"));
        }
        let max = Self::MAX_DAMAGE;
        let is_damage = |damage: f32| (0.0..=max).contains(&damage);
        if !is_damage(self.damage) {
            return Err(format!("the damage is from 0 to {max}"));
        }
        let Some(explosion) = &self.explosion else {
            return Ok(());
        };
        if !is_damage(explosion.damage) {
            return Err(format!("the damage is from 0 to {max}"));
        }
        let max = Self::MAX_RADIUS;
        if !(explosion.radius > 0.0 && explosion.radius <= max) {
            return Err(format!("the radius is from more than 0 to {max} metres"));
        }
        if let Some(sound) = &explosion.sound {
            Sound::new(sound, self.position, 1.0)?;
        }
        Ok(())
    }
}

/// Where something that flies is at every moment: in free fall or on a straight line,
/// until it hits something. Clients calculate it in the same way as the server, so it
/// only has to be sent when it changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Path {
    pub from: Vec3,
    /// At its start, in metres a tick.
    pub velocity: Vec3,
    /// How much faster it falls after each tick, in metres a tick.
    pub fall: f32,
    /// It starts this many ticks after the beginning of the world, and this many
    /// 256ths of a tick.
    pub start: u32,
    pub part: u8,
}

const PARTS: u64 = 256;

impl Path {
    /// `parts` are 256ths of ticks.
    fn new(from: Vec3, velocity: Vec3, fall: f32, parts: u64) -> Self {
        Self {
            from,
            velocity,
            fall,
            start: (parts / PARTS) as u32,
            part: (parts % PARTS) as u8,
        }
    }

    /// When it starts, in ticks.
    pub fn starts(&self) -> f64 {
        f64::from(self.start) + f64::from(self.part) / PARTS as f64
    }

    /// Where it is after this many ticks of the world. Before its start it waits there.
    pub fn at(&self, ticks: f64) -> Vec3 {
        let passed = self.passed(ticks);
        self.from + self.velocity * passed - Vec3::Z * (self.fall / 2.0 * passed * passed)
    }

    /// How fast it is then, in metres a tick.
    pub fn velocity_at(&self, ticks: f64) -> Vec3 {
        self.velocity - Vec3::Z * (self.fall * self.passed(ticks))
    }

    fn passed(&self, ticks: f64) -> f32 {
        (ticks - self.starts()).max(0.0) as f32
    }
}

/// Refers to one projectile of a world, and to no later one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProjectileId(pub u32);

/// Something that flies hit something.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlightHit {
    pub flight: ProjectileId,
    pub place: Vec3,
    /// Neither this nor a player for the map itself.
    pub entity: Option<EntityId>,
    /// They may have left.
    pub player: Option<PlayerId>,
}

/// What an entity launched has done since its logic asked.
#[derive(Default)]
pub(crate) struct FlightNews {
    pub hits: VecDeque<FlightHit>,
    pub ends: VecDeque<(ProjectileId, Vec3)>,
}

fn remember<T>(waiting: &mut VecDeque<T>, new: T) {
    if waiting.len() == MAX_WAITING {
        waiting.pop_front();
    }
    waiting.push_back(new);
}

/// A projectile on its way.
#[derive(Clone, Debug, PartialEq)]
pub struct Flying {
    pub(crate) id: ProjectileId,
    /// `position` and `velocity` are those at its launch.
    pub(crate) launch: Projectile,
    pub(crate) path: Path,
    /// The tick of its launch.
    pub(crate) since: u32,
    /// It lies on something, or is stuck in it.
    pub(crate) rests: bool,
}

impl Flying {
    pub fn id(&self) -> ProjectileId {
        self.id
    }

    /// How it was launched.
    pub fn projectile(&self) -> &Projectile {
        &self.launch
    }

    /// From its last hit on.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// All that fly, and the number of the next one.
#[derive(Default)]
pub(crate) struct Projectiles {
    /// Oldest first.
    pub list: Vec<Flying>,
    pub next: u32,
}

/// What is in the way.
struct Obstacle {
    contact: Contact,
    player: Option<PlayerId>,
    entity: Option<EntityId>,
}

/// Why a flight ends.
enum End {
    Explodes,
    Vanishes,
}

pub(crate) fn is_in_map(place: Vec3) -> bool {
    place.abs().cmple(Vec3::splat(MAX_COORDINATE)).all()
}

/// What leaves the map ends a little outside.
fn within_map(place: Vec3) -> Vec3 {
    let most = Vec3::splat(MAX_COORDINATE);
    place.clamp(-most, most)
}

impl World {
    /// Lets something fly from the next step on, or from this one if logic calls it.
    /// Beyond [`MAX_PROJECTILES`] the oldest disappears.
    pub fn launch(&mut self, projectile: Projectile) -> Result<ProjectileId, String> {
        projectile.check()?;
        if self.projectiles.list.len() >= MAX_PROJECTILES {
            let oldest = self.projectiles.list.remove(0);
            self.tell_end(&oldest, oldest.path.at(self.tick().into()));
        }
        let all = &mut self.projectiles;
        let id = ProjectileId(all.next);
        all.next = all.next.wrapping_add(1);
        let since = self.tick();
        let step = self.step_length().as_secs_f32();
        let fall = if projectile.falls { GRAVITY } else { 0.0 };
        self.projectiles.list.push(Flying {
            id,
            path: Path {
                from: projectile.position,
                velocity: projectile.velocity * step,
                fall: fall * step * step,
                start: since,
                part: 0,
            },
            launch: projectile,
            since,
            rests: false,
        });
        Ok(id)
    }

    /// Everything that flies, the oldest first. Its path is known for the end of the last step.
    pub fn flying(&self) -> &[Flying] {
        &self.projectiles.list
    }

    /// Moves all of them on by one tick. Everything else is where it was after the last
    /// step.
    pub(crate) fn fly(&mut self) {
        let list = mem::take(&mut self.projectiles.list);
        let mut left = Vec::with_capacity(list.len());
        for mut flying in list {
            let Some((end, parts)) = self.advance(&mut flying) else {
                left.push(flying);
                continue;
            };
            let place = flying.path.at(parts as f64 / PARTS as f64);
            if let (End::Explodes, Some(explosion)) = (end, &flying.launch.explosion) {
                self.explode(flying.id, parts, place, explosion, flying.launch.by);
            }
            self.tell_end(&flying, place);
        }
        self.projectiles.list = left;
    }

    /// Returns how and when it ends, in 256ths of a tick, if it does.
    fn advance(&mut self, flying: &mut Flying) -> Option<(End, u64)> {
        let now = u64::from(self.tick());
        let (mut parts, end) = (now * PARTS, (now + 1) * PARTS);
        if !is_in_map(flying.path.at(now as f64)) {
            return Some((End::Vanishes, parts));
        }
        if flying.rests {
            self.lie(flying, now);
        }
        for bounce in 0.. {
            if flying.rests {
                break;
            }
            let from = flying.path.at(parts as f64 / PARTS as f64);
            let by = flying.path.at((now + 1) as f64) - from;
            let Some(obstacle) = self.obstacle(flying, from, by) else {
                break;
            };
            // Rounded down, so that it never gets inside.
            let passed = (obstacle.contact.share * (end - parts) as f32) as u64;
            let place = from + by * (passed as f32 / (end - parts) as f32);
            parts += passed;
            let velocity = flying.path.velocity_at(parts as f64 / PARTS as f64);
            self.hit(&flying.launch, &obstacle, velocity.normalize_or_zero());
            self.tell_hit(flying, &obstacle, place);
            if !flying.launch.bounces {
                flying.path = Path::new(place, Vec3::ZERO, 0.0, parts);
                let end = match flying.launch.explosion {
                    Some(_) => End::Explodes,
                    None => End::Vanishes,
                };
                return Some((end, parts));
            }
            let surface = obstacle.contact.mover.map_or(Vec3::ZERO, |mover| {
                self.speed_of(mover, now as u32).unwrap_or_default()
            });
            let after = match bounce < MAX_BOUNCES {
                true => self.bounce(velocity - surface, &obstacle),
                false => None,
            };
            flying.path = match after {
                Some(after) => Path::new(place, after + surface, flying.path.fall, parts),
                None => {
                    flying.rests = true;
                    Path::new(place, surface, 0.0, parts)
                }
            };
        }
        let age = (now as u32).wrapping_sub(flying.since).saturating_add(1);
        let after = flying.launch.explosion.as_ref().and_then(|e| e.after_ticks);
        if after.is_some_and(|after| age >= after) {
            return Some((End::Explodes, end));
        }
        let is_over = flying.launch.after_ticks.is_some_and(|after| age >= after);
        (is_over || age >= self.longest_flight()).then_some((End::Vanishes, end))
    }

    /// In ticks.
    pub(crate) fn longest_flight(&self) -> u32 {
        (Projectile::MAX_SECONDS / self.step_length().as_secs_f32()) as u32
    }

    /// Its velocity after it hit something. `None` if it comes to rest.
    fn bounce(&self, velocity: Vec3, obstacle: &Obstacle) -> Option<Vec3> {
        let step = self.step_length().as_secs_f32();
        let normal = obstacle.contact.normal;
        if normal == Vec3::ZERO {
            return None;
        }
        let into = velocity.dot(normal).min(0.0);
        let along = (velocity - normal * into) * GRIP;
        let back = -into * BOUNCE;
        // Nobody can lie on the head of a player.
        let is_floor = normal.z >= LEVEL && obstacle.player.is_none();
        if is_floor && back < LEAST_BOUNCE * step && along.length() < REST_SPEED * step {
            return None;
        }
        Some(along + normal * back.max(LEAST_BOUNCE * step))
    }

    /// The first thing on the way of something that flies.
    fn obstacle(&self, flying: &Flying, from: Vec3, by: Vec3) -> Option<Obstacle> {
        let half = Vec3::splat(HALF);
        let contact = self.physics().and_then(|p| p.sweep(from, by, half));
        let mut first = contact.map(|contact| Obstacle {
            contact,
            player: None,
            entity: contact.mover.and_then(|mover| self.entity_of(mover)),
        });
        let age = self.tick().wrapping_sub(flying.since) as f32;
        let passes = age * self.step_length().as_secs_f32() < PASSES;
        for player in self.players() {
            if passes && Some(player.id) == flying.launch.by {
                continue;
            }
            let mut body = player.state.bounds();
            body.min -= half;
            body.max += half;
            // Someone who ran into it. What bounces only lies at their feet.
            let is_inside = from.cmpgt(body.min).all() && from.cmplt(body.max).all();
            let met = match is_inside && !flying.launch.bounces {
                true => Some((0.0, -by.normalize_or_zero())),
                false => enter(&body, from, by),
            };
            let Some((share, normal)) = met else { continue };
            if first.as_ref().is_none_or(|f| share < f.contact.share) {
                first = Some(Obstacle {
                    contact: Contact {
                        share,
                        normal,
                        mover: None,
                    },
                    player: Some(player.id),
                    entity: None,
                });
            }
        }
        first
    }

    fn hit(&mut self, launch: &Projectile, obstacle: &Obstacle, direction: Vec3) {
        if launch.damage > 0.0 {
            let push = direction * HIT_PUSH;
            if let Some(player) = obstacle.player {
                self.strike_player(player, launch.damage, push, launch.by);
            }
            if let Some(entity) = obstacle.entity {
                self.strike(entity, launch.damage, push, launch.by);
            }
        }
    }

    fn tell_hit(&mut self, flying: &Flying, obstacle: &Obstacle, place: Vec3) {
        if let Some(news) = self.news_for(flying) {
            let hit = FlightHit {
                flight: flying.id,
                place: within_map(place),
                entity: obstacle.entity,
                player: obstacle.player,
            };
            remember(&mut news.hits, hit);
        }
    }

    fn tell_end(&mut self, flying: &Flying, place: Vec3) {
        if let Some(news) = self.news_for(flying) {
            remember(&mut news.ends, (flying.id, within_map(place)));
        }
    }

    /// `None` if nobody owns it, or its owner is gone.
    fn news_for(&mut self, flying: &Flying) -> Option<&mut FlightNews> {
        let owner = self.entity_mut(flying.launch.owner?).ok()?;
        Some(&mut owner.flight_news)
    }

    /// The next hit of something that this entity owns, since its logic asked.
    pub fn take_flight_hit(&mut self, id: EntityId) -> Result<Option<FlightHit>, Error> {
        let hit = self.entity_mut(id)?.flight_news.hits.pop_front();
        Ok(hit.map(|hit| FlightHit {
            entity: hit.entity.filter(|entity| self.contains(*entity)),
            ..hit
        }))
    }

    /// The next thing that this entity owns and that flies no more, and where it ended.
    pub fn take_flight_end(&mut self, id: EntityId) -> Result<Option<(ProjectileId, Vec3)>, Error> {
        Ok(self.entity_mut(id)?.flight_news.ends.pop_front())
    }

    /// How many ends [`take_flight_end`](Self::take_flight_end) can still tell about.
    /// Logic that may launch something when it hears of one must take no more than this
    /// in one step: when too much flies, each launch ends another flight.
    pub fn flight_ends_waiting(&self, id: EntityId) -> Result<usize, Error> {
        Ok(self.entity(id)?.flight_news.ends.len())
    }

    /// How far a mover gets in the tick after this one.
    fn speed_of(&self, mover: usize, tick: u32) -> Option<Vec3> {
        let motion: Motion = self.body(self.entity_of(mover)?).ok()?.motion;
        Some(motion.at(tick.saturating_add(1)) - motion.at(tick))
    }

    /// Something that rests moves with what is below it, or falls if that is gone.
    fn lie(&self, flying: &mut Flying, now: u64) {
        let here = flying.path.at(now as f64);
        let half = Vec3::splat(HALF);
        let Some(physics) = self.physics() else {
            return;
        };
        let below = Vec3::NEG_Z * HELD;
        let mut found = physics.sweep(here, below, half);
        let mut place = here + below * found.map_or(0.0, |floor| floor.share);
        let is_stuck = |floor: &Contact| floor.normal == Vec3::ZERO;
        if found.as_ref().is_some_and(is_stuck) {
            // A lift rose into it.
            let up = Vec3::Z * LIFTED;
            found = physics.sweep(here + up, -up, half);
            place = here + up * (1.0 - found.map_or(1.0, |floor| floor.share));
        }
        let parts = now * PARTS;
        let step = self.step_length().as_secs_f32();
        let fall = if flying.launch.falls { GRAVITY } else { 0.0 } * step * step;
        match found {
            None => {
                flying.rests = false;
                flying.path = Path::new(here, Vec3::ZERO, fall, parts);
            }
            // Something closed on it.
            Some(floor) if is_stuck(&floor) => {
                if flying.path.velocity != Vec3::ZERO {
                    flying.path = Path::new(here, Vec3::ZERO, 0.0, parts);
                }
            }
            Some(floor) => {
                let speed = floor.mover.and_then(|m| self.speed_of(m, now as u32));
                let speed = speed.unwrap_or_default();
                // Small differences add up, until it is told anew.
                if place.distance(here) > 0.01 || speed.distance(flying.path.velocity) > 1e-4 {
                    flying.path = Path::new(place, speed, 0.0, parts);
                }
            }
        }
    }
}
