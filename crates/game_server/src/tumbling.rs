// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Things that fall, turn and tip over by themselves: what logic calls `free` in a
//! `world::Body`, and is there. The simulation moves them after all other movers, and players
//! have the last word: what has no room because of one stops.

use crate::Server;
use crate::falling::{CARRY_DRAG, Falling, GRAVITY, THROW_DRAG};
use game_shared::TICK_SECONDS;
use game_shared::protocol::MAX_BODIES;
use glam::{Quat, Vec3};
use map_api::{Brush, Map};
use paths::Paths;
use physics_api::{Bounds, MAX_PER_TICK, Motion, Physics, PlayerState, Pose};
use rigid_api::{Around, Assembly, AssemblyId, MAX_ASSEMBLIES, Moving, Part, Place, Rigid, Solid};
use std::collections::{BTreeMap, BTreeSet};
use world::{EntityId, Free, World};

/// Ragdolls always have room beside them.
const MOST: usize = MAX_ASSEMBLIES - MAX_BODIES;
/// Something of more solid shapes stays upright.
const MOST_SOLIDS: usize = 32;
/// In kilograms in a cubic metre: between wood and a crate that is half empty.
const DENSITY: f32 = 300.0;
/// How many ticks ahead the clients know its way, and how far it turns in them at most.
const AHEAD: u32 = 12;
const FURTHEST_TURN: f32 = 2.0;
/// A way that differs by less after most of these ticks need not be told anew, in metres.
const SAME: f32 = 2e-4;
/// How much of its half size keeps away from walls when its way is guessed.
const INNER: f32 = 0.7;
/// How deep what stands on something can be in it, which moves after that, and how far above
/// it, in metres.
const SUNK: f32 = MAX_PER_TICK / 2.0;
const NEAR: f32 = 0.02;
/// In water: the share of its speed that it loses every second, how fast it rises if it
/// floats, and sinks if it doesn't.
const WATER_GRIP: f32 = 4.0;
const RISE: f32 = 1.2;
const SINK: f32 = 1.5;

#[derive(Default)]
pub(crate) struct Tumbling {
    /// By the position in `Map::movers`. `None` for what can't move freely.
    shapes: Vec<Option<Shape>>,
    /// All that the simulation moves now, by the same position.
    things: BTreeMap<usize, Thing>,
}

/// How a mover is made.
struct Shape {
    /// Around its middle.
    solids: Vec<Solid>,
    mass: f32,
    /// Of the box around it, where the map puts it.
    middle: Vec3,
    /// Its center of mass, seen from its middle.
    center: Vec3,
    /// Of its smallest side.
    half: f32,
    /// From its middle to the furthest corner.
    radius: f32,
}

struct Thing {
    id: AssemblyId,
    entity: EntityId,
    /// As its body says since the last step. Whatever differs, logic has changed.
    pose: Pose,
    motion: Motion,
    free: Free,
    /// What stands upright on it, by position in `Map::movers`.
    load: Vec<usize>,
}

/// Something loose that stays upright.
struct Load {
    mover: usize,
    pose: Pose,
    /// Around it, where it is.
    bounds: Bounds,
}

impl Load {
    fn stands_on(&self, physics: &dyn Physics) -> Option<usize> {
        let sunk = physics.sunk_into(self.mover, self.pose, SUNK);
        sunk.map(|(mover, _)| mover).or_else(|| {
            let below = physics.sweep_mover(self.mover, self.pose, Vec3::NEG_Z * NEAR, None)?;
            below.mover
        })
    }
}

/// For the places around it.
#[derive(Clone, Copy)]
pub(crate) struct Space {
    /// Its own forces don't move it.
    mover: usize,
    half: Vec3,
    floats: bool,
}

impl Shape {
    fn new(map: &Map, mover: usize) -> Option<Self> {
        let (min, max) = map.mover_bounds(mover)?;
        let middle = (min + max) / 2.0;
        let (mut volume, mut center) = (0.0, Vec3::ZERO);
        let mut solids = Vec::new();
        for brush in map.solids_of(mover) {
            let (size, at) = weigh(brush, middle);
            volume += size;
            center += at * size;
            let corners = brush.faces().iter().flat_map(|face| face.corners());
            let mut points: Vec<Vec3> = Vec::new();
            for corner in corners.map(|corner| *corner - middle) {
                if !points.iter().any(|p| p.distance_squared(corner) < 1e-8) {
                    points.push(corner);
                }
            }
            solids.push(Solid::Hull(points));
            if solids.len() > MOST_SOLIDS {
                return None;
            }
        }
        (volume > 0.0).then(|| Self {
            solids,
            mass: volume * DENSITY,
            middle,
            center: center / volume,
            half: (max - min).min_element() / 2.0,
            radius: (max - min).length() / 2.0,
        })
    }

    fn place(&self, pose: Pose) -> Place {
        Place {
            position: pose.apply(self.middle),
            turn: pose.turn(),
        }
    }

    fn pose(&self, place: Place) -> Option<Pose> {
        let turn = place.turn.normalize();
        Pose::new(place.position - self.middle, turn, self.middle)
    }

    fn moving(&self, pose: Pose, free: Free) -> Moving {
        Moving {
            place: self.place(pose),
            velocity: free.velocity,
            spin: free.spin,
        }
    }

    /// The way that it probably takes from now on, until something is in front of its middle.
    fn guess(
        &self,
        pose: Pose,
        now: u32,
        free: &Free,
        physics: &dyn Physics,
        own: usize,
    ) -> Motion {
        let velocity = free.velocity - free.spin.cross(pose.turn() * self.center);
        let (step, turn) = (velocity * TICK_SECONDS, free.spin * TICK_SECONDS);
        if step.length() < 1e-5 && turn.length() < 1e-5 {
            return Motion::still(pose);
        }
        let most = FURTHEST_TURN / turn.length().max(f32::MIN_POSITIVE);
        let most = most.clamp(1.0, AHEAD as f32).floor();
        let (way, direction) = (step * most, step.normalize_or_zero());
        let inner = direction * self.half * INNER;
        let hit = physics.trace(pose.apply(self.middle), way + inner);
        let hit = hit.filter(|hit| hit.mover != Some(own));
        let free = hit.map_or(most, |hit| {
            let length = (way + inner).length() * hit.share - inner.length();
            (length / step.length().max(f32::MIN_POSITIVE)).clamp(1.0, most)
        });
        let ticks = free.floor();
        let turn = Quat::from_scaled_axis(turn * ticks) * pose.turn();
        let end = Pose::new(pose.place() + step * ticks, turn.normalize(), pose.pivot());
        end.and_then(|end| Motion::tumbling(pose, end, now, ticks as u32))
            .unwrap_or(Motion::still(pose))
    }

    /// Whether players would hardly see a difference for a while.
    fn is_same(&self, old: Motion, new: Motion, now: u32, paths: &Paths) -> bool {
        [now, now + 1, now + AHEAD / 2].into_iter().all(|tick| {
            let (old, new) = (old.at(tick, paths), new.at(tick, paths));
            let old = old.around(new.pivot());
            let (a, b) = (old.turn(), new.turn());
            let turned = (a - b).length().min((a + b).length()) * 2.0;
            old.place().distance(new.place()) + turned * self.radius < SAME
        })
    }
}

/// The volume of a shape, and its center of mass seen from `middle`.
fn weigh(brush: &Brush, middle: Vec3) -> (f32, Vec3) {
    let (min, max) = brush.bounds();
    let inside = (min + max) / 2.0;
    let (mut volume, mut sum) = (0.0, Vec3::ZERO);
    for face in brush.faces() {
        let corners = face.corners();
        for pair in corners.get(1..).unwrap_or_default().windows(2) {
            let [a, b, c] = [corners[0], pair[0], pair[1]].map(|corner| corner - inside);
            // That point can be outside of the shape.
            let out = face.plane.normal.dot(a);
            let size = (b - a).cross(c - a).length() * out / 6.0;
            volume += size;
            sum += (a + b + c) / 4.0 * size;
        }
    }
    let center = sum / volume.max(f32::MIN_POSITIVE);
    (volume, inside + center - middle)
}

impl Tumbling {
    pub fn new(map: &Map) -> Self {
        let shapes = (0..map.movers.len()).map(|mover| Shape::new(map, mover));
        Self {
            shapes: shapes.collect(),
            things: BTreeMap::new(),
        }
    }

    /// Whether the simulation moves this one, by its position in `Map::movers`. It is then no
    /// obstacle of the map there.
    pub fn has(&self, mover: usize) -> bool {
        self.things.contains_key(&mover)
    }

    /// Takes all out of the simulation.
    pub fn clear(&mut self, rigid: &mut dyn Rigid) {
        for thing in std::mem::take(&mut self.things).into_values() {
            rigid.remove(thing.id);
        }
    }

    /// Takes over what logic has changed since the last step: what is new or gone, was put
    /// elsewhere or pushed. `movers` are all of them with their entities, where they are now.
    fn follow(
        &mut self,
        rigid: &mut dyn Rigid,
        world: &mut World,
        movers: impl Iterator<Item = (usize, EntityId, Pose)>,
    ) {
        for (mover, entity, pose) in movers {
            let Ok(body) = world.body_mut(entity) else {
                if let Some(thing) = self.things.remove(&mover) {
                    rigid.remove(thing.id);
                }
                continue;
            };
            let is_there = body.is_touchable() && body.carried_by.is_none() && !pose.is_gone();
            let known = self.things.get_mut(&mover);
            let Some(free) = body.free.filter(|_| is_there) else {
                if let Some(thing) = self.things.remove(&mover) {
                    rigid.remove(thing.id);
                    if body.motion == thing.motion {
                        // It would appear where nobody knows whether it gets there.
                        body.motion = Motion::still(thing.pose);
                    }
                }
                continue;
            };
            let Some(shape) = self.shapes.get(mover).and_then(Option::as_ref) else {
                body.stand_up();
                continue;
            };
            let Some(thing) = known else {
                let part = Part {
                    solids: shape.solids.clone(),
                    mass: shape.mass,
                    moving: shape.moving(pose, free),
                };
                let assembly = Assembly {
                    parts: vec![part],
                    joints: Vec::new(),
                    mover: Some(mover),
                };
                let has_room = self.things.len() < MOST;
                let Some(id) = has_room.then(|| rigid.add(&assembly)).flatten() else {
                    tracing::debug!(mover, "something stays upright, because it can't turn");
                    body.stand_up();
                    continue;
                };
                let motion = body.motion;
                let thing = Thing {
                    id,
                    entity,
                    pose,
                    motion,
                    free,
                    load: Vec::new(),
                };
                self.things.insert(mover, thing);
                continue;
            };
            if pose != thing.pose {
                rigid.set_parts(thing.id, &[shape.moving(pose, free)]);
            } else if free.spin != thing.free.spin {
                let parts = rigid.parts(thing.id).into_iter().map(|part| Moving {
                    velocity: free.velocity,
                    spin: free.spin,
                    ..part
                });
                rigid.set_parts(thing.id, &parts.collect::<Vec<_>>());
            } else if free.velocity != thing.free.velocity {
                rigid.push(thing.id, None, free.velocity - thing.free.velocity);
            }
            (thing.entity, thing.pose, thing.free) = (entity, pose, free);
        }
    }

    /// Finds out what stands upright on them, among `loads`. That follows where they go, so
    /// they must not be stopped by it.
    fn find_loads(&mut self, rigid: &mut dyn Rigid, physics: &dyn Physics, loads: &[Load]) {
        for (mover, thing) in &mut self.things {
            // What moves on it or away from it wakes it up.
            let Some(shape) = self.shapes.get(*mover).and_then(Option::as_ref) else {
                continue;
            };
            if thing.free.rests && rigid.is_resting(thing.id) {
                continue;
            }
            let middle = thing.pose.apply(shape.middle);
            let (low, high) = (middle - shape.radius - SUNK, middle + shape.radius + SUNK);
            let load = loads.iter().filter(|load| {
                let Bounds { min, max } = load.bounds;
                min.cmplt(high).all()
                    && max.cmpgt(low).all()
                    && load.stands_on(physics) == Some(*mover)
            });
            let load: Vec<usize> = load.map(|load| load.mover).collect();
            if load != thing.load {
                rigid.pass(thing.id, &load);
                thing.load = load;
            }
        }
    }

    /// What one of them takes up, for [`around`].
    pub fn space(&self, id: AssemblyId) -> Option<Space> {
        let (mover, thing) = self.things.iter().find(|(_, thing)| thing.id == id)?;
        let shape = self.shapes.get(*mover)?.as_ref()?;
        let back = thing.pose.turn().inverse();
        let corners = shape.solids.iter().flat_map(|solid| match solid {
            Solid::Hull(points) => points.as_slice(),
            Solid::Box { .. } => &[],
        });
        let half = corners.fold(Vec3::ZERO, |half, corner| {
            let reach = |axis: Vec3| corner.dot(back * axis).abs();
            half.max(Vec3::AXES.map(reach).into())
        });
        Some(Space {
            mover: *mover,
            half: half.max(Vec3::splat(f32::MIN_POSITIVE)),
            floats: thing.free.floats,
        })
    }
}

/// What water and the areas of the map do to something whose middle is here.
pub(crate) fn around(physics: &dyn Physics, at: Vec3, space: Space) -> Around {
    let Space {
        mover,
        half,
        floats,
    } = space;
    let space = Bounds {
        min: at - half,
        max: at + half,
    };
    let force = physics.force(&space, Some(mover));
    if force.throw != Vec3::ZERO {
        return Around {
            gain: force.push - Vec3::Z * GRAVITY * force.gravity,
            drag: THROW_DRAG,
            current: force.throw,
        };
    }
    // From its lower end, because its middle may be above the surface.
    if let Some(water) = physics.water(at - Vec3::Z * half.z * 0.99) {
        let covered = (water.depth / (2.0 * half.z)).clamp(0.0, 1.0);
        let weight = GRAVITY * force.gravity;
        let up = match floats {
            // Until half of it is under water.
            true => (weight * (2.0 * covered - 1.0)).min(RISE * WATER_GRIP * covered),
            false => (weight - SINK * WATER_GRIP) * covered - weight,
        };
        return Around {
            gain: Vec3::Z * up,
            drag: WATER_GRIP * water.drag * covered,
            current: water.current,
        };
    }
    Around {
        gain: force.push - Vec3::Z * GRAVITY * force.gravity,
        drag: if force.carry == Vec3::ZERO {
            0.0
        } else {
            CARRY_DRAG
        },
        current: force.carry,
    }
}

impl Server {
    /// Before a step of the simulation.
    pub(crate) fn follow_things(&mut self) {
        let Falling {
            rigid: Some(rigid),
            tumbling,
            ..
        } = &mut self.falling
        else {
            return;
        };
        tumbling.follow(rigid.as_mut(), &mut self.world, self.movers.each());
        if tumbling.things.is_empty() {
            return;
        }
        let loads = self.movers.each().filter_map(|(mover, entity, pose)| {
            let body = self.world.body(entity).ok()?;
            let is_upright = body.loose && body.free.is_none() && !pose.is_gone();
            is_upright.then(|| Load {
                mover,
                pose,
                bounds: pose.bounds(body.bounds),
            })
        });
        let loads: Vec<Load> = loads.collect();
        let physics = self.physics.borrow();
        tumbling.find_loads(rigid.as_mut(), physics.as_ref(), &loads);
    }

    /// After it: puts everything where it is now. Players on it come along, and those in the
    /// way are pushed. If one has no room, it stays where it was and stops.
    pub(crate) fn put_things(&mut self) {
        let fallen = self.world.players().iter().map(|player| player.id);
        let fallen: Vec<_> = fallen.filter(|id| self.falling.is_fallen(*id)).collect();
        let Falling {
            rigid: Some(rigid),
            tumbling,
            ..
        } = &mut self.falling
        else {
            return;
        };
        let players = self.players.iter_mut().flatten();
        let standing = players.filter(|player| !fallen.contains(&player.id));
        let mut players: Vec<&mut PlayerState> = standing.map(|p| &mut p.state).collect();
        let mut physics = self.physics.borrow_mut();
        let physics = physics.as_mut();
        let mut squeezing = BTreeSet::new();
        for (&mover, thing) in &mut tumbling.things {
            let rests = rigid.is_resting(thing.id);
            // At the step that brings it to rest, it can still have moved.
            if rests && thing.free.rests {
                continue;
            }
            let Some(shape) = tumbling.shapes.get(mover).and_then(Option::as_ref) else {
                continue;
            };
            let Some(part) = rigid.parts(thing.id).first().copied() else {
                continue;
            };
            squeezing.extend(rigid.squeezed_by(thing.id));
            let before = thing.pose;
            let mut free = Free {
                velocity: part.velocity,
                spin: part.spin,
                floats: thing.free.floats,
                rests,
            };
            let pose = shape.pose(part.place).unwrap_or(before);
            let paths = self.world.paths();
            let mut motion = match rests {
                true => Motion::still(pose),
                false => shape.guess(pose, self.tick, &free, physics, mover),
            };
            if !rests && shape.is_same(thing.motion, motion, self.tick, paths) {
                motion = thing.motion;
            }
            let to = motion.at(self.tick, paths);
            let has_room = to == before || physics.move_mover(mover, to, &mut players);
            if !has_room {
                free = Free {
                    floats: free.floats,
                    ..Free::default()
                };
                rigid.set_parts(thing.id, &[shape.moving(before, free)]);
                motion = Motion::still(before);
            }
            thing.pose = if has_room { to } else { before };
            (thing.motion, thing.free) = (motion, free);
            physics.set_before(mover, before, TICK_SECONDS);
            self.movers.put_free(mover, thing.pose, motion);
            if let Ok(body) = self.world.body_mut(thing.entity) {
                (body.motion, body.free, body.blocked) = (motion, Some(free), !has_room);
            }
        }
        // Doors stop as they do for players, but have gone a little further already.
        let mut has_stopped = false;
        for mover in squeezing {
            let found = self.movers.entity(mover).zip(self.movers.pose(mover));
            if let Some((entity, pose)) = found
                && let Ok(body) = self.world.body(entity)
                && !body.loose
                && !body.motion.has_arrived(self.tick)
            {
                has_stopped |= self.world.block(entity, pose, self.tick).is_ok();
            }
        }
        if has_stopped {
            self.world.line_up();
        }
    }

    /// In a restored world, before the next step.
    pub(crate) fn restore_things(&mut self) {
        if let Some(rigid) = &mut self.falling.rigid {
            self.falling.tumbling.clear(rigid.as_mut());
        }
        for (_, entity, pose) in self.movers.each() {
            if let Ok(body) = self.world.body_mut(entity)
                && body.free.is_some()
                && !pose.is_gone()
            {
                body.motion = Motion::still(pose);
            }
        }
    }
}
