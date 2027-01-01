// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Finds the pushes that keep things apart and joints together.
//!
//! Every step is cut into short ones. In each, all contacts and joints push once after the
//! other, starting from what they pushed before. Errors are corrected like stiff springs
//! do, and then the speed that came from the correction is taken away again, so that
//! nothing jumps. This is the method of Box2D 3 ("TGS soft").

use crate::collide::{MAX_POINTS, Touch};
use glam::{Mat3, Quat, Vec2, Vec3};
use rigid_api::{Joint, Limits};
use std::f32::consts::{PI, TAU};

/// Things rest this far inside each other, so that they keep touching. In metres.
pub const SLOP: f32 = 0.002;
const FRICTION: f32 = 0.7;
/// As fast as overlapping things are moved apart, in metres a second.
const PUSH_OUT: f32 = 1.5;
/// As fast as a joint that came apart closes, and as it turns back into its limits.
const CLOSE: f32 = 8.0;
const TURN_BACK: f32 = 4.0;
/// Swings of less than this are none.
const STIFF: f32 = 0.02;
/// The share of the weight of a part that its joints hold by rubbing.
const RUBBING: f32 = 0.08;
const WEIGHT: f32 = 20.0;
/// How much more that is for each radian a second, so that no arm swings for long.
const STIRRING: f32 = 0.5;

/// A part while it moves, or something that nothing can push.
#[derive(Clone, Copy)]
pub struct Body {
    /// Its center of mass.
    pub position: Vec3,
    pub turn: Quat,
    pub velocity: Vec3,
    pub spin: Vec3,
    /// 1 / mass.
    pub light: f32,
    /// 1 / what resists turning, in the world.
    pub loose: Mat3,
    /// How far it has moved and turned since contacts were searched.
    pub moved: Vec3,
    pub turned: Vec3,
}

impl Body {
    pub const FIXED: Self = Self {
        position: Vec3::ZERO,
        turn: Quat::IDENTITY,
        velocity: Vec3::ZERO,
        spin: Vec3::ZERO,
        light: 0.0,
        loose: Mat3::ZERO,
        moved: Vec3::ZERO,
        turned: Vec3::ZERO,
    };

    fn push(&mut self, at: Vec3, push: Vec3) {
        self.velocity += push * self.light;
        self.spin += self.loose * at.cross(push);
    }

    pub fn advance(&mut self, seconds: f32) {
        let (way, angle) = (self.velocity * seconds, self.spin * seconds);
        self.position += way;
        self.moved += way;
        self.turn = turned(self.turn, angle);
        self.turned += angle;
    }
}

pub fn turned(turn: Quat, angle: Vec3) -> Quat {
    let change = Quat::from_xyzw(angle.x / 2.0, angle.y / 2.0, angle.z / 2.0, 0.0);
    (turn + change * turn).normalize()
}

/// How a spring corrects, whatever it holds.
#[derive(Clone, Copy)]
pub struct Soft {
    rate: f32,
    mass: f32,
    forget: f32,
}

impl Soft {
    const HARD: Self = Self {
        rate: 0.0,
        mass: 1.0,
        forget: 0.0,
    };

    /// Swings this often a second. More `damping` than 1 never swings.
    pub fn new(often: f32, damping: f32, seconds: f32) -> Self {
        let speed = TAU * often.min(0.25 / seconds);
        let a = 2.0 * damping + seconds * speed;
        let b = seconds * speed * a;
        let c = 1.0 / (1.0 + b);
        Self {
            rate: speed / a,
            mass: b * c,
            forget: c,
        }
    }
}

fn two(bodies: &mut [Body], a: usize, b: usize) -> Option<(&mut Body, &mut Body)> {
    bodies.get_disjoint_mut([a, b]).ok().map(|[a, b]| (a, b))
}

/// Which two things touch. The second can always be pushed.
pub type Key = (Whose, Whose);

/// Of a shape. In this order, what comes last wins if not everything can work out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Whose {
    /// An assembly and its shape.
    Free(u32, u32),
    /// A mover and its shape.
    Mover(u32, u32),
    /// A brush.
    Fixed(u32),
}

#[derive(Clone)]
pub struct Contact {
    pub key: Key,
    pub bodies: [usize; 2],
    normal: Vec3,
    sides: [Vec3; 2],
    points: [Held; MAX_POINTS],
    count: usize,
}

#[derive(Clone, Copy, Default)]
struct Held {
    id: u32,
    at: Vec3,
    apart: f32,
    arms: [Vec3; 2],
    /// What pushing by 1 turns, for each body, along the normal and both sides.
    turns: [[Vec3; 2]; 3],
    masses: Vec3,
    push: f32,
    rub: Vec2,
}

impl Contact {
    pub fn new(key: Key, bodies: [usize; 2], touch: &Touch, all: &[Body]) -> Self {
        let normal = touch.normal;
        let (u, v) = normal.any_orthonormal_pair();
        let [a, b] = bodies.map(|i| &all[i]);
        let mut points = [Held::default(); MAX_POINTS];
        for (held, point) in points.iter_mut().zip(touch.points()) {
            let arms = [point.at - a.position, point.at - b.position];
            let turns = [normal, u, v].map(|way| {
                let turn = |body: &Body, arm: Vec3| body.loose * arm.cross(way);
                [turn(a, arms[0]), turn(b, arms[1])]
            });
            let mass = |i: usize, way: Vec3| {
                let turning =
                    turns[i][0].dot(arms[0].cross(way)) + turns[i][1].dot(arms[1].cross(way));
                1.0 / (a.light + b.light + turning)
            };
            *held = Held {
                id: point.id,
                at: point.at,
                apart: point.apart + SLOP,
                arms,
                turns,
                masses: Vec3::new(mass(0, normal), mass(1, u), mass(2, v)),
                push: 0.0,
                rub: Vec2::ZERO,
            };
        }
        Self {
            key,
            bodies,
            normal,
            sides: [u, v],
            points,
            count: touch.points().len(),
        }
    }

    /// Starts with what it pushed before, for steps that are `longer` times as long.
    pub fn remember(&mut self, old: &Self, longer: f32) {
        if self.normal.dot(old.normal) < 0.9 {
            return;
        }
        let mut is_free = [true; MAX_POINTS];
        for held in &mut self.points[..self.count] {
            let near = |p: &Held| p.at.distance_squared(held.at) < 0.02 * 0.02;
            let free = || (0..old.count).filter(|i| is_free[*i]);
            let same = free().find(|i| old.points[*i].id == held.id);
            if let Some(i) = same.or_else(|| free().find(|i| near(&old.points[*i]))) {
                is_free[i] = false;
                let before = &old.points[i];
                let rub = old.sides[0] * before.rub.x + old.sides[1] * before.rub.y;
                held.push = before.push * longer;
                held.rub = Vec2::new(self.sides[0].dot(rub), self.sides[1].dot(rub)) * longer;
            }
        }
    }

    /// The depth of the deepest point at which the first one goes into the second, if `way`
    /// is how fast the first one is at a point.
    pub fn depth(&self, way: impl Fn(Vec3) -> Vec3) -> f32 {
        let points = self.points[..self.count].iter();
        let closer = points.filter(|held| way(held.at).dot(self.normal) > 1e-3);
        closer.map(|held| -held.apart).fold(0.0, f32::max)
    }

    pub fn start(&self, bodies: &mut [Body]) {
        let Some((a, b)) = two(bodies, self.bodies[0], self.bodies[1]) else {
            return;
        };
        for held in &self.points[..self.count] {
            let way =
                self.normal * held.push + self.sides[0] * held.rub.x + self.sides[1] * held.rub.y;
            let turn = |i: usize| {
                held.turns[0][i] * held.push
                    + held.turns[1][i] * held.rub.x
                    + held.turns[2][i] * held.rub.y
            };
            a.velocity -= way * a.light;
            a.spin -= turn(0);
            b.velocity += way * b.light;
            b.spin += turn(1);
        }
    }

    /// With a spring it also corrects errors.
    pub fn solve(&mut self, bodies: &mut [Body], spring: Option<Soft>, seconds: f32) {
        let Some((a, b)) = two(bodies, self.bodies[0], self.bodies[1]) else {
            return;
        };
        let (normal, [u, v]) = (self.normal, self.sides);
        for held in &mut self.points[..self.count] {
            let speed =
                b.velocity + b.spin.cross(held.arms[1]) - a.velocity - a.spin.cross(held.arms[0]);
            let wanted =
                held.rub - Vec2::new(speed.dot(u) * held.masses.y, speed.dot(v) * held.masses.z);
            let rub = wanted.clamp_length_max(FRICTION * held.push);
            let change = rub - held.rub;
            held.rub = rub;
            let way = u * change.x + v * change.y;
            a.velocity -= way * a.light;
            a.spin -= held.turns[1][0] * change.x + held.turns[2][0] * change.y;
            b.velocity += way * b.light;
            b.spin += held.turns[1][1] * change.x + held.turns[2][1] * change.y;
        }
        let moved = b.moved - a.moved;
        for held in &mut self.points[..self.count] {
            let apart = held.apart
                + normal.dot(moved + b.turned.cross(held.arms[1]) - a.turned.cross(held.arms[0]));
            let (wanted, soft) = match spring {
                _ if apart > 0.0 => (apart / seconds, Soft::HARD),
                Some(soft) => ((soft.rate * apart).max(-PUSH_OUT), soft),
                None => (0.0, Soft::HARD),
            };
            let speed =
                b.velocity + b.spin.cross(held.arms[1]) - a.velocity - a.spin.cross(held.arms[0]);
            let push =
                -held.masses.x * soft.mass * (normal.dot(speed) + wanted) - soft.forget * held.push;
            let push = (held.push + push).max(0.0);
            let change = push - held.push;
            held.push = push;
            let way = normal * change;
            a.velocity -= way * a.light;
            a.spin -= held.turns[0][0] * change;
            b.velocity += way * b.light;
            b.spin += held.turns[0][1] * change;
        }
    }
}

/// Something that may turn only one way.
#[derive(Clone, Copy, Default)]
struct Stop {
    /// Turning around it goes away from the limit.
    axis: Vec3,
    /// How far it is from the limit. Less than 0 is beyond.
    left: f32,
    mass: f32,
    push: f32,
}

impl Stop {
    /// Far from the limit there is nothing to do.
    fn set(&mut self, axis: Vec3, left: f32, loose: Mat3) {
        *self = Self {
            axis,
            left,
            mass: 1.0 / axis.dot(loose * axis).max(1e-9),
            push: if left < 0.3 { self.push } else { 0.0 },
        };
    }

    fn solve(&mut self, a: &mut Body, b: &mut Body, spring: Option<Soft>, seconds: f32) {
        if self.left >= 0.3 {
            return;
        }
        let (wanted, soft) = match spring {
            _ if self.left > 0.0 => (self.left / seconds, Soft::HARD),
            Some(soft) => ((soft.rate * self.left).max(-TURN_BACK), soft),
            None => (0.0, Soft::HARD),
        };
        let speed = (b.spin - a.spin).dot(self.axis);
        let change = -self.mass * soft.mass * (speed + wanted) - soft.forget * self.push;
        let push = (self.push + change).max(0.0);
        let change = self.axis * (push - self.push);
        self.push = push;
        a.spin -= a.loose * change;
        b.spin += b.loose * change;
    }
}

/// A joint and what it pushed last.
#[derive(Clone)]
pub struct Hinge {
    /// From the centers of mass.
    arms: [Vec3; 2],
    frames: [Quat; 2],
    limits: Limits,
    /// As hard as it can rub, in newton metres.
    rubbing: f32,
    push: Vec3,
    rub: Vec3,
    lock: Vec2,
    stops: [Stop; 3],
    // What follows holds for one short step.
    at: [Vec3; 2],
    error: Vec3,
    mass: Mat3,
    rub_mass: Mat3,
    /// Around both, nothing may turn.
    locked: Option<[Vec3; 2]>,
    lock_error: Vec2,
    lock_masses: Vec2,
}

impl Hinge {
    /// `centers` are the centers of mass of both parts, and `masses` their masses.
    pub fn new(joint: &Joint, centers: [Vec3; 2], masses: [f32; 2]) -> Self {
        let arms = [0, 1].map(|i| joint.frames[i].position - centers[i]);
        let lighter = usize::from(masses[1] <= masses[0]);
        Self {
            arms,
            frames: joint.frames.map(|frame| frame.turn.normalize()),
            limits: joint.limits,
            rubbing: RUBBING * WEIGHT * masses[lighter] * arms[lighter].length(),
            push: Vec3::ZERO,
            rub: Vec3::ZERO,
            lock: Vec2::ZERO,
            stops: [Stop::default(); 3],
            at: [Vec3::ZERO; 2],
            error: Vec3::ZERO,
            mass: Mat3::ZERO,
            rub_mass: Mat3::ZERO,
            locked: None,
            lock_error: Vec2::ZERO,
            lock_masses: Vec2::ZERO,
        }
    }

    pub fn forget(&mut self) {
        (self.push, self.rub, self.lock) = (Vec3::ZERO, Vec3::ZERO, Vec2::ZERO);
        self.stops = [Stop::default(); 3];
    }

    /// Where it is seen from both parts.
    pub fn ends(&self, a: &Body, b: &Body) -> [Vec3; 2] {
        [
            a.position + a.turn * self.arms[0],
            b.position + b.turn * self.arms[1],
        ]
    }

    pub fn start(&mut self, a: &mut Body, b: &mut Body, longer: f32) {
        self.at = [a.turn * self.arms[0], b.turn * self.arms[1]];
        self.error = b.position + self.at[1] - a.position - self.at[0];
        let resist = |body: &Body, arm: Vec3| {
            // The same as -[arm] * loose * [arm], with the matrix of a cross product.
            let cross = Mat3::from_cols(
                Vec3::new(0.0, arm.z, -arm.y),
                Vec3::new(-arm.z, 0.0, arm.x),
                Vec3::new(arm.y, -arm.x, 0.0),
            );
            cross * body.loose * cross
        };
        let light = Mat3::from_diagonal(Vec3::splat(a.light + b.light));
        self.mass = (light - resist(a, self.at[0]) - resist(b, self.at[1])).inverse();
        let loose = a.loose + b.loose;
        self.rub_mass = loose.inverse();
        self.limit(a, b, loose);

        self.push *= longer;
        self.rub *= longer;
        self.lock *= longer;
        let mut turn = self.rub;
        for stop in &mut self.stops {
            stop.push *= longer;
            turn += stop.axis * stop.push;
        }
        if let Some([u, v]) = self.locked {
            turn += u * self.lock.x + v * self.lock.y;
        }
        a.spin -= a.loose * turn;
        b.spin += b.loose * turn;
        a.push(self.at[0], -self.push);
        b.push(self.at[1], self.push);
    }

    /// Finds out how far it may still turn.
    fn limit(&mut self, a: &Body, b: &Body, loose: Mat3) {
        let (one, other) = (a.turn * self.frames[0], b.turn * self.frames[1]);
        let (x, other_x) = (one * Vec3::X, other * Vec3::X);
        let between = one.inverse() * other;
        let twist = 2.0 * libm::atan2f(between.x, between.w);
        let (cross, along) = (x.cross(other_x), x.dot(other_x));
        let (least, most) = match self.limits {
            Limits::Ball { twist, .. } => (-twist, twist),
            Limits::Hinge { least, most } => (least, most),
        };
        // The same angle can be told as one more turn.
        let middle = (least + most) / 2.0;
        let twist = middle + wrapped(twist - middle);
        // How the twist grows when the second part turns.
        let axis = (x + other_x) / (1.0 + along).max(0.1);
        if most - least < TAU {
            self.stops[0].set(axis, twist - least, loose);
            self.stops[1].set(-axis, most - twist, loose);
        }
        self.locked = None;
        match self.limits {
            Limits::Ball { swing, .. } if swing >= STIFF => {
                let size = cross.length();
                let away = match size > 1e-4 {
                    true => cross / size,
                    false => x.any_orthonormal_vector(),
                };
                let angle = libm::atan2f(size, along);
                self.stops[2].set(-away, swing - angle, loose);
            }
            _ => {
                let sides = [one * Vec3::Y, one * Vec3::Z];
                self.lock_error = Vec2::new(cross.dot(sides[0]), cross.dot(sides[1]));
                let mass = sides.map(|side| 1.0 / side.dot(loose * side).max(1e-9));
                self.lock_masses = mass.into();
                self.locked = Some(sides);
            }
        }
    }

    pub fn solve(&mut self, a: &mut Body, b: &mut Body, spring: Option<Soft>, seconds: f32) {
        let spin = b.spin - a.spin;
        let most = self.rubbing * (1.0 + STIRRING * spin.length()) * seconds;
        let rub = (self.rub - self.rub_mass * spin).clamp_length_max(most);
        let change = rub - self.rub;
        self.rub = rub;
        a.spin -= a.loose * change;
        b.spin += b.loose * change;

        for stop in &mut self.stops {
            stop.solve(a, b, spring, seconds);
        }
        let soft = spring.unwrap_or(Soft::HARD);
        if let Some(sides) = self.locked {
            for (i, side) in sides.into_iter().enumerate() {
                let wanted = (soft.rate * self.lock_error[i]).clamp(-TURN_BACK, TURN_BACK);
                let speed = (b.spin - a.spin).dot(side);
                let change = -self.lock_masses[i] * soft.mass * (speed + wanted)
                    - soft.forget * self.lock[i];
                self.lock[i] += change;
                a.spin -= a.loose * (side * change);
                b.spin += b.loose * (side * change);
            }
        }

        let wanted = (self.error * soft.rate).clamp_length_max(CLOSE);
        let speed = b.velocity + b.spin.cross(self.at[1]) - a.velocity - a.spin.cross(self.at[0]);
        let change = self.mass * (speed + wanted) * -soft.mass - self.push * soft.forget;
        self.push += change;
        a.push(self.at[0], -change);
        b.push(self.at[1], change);
    }
}

/// The same angle, from -PI to PI.
fn wrapped(angle: f32) -> f32 {
    angle - TAU * ((angle + PI) / TAU).floor()
}

/// What resists turning, or its opposite, for a body that is turned.
pub fn in_world(loose: Mat3, turn: Quat) -> Mat3 {
    let matrix = Mat3::from_quat(turn);
    matrix * loose * matrix.transpose()
}
