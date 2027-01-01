// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Movers that turn: their shapes at each angle, and what that does to players.

use super::*;
use glam::Mat3;
use std::f32::consts::TAU;

/// A turn is done in small steps, so that it carries and pushes players along the curve
/// and never jumps over one. No part goes further than this in a step, in metres.
const STEP: f32 = 0.15;
/// The same for the angle, in radians.
const STEP_ANGLE: f32 = 0.05;
/// More than `Motion` ever needs. Only something that jumps would take more.
const MAX_STEPS: f32 = 32.0;
/// Whoever is deeper inside a shape than this has not been pushed by it.
const MAX_WAY_OUT: f32 = 0.4;
/// How many shapes of one mover can push someone in one step, one after the other.
const PUSHES: usize = 8;
/// How far riders step aside who have no room where they are, in metres.
const ASIDE: [f32; 5] = [0.05, 0.1, 0.2, 0.4, 0.6];
const DIRECTIONS: usize = 12;
/// Players in the air who are over a mover by less than this, in metres, are in it.
const JUMP_REACH: f32 = 1.5;
/// Planes are the same if the cosine between them is more than this. For shapes that never
/// turn, less is enough. But one that slowly turns goes through all small angles, and
/// must not grow by leaving out a plane while somebody touches it.
const ALIKE: f32 = 0.999_999_9;

/// Whether what goes from one pose to the other does not turn on the way.
pub(crate) fn is_straight(from: Pose, to: Pose) -> bool {
    from.turn() == to.turn() && (!to.is_turned() || from.pivot() == to.pivot())
}

/// What stays the same about a shape at every angle.
pub(crate) struct Outline {
    planes: Vec<Plane>,
    /// For each plane. Empty for models.
    textures: Vec<usize>,
    corners: Vec<Vec3>,
    edges: Vec<Edge>,
}

struct Edge {
    ends: [Vec3; 2],
    /// With a length of 1.
    along: Vec3,
    /// The planes on both sides of it.
    beside: [usize; 2],
}

impl Outline {
    pub(crate) fn new(brush: &Brush) -> Self {
        let faces = brush.faces();
        let edges_of = |face: usize| {
            let corners = faces[face].corners();
            let next = corners.iter().cycle().skip(1);
            corners.iter().copied().zip(next.copied())
        };
        // Faces can round a corner that they share in different ways.
        let is_same = |a: Vec3, b: Vec3| a.distance_squared(b) < 1e-6;
        let mut edges = Vec::new();
        for face in 0..faces.len() {
            for (a, b) in edges_of(face) {
                let is_beside =
                    |i: &usize| edges_of(*i).any(|(c, d)| is_same(a, d) && is_same(b, c));
                if let Some(other) = (face + 1..faces.len()).find(is_beside)
                    && let Some(along) = (b - a).try_normalize()
                {
                    edges.push(Edge {
                        ends: [a, b],
                        along,
                        beside: [face, other],
                    });
                }
            }
        }
        let mut corners: Vec<Vec3> = Vec::new();
        for corner in faces.iter().flat_map(|face| face.corners()) {
            if !corners.contains(corner) {
                corners.push(*corner);
            }
        }
        Self {
            planes: faces.iter().map(|face| face.plane).collect(),
            textures: faces.iter().map(|face| face.paint.texture).collect(),
            corners,
            edges,
        }
    }

    pub(crate) fn without_textures(self) -> Self {
        Self {
            textures: Vec::new(),
            ..self
        }
    }

    /// Makes `solid` this shape, turned like `pose`, but not moved. It has the same planes
    /// as if `Solid::new` had made it from a shape that is turned like this.
    fn turn(&self, pose: Pose, solid: &mut Solid) {
        let (turn, pivot) = (Mat3::from_quat(pose.turn()), pose.pivot());
        let turned = |point: Vec3| pivot + turn * (point - pivot);
        let corners = || self.corners.iter().map(|corner| turned(*corner));
        let min = corners().fold(Vec3::INFINITY, Vec3::min);
        let max = corners().fold(Vec3::NEG_INFINITY, Vec3::max);
        let Solid {
            bounds,
            planes,
            faces,
        } = solid;
        *bounds = Bounds { min, max };
        planes.clear();
        planes.extend(self.planes.iter().map(|plane| {
            let normal = turn * plane.normal;
            let from_pivot = plane.distance - plane.normal.dot(pivot);
            Plane {
                normal,
                distance: from_pivot + normal.dot(pivot),
            }
        }));
        faces.clear();
        let normals = planes.iter().map(|plane| plane.normal);
        faces.extend(normals.zip(self.textures.iter().copied()));
        for axis in Vec3::AXES {
            add_plane(planes, axis, max.dot(axis), ALIKE);
            add_plane(planes, -axis, -min.dot(axis), ALIKE);
        }
        for edge in &self.edges {
            let along = turn * edge.along;
            let [a, b] = edge.beside.map(|face| planes[face].normal);
            let across = a.cross(b);
            for axis in Vec3::AXES {
                let normal = along.cross(axis);
                if normal.length() < 0.01 {
                    continue;
                }
                // Only a plane between the two faces touches nothing but the edge.
                let sides = [a.cross(normal), normal.cross(b)].map(|side| side.dot(across));
                let normal = match sides {
                    [a, b] if a > 0.0 && b > 0.0 => normal.normalize(),
                    [a, b] if a < 0.0 && b < 0.0 => -normal.normalize(),
                    _ => continue,
                };
                let [a, b] = edge.ends.map(|end| normal.dot(turned(end)));
                add_plane(planes, normal, a.max(b), ALIKE);
            }
        }
    }
}

impl Mover {
    /// The box around it, turned like `pose`, but not moved.
    pub(crate) fn around(&self, pose: Pose) -> Bounds {
        match pose.is_turned() {
            true => pose.moved(-pose.place()).bounds(self.bounds),
            false => self.bounds,
        }
    }

    pub(crate) fn set_pose(&mut self, pose: Pose) {
        let is_same = is_straight(self.pose, pose);
        self.pose = pose;
        if is_same {
            return;
        }
        self.around = self.around(pose);
        if pose.is_turned() {
            // The lists of planes are used again.
            self.turned
                .resize(self.outlines.len(), Solid::from_box(&self.around));
            for (outline, solid) in self.outlines.iter().zip(&mut self.turned) {
                outline.turn(pose, solid);
            }
        }
    }

    /// The first of its shapes that a player is in.
    fn shape_around(&self, player: &PlayerState) -> Option<&Solid> {
        let (middle, half) = self.box_of(player);
        self.solids().iter().find(|solid| {
            let mut hit = Hit::nothing();
            solid.sweep(middle, middle, half, &mut hit);
            hit.stuck
        })
    }

    /// Whether a player is in one of its shapes, by more than rounding can add up to.
    pub(crate) fn holds(&self, player: &PlayerState) -> bool {
        let (middle, half) = self.box_of(player);
        let mut hit = Hit::nothing();
        for solid in self.solids() {
            solid.sweep(middle, middle, half - 2.0 * GAP, &mut hit);
        }
        hit.stuck
    }

    /// The middle of a player's box, as its shapes see it, and half its size.
    fn box_of(&self, player: &PlayerState) -> (Vec3, Vec3) {
        let Bounds { min, max } = player.bounds();
        ((min + max) / 2.0 - self.pose.place(), (max - min) / 2.0)
    }
}

/// A way out of a shape: over a plane with this normal, which is `depth` away.
struct WayOut {
    normal: Vec3,
    depth: f32,
}

impl WayOut {
    /// Floors lift players straight up, and everything else pushes them away.
    fn direction(&self) -> Vec3 {
        match self.is_floor() {
            true => Vec3::Z,
            false => self.normal,
        }
    }

    fn is_floor(&self) -> bool {
        self.normal.z >= WALKABLE
    }

    /// How far it is in this direction.
    fn along(&self, direction: Vec3) -> f32 {
        self.depth / self.normal.dot(direction)
    }

    /// Goes this way, along other shapes if they are in the way, and not back into what
    /// has these `surfaces`. `None` if they leave no room.
    fn free(&self, others: &Step, player: &PlayerState, surfaces: &[Vec3]) -> Option<Vec3> {
        let wanted = self.direction();
        let mut surfaces = surfaces.to_vec();
        let is_free = surfaces.iter().all(|normal| wanted.dot(*normal) >= 0.0);
        let mut direction = match is_free {
            true => wanted,
            false => redirect(wanted, &surfaces).try_normalize()?,
        };
        for _ in 0..3 {
            let length = self.along(direction);
            if !(0.0..=MAX_WAY_OUT).contains(&length) {
                return None;
            }
            let hit = others.sweep(player, direction * length);
            if hit.stuck {
                return None;
            }
            if hit.fraction == 1.0 {
                return Some(direction * length);
            }
            surfaces.push(hit.normal);
            direction = redirect(wanted, &surfaces).try_normalize()?;
        }
        None
    }
}

/// All ways out of a shape for a box with this middle and half size, the shortest first.
/// Who rides on the shape prefers its floor, unless that is so far up that they are beside
/// the shape, such as a bench in a wagon.
fn ways_out(solid: &Solid, middle: Vec3, half: Vec3, rides: bool) -> Vec<WayOut> {
    let ways = solid.planes.iter().map(|plane| WayOut {
        normal: plane.normal,
        depth: plane.distance + plane.normal.abs().dot(half) - plane.normal.dot(middle) + GAP,
    });
    let mut ways: Vec<WayOut> = ways.collect();
    let length = |way: &WayOut| way.along(way.direction());
    let is_second = |way: &WayOut| rides && !(way.is_floor() && length(way) <= STEP);
    ways.sort_by(|a, b| {
        let first = is_second(a).cmp(&is_second(b));
        first.then(length(a).total_cmp(&length(b)))
    });
    ways
}

fn steps(from: Pose, to: Pose, bounds: Bounds) -> f32 {
    let Bounds { min, max } = bounds;
    let corners = (0..8).map(|i| {
        let is_max = glam::BVec3::new(i & 1 > 0, i & 2 > 0, i & 4 > 0);
        Vec3::select(is_max, max, min)
    });
    let ways = corners.map(|corner| from.apply(corner).distance(to.apply(corner)));
    let furthest = ways.fold(0.0, f32::max);
    let angle = from.turn().angle_between(to.turn());
    let steps = (furthest / STEP).max(angle / STEP_ANGLE);
    steps.ceil().clamp(1.0, MAX_STEPS)
}

impl Classic {
    /// Like `move_one`, for one that turns on the way.
    pub(crate) fn turn_mover(
        &mut self,
        mover: usize,
        to: Pose,
        ride: &[Option<usize>],
        players: &mut [&mut PlayerState],
    ) -> bool {
        let Mover { pose, bounds, .. } = self.movers.list[mover];
        let from = pose;
        let steps = steps(from, to, bounds);
        let pose = |step: f32| match step == steps {
            true => to,
            false => from.lerp(to, step / steps),
        };
        let is_near = |player: &PlayerState| {
            let Bounds { min, max } = player.bounds();
            let reach = Bounds {
                min: min - 2.0 * GROUND_REACH,
                max: max + 2.0 * GROUND_REACH,
            };
            (0..=steps as u32).any(|i| pose(i as f32).bounds(bounds).overlaps(&reach))
        };
        if players.iter().any(|player| is_near(player)) {
            let mut moved: Vec<PlayerState> = players.iter().map(|player| **player).collect();
            // Those on a head go where the one below them goes.
            let mut order: Vec<usize> = (0..moved.len()).collect();
            order.sort_by_key(|i| ride[*i] != Some(*i));
            for step in 1..=steps as u32 {
                let (last, next) = (pose((step - 1) as f32), pose(step as f32));
                let start = moved.clone();
                let shapes = &self.movers.list[mover];
                let inside: Vec<bool> = start.iter().map(|player| shapes.holds(player)).collect();
                self.movers.list[mover].set_pose(next);
                for &i in &order {
                    // Someone who is already inside must be able to get out.
                    if inside[i] {
                        continue;
                    }
                    let here = start[i].position;
                    let by = ride[i].map(|below| match below == i {
                        true => last.carry(next, here) - here,
                        false => moved[below].position - start[below].position,
                    });
                    let mut player = start[i];
                    let has_room = self.make_room(mover, last, by, &mut player)
                        || self.is_over(mover, last, &start[i])
                            && self.step_aside(mover, [last, next], &mut player, &start[i]);
                    if !has_room {
                        self.movers.list[mover].set_pose(from);
                        return false;
                    }
                    if ride[i] == Some(i) {
                        self.settle(mover, &mut player);
                    }
                    moved[i] = player;
                }
            }
            for (player, moved) in players.iter_mut().zip(moved) {
                **player = moved;
            }
        }
        self.movers.list[mover].set_pose(to);
        self.movers.has_moved(mover);
        true
    }

    /// Brings a player out of a mover that has just come from `last`. Riders first go by
    /// `by`. Returns false if there is no room.
    fn make_room(
        &self,
        mover: usize,
        last: Pose,
        by: Option<Vec3>,
        player: &mut PlayerState,
    ) -> bool {
        let others = self.step(Some(mover));
        let mover = &self.movers.list[mover];
        if let Some(by) = by {
            player.position += by * others.sweep(player, by).fraction;
        }
        // Between two shapes, straight ways out of each would lead into the other one, again
        // and again.
        let mut left: Vec<Vec3> = Vec::new();
        for push in 0..PUSHES {
            let Some(solid) = mover.shape_around(player) else {
                return true;
            };
            let (middle, half) = mover.box_of(player);
            let ways = ways_out(solid, middle, half, by.is_some());
            if push == 0 && by.is_none() {
                // First the same way as the surface where it touches the player.
                let normal = ways[0].normal;
                let side = normal.map(|n| if n.abs() < 1e-3 { 0.0 } else { n.signum() });
                let touches = middle + mover.pose.place() - half * side;
                let by = last.carry(mover.pose, touches) - touches;
                if by.dot(normal) > 0.0 {
                    player.position += by * others.sweep(player, by).fraction;
                    continue;
                }
            }
            let free = |left: &[Vec3]| {
                let way_out = |way: &WayOut| {
                    let by = way.free(&others, player, left)?;
                    Some((way.direction(), by))
                };
                ways.iter().find_map(way_out)
            };
            let free = free(&left).or_else(|| free(&[]));
            let Some((surface, by)) = free else {
                return false;
            };
            left.push(surface);
            player.position += by;
        }
        mover.shape_around(player).is_none()
    }

    /// Whether a player stands on a mover at `last`, or jumps there.
    fn is_over(&mut self, mover: usize, last: Pose, player: &PlayerState) -> bool {
        let next = self.movers.list[mover].pose;
        self.movers.list[mover].set_pose(last);
        let down = Vec3::NEG_Z * JUMP_REACH;
        let way_down = |without| {
            let step = self.step(without);
            step.sweep_thinner(player, down, 2.0 * GAP).fraction
        };
        let is_over = way_down(None) < way_down(Some(mover));
        self.movers.list[mover].set_pose(next);
        is_over
    }

    /// For a rider for whom it gets too narrow, such as beside a bench in a wagon that
    /// stands at an angle now: looks for the nearest place that they could walk to, and
    /// that has room. `start` is where they were at the first of both poses. Returns
    /// whether there is one.
    fn step_aside(
        &mut self,
        mover: usize,
        [last, next]: [Pose; 2],
        player: &mut PlayerState,
        start: &PlayerState,
    ) -> bool {
        // Most walls of a mover go along its sides, so these directions lead past them.
        let yaw = last.yaw();
        for length in ASIDE {
            for i in 0..DIRECTIONS {
                let angle = yaw + TAU * i as f32 / DIRECTIONS as f32;
                let aside = Vec3::new(angle.cos(), angle.sin(), 0.0) * length;
                self.movers.list[mover].set_pose(last);
                let is_free = {
                    let all = self.step(None);
                    let hit = all.sweep_thinner(start, aside, 2.0 * GAP);
                    !hit.stuck && hit.fraction == 1.0
                };
                self.movers.list[mover].set_pose(next);
                if !is_free {
                    continue;
                }
                let position = start.position + aside;
                let by = last.carry(next, position) - position;
                *player = PlayerState { position, ..*start };
                if self.make_room(mover, last, Some(by), player) {
                    return true;
                }
            }
        }
        false
    }

    /// Puts a rider back onto a floor that tilts away below them.
    fn settle(&self, mover: usize, player: &mut PlayerState) {
        let down = Vec3::NEG_Z * GROUND_REACH;
        let floor = self.sweep_mover(mover, player, down);
        if !floor.stuck && floor.fraction < 1.0 && floor.normal.z >= WALKABLE {
            let others = self.step(Some(mover));
            let rest = others.sweep(player, down).fraction;
            player.position += down * floor.fraction.min(rest);
        }
    }
}
