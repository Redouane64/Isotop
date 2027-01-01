// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lets things fall, turn and hang together freely, without any library.
//!
//! In every step, [`collide`] finds where shapes touch, and [`solve`] how they push each
//! other. Assemblies that touch are a group, and a group that hardly moves comes to rest:
//! nothing of it is calculated until something touches or moves it.
//!
//! Everything happens in the same order each time, so the same calls give the same result.

mod collide;
mod hull;
mod solve;

use box_tree::BoxTree;
use collide::{Point, Scratch, Touch};
use glam::{Mat3, Quat, Vec3};
use hull::Hull;
use map_api::{MAX_COORDINATE, Map};
use modules::{Module, Provides, RegisterError, Registry};
use physics_api::Pose;
use rigid_api::*;
use solve::{Body, Contact, Hinge, Soft, Whose};

pub const BACKEND: Backend = Backend {
    name: "small",
    create: |map| Box::new(Small::new(map)),
};

pub struct SmallModule;

impl Module for SmallModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "rigid_small",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Only("rigid bodies")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.provide(BACKEND)
    }
}

/// Short steps in each step.
const SHORT_STEPS: usize = 4;
/// When something moves farther than this in a step, in metres, it looks for contacts more
/// often. Walls are at least this thick.
const LEAP: f32 = 0.1;
const MAX_LOOKS: usize = 7;
/// Contacts are found this early.
const MARGIN: f32 = 0.01;
/// What moves and turns by less than this in `REST_TIME` seconds comes to rest.
const REST_WAY: f32 = 0.005;
const REST_TURN: f32 = 0.03;
const REST_TIME: f32 = 0.5;
/// What has been slower than this for long, on average, in metres a second, is tired: every
/// second, it may move and turn by this share more, up to the last, and still comes to
/// rest. So a heap in which someone is squeezed doesn't tremble for ever.
const TIRED_SPEED: f32 = 1.0;
const TIRED_SHARE: f32 = 0.5;
const MOST_TIRED: f32 = 6.0;
/// After this many seconds, parts with less than this share of the weight no longer count: a
/// hand that trembles because the arm is squeezed would keep the whole body awake.
const TIRED_TIME: f32 = 3.0;
const TIRED_WEIGHT: f32 = 0.04;
/// The share of the spin that everything loses every second, as in thick air.
const SPIN_LOSS: f32 = 0.5;
/// The most that a speed usually grows in a step, in metres a second.
const GAIN: f32 = 0.5;
/// A mover that jumps farther pushes nothing.
const MAX_PUSH_WAY: f32 = 1.0;
/// Brushes near one shape or between two parts that count, and as many of movers. A map that
/// has more in one place is made to take long, because each is compared with all others.
const MAX_NEAR: usize = 128;
/// Joints that are this far apart may have a wall between them.
const TORN: f32 = 0.05;
/// How deep a line from part to part has to be in a wall to count.
const THROUGH: f32 = 0.01;
/// Nothing falls farther than this.
const END: f32 = 2.0 * MAX_COORDINATE;

struct Shape {
    part: usize,
    /// Seen from the center of mass.
    home: Hull,
    world: Hull,
}

struct Piece {
    /// Its center of mass, seen from its place.
    center: Vec3,
    mass: f32,
    /// 1 / what resists turning, seen from the part.
    loose: Mat3,
    body: Body,
    /// The size from its center of mass.
    radius: f32,
    /// Parts that it passes through, one bit for each.
    passes: u32,
    /// Where it was when it last moved.
    rested: (Vec3, Quat),
}

struct Item {
    id: AssemblyId,
    pieces: Vec<Piece>,
    shapes: Vec<Shape>,
    joints: Vec<([usize; 2], Hinge)>,
    mover: Option<usize>,
    /// More movers that it passes through.
    passed: Vec<usize>,
    /// From part to part along joints, from the heaviest: the joint, and the
    /// two parts in this order. Empty without joints.
    chain: Vec<(usize, [usize; 2])>,
    /// Parts behind a brush, with the face through which they have to come back.
    behind: Vec<(usize, usize, usize)>,
    /// Whether it may be behind something.
    is_lost: bool,
    min: Vec3,
    max: Vec3,
    /// Of its fastest point, at most.
    speed: f32,
    /// For how long it has hardly moved.
    still: f32,
    /// For how long it has been slow.
    slow: f32,
    /// Those that came to rest together have the same number.
    resting: Option<u32>,
    /// What acted on each part when it came to rest.
    rested: Vec<Around>,
}

impl Item {
    fn all_around(
        &self,
        around: &dyn Fn(AssemblyId, Vec3) -> Around,
    ) -> impl Iterator<Item = Around> {
        let pieces = self.pieces.iter();
        pieces.map(|piece| around(self.id, piece.body.position))
    }
}

struct Mover {
    home: Vec<Hull>,
    world: Vec<Hull>,
    /// What its motion is told around, where the map puts it.
    middle: Vec3,
    pose: Pose,
    target: Option<Pose>,
    min: Vec3,
    max: Vec3,
    velocity: Vec3,
    spin: Vec3,
}

impl Mover {
    fn place(&mut self, pose: Pose) {
        self.pose = pose;
        let position = pose.apply(Vec3::ZERO);
        (self.min, self.max) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        for (world, home) in self.world.iter_mut().zip(&self.home) {
            world.follow(home, pose.turn(), position);
            (self.min, self.max) = (self.min.min(world.min), self.max.max(world.max));
        }
    }
}

pub struct Small {
    brushes: Vec<Hull>,
    places: BoxTree,
    movers: Vec<Mover>,
    /// By their number.
    items: Vec<Item>,
    next: u32,
    /// In the order of their keys.
    contacts: Vec<Contact>,
    /// Items that touched in the last step.
    touching: Vec<(usize, usize)>,
    /// How long the short steps were.
    short: f32,
    scratch: Scratch,
}

fn are_near(a: (Vec3, Vec3), b: (Vec3, Vec3)) -> bool {
    a.0.cmple(b.1).all() && b.0.cmple(a.1).all()
}

impl Small {
    fn new(map: &Map) -> Self {
        let brushes: Vec<Hull> = map.brushes.iter().filter_map(Hull::of_brush).collect();
        let movers = map.movers.iter().map(|mover| {
            let home: Vec<Hull> = mover.brushes.iter().filter_map(Hull::of_brush).collect();
            let mut mover = Mover {
                world: home.clone(),
                home,
                middle: Vec3::ZERO,
                pose: Pose::HOME,
                target: None,
                min: Vec3::ZERO,
                max: Vec3::ZERO,
                velocity: Vec3::ZERO,
                spin: Vec3::ZERO,
            };
            mover.place(Pose::HOME);
            if !mover.home.is_empty() {
                mover.middle = (mover.min + mover.max) / 2.0;
            }
            mover
        });
        Self {
            places: BoxTree::new(brushes.iter().map(|b| (b.min, b.max))),
            movers: movers.collect(),
            brushes,
            items: Vec::new(),
            next: 0,
            contacts: Vec::new(),
            touching: Vec::new(),
            short: 0.0,
            scratch: Scratch::default(),
        }
    }

    fn find(&self, id: AssemblyId) -> Option<usize> {
        self.items.binary_search_by_key(&id, |item| item.id).ok()
    }

    fn wake(&mut self, index: usize) {
        (self.items[index].still, self.items[index].slow) = (0.0, 0.0);
        if let Some(number) = self.items[index].resting {
            for item in &mut self.items {
                if item.resting == Some(number) {
                    item.resting = None;
                    (item.still, item.slow) = (0.0, 0.0);
                }
            }
        }
    }

    fn wake_near(&mut self, space: (Vec3, Vec3)) {
        let space = (space.0 - MARGIN, space.1 + MARGIN);
        for i in 0..self.items.len() {
            let item = &self.items[i];
            if item.resting.is_none() || !are_near(space, (item.min, item.max)) {
                continue;
            }
            let mut shapes = item.shapes.iter().map(|s| (s.world.min, s.world.max));
            if shapes.any(|shape| are_near(space, shape)) {
                self.wake(i);
            }
        }
    }

    /// Wind, or the current of water, can begin where something rests.
    fn wake_changed(&mut self, around: &dyn Fn(AssemblyId, Vec3) -> Around) {
        for i in 0..self.items.len() {
            let item = &self.items[i];
            if item.resting.is_some() && !item.all_around(around).eq(item.rested.iter().copied()) {
                self.wake(i);
            }
        }
    }

    /// Starts all movers that have to be somewhere else after this step.
    fn start_movers(&mut self, seconds: f32) {
        for i in 0..self.movers.len() {
            let mover = &mut self.movers[i];
            (mover.velocity, mover.spin) = (Vec3::ZERO, Vec3::ZERO);
            let Some(to) = mover.target.take().filter(|to| *to != mover.pose) else {
                continue;
            };
            let from = mover.pose;
            let way = to.apply(mover.middle) - from.apply(mover.middle);
            let mut spaces: Vec<_> = mover.world.iter().map(|h| (h.min, h.max)).collect();
            if from.is_gone() || to.is_gone() || way.length() > MAX_PUSH_WAY {
                mover.place(to);
            } else {
                let turn = to.turn() * from.turn().inverse();
                let turn = if turn.w < 0.0 { -turn } else { turn };
                let (axis, size) = (turn.xyz(), turn.xyz().length());
                if size > 1e-6 {
                    mover.spin = axis / size * (2.0 * libm::atan2f(size, turn.w) / seconds);
                }
                mover.velocity = way / seconds;
                mover.place(to);
            }
            for (space, hull) in spaces.iter_mut().zip(&mover.world) {
                *space = (space.0.min(hull.min), space.1.max(hull.max));
            }
            if mover.velocity != Vec3::ZERO || mover.spin != Vec3::ZERO {
                mover.place(from);
                mover.target = Some(to);
            }
            // Not one box around everything, or a long train wakes up the whole station.
            for space in spaces {
                self.wake_near(space);
            }
        }
    }

    /// How often to look for contacts in a step.
    fn looks(&self, seconds: f32) -> usize {
        let awake = self.items.iter().filter(|item| item.resting.is_none());
        let pieces = awake.flat_map(|item| &item.pieces);
        let speeds = pieces.map(|piece| {
            let turning = piece.body.spin.length() * piece.radius;
            piece.body.velocity.length() + turning.min(piece.radius / seconds)
        });
        let fastest = speeds.fold(0.0, f32::max);
        ((fastest * seconds / LEAP).ceil() as usize).clamp(1, MAX_LOOKS)
    }

    /// Looks for contacts once, and goes on by some short steps.
    fn go_on(
        &mut self,
        seconds: f32,
        short_steps: usize,
        around: &dyn Fn(AssemblyId, Vec3) -> Around,
    ) {
        let mut bodies = vec![Body::FIXED];
        let mut around_bodies = vec![Around::default()];
        let mut mover_bodies = Vec::with_capacity(self.movers.len());
        for mover in &self.movers {
            let moves = mover.velocity != Vec3::ZERO || mover.spin != Vec3::ZERO;
            mover_bodies.push(if moves { bodies.len() } else { 0 });
            if moves {
                bodies.push(Body {
                    position: mover.pose.apply(mover.middle),
                    velocity: mover.velocity,
                    spin: mover.spin,
                    ..Body::FIXED
                });
                around_bodies.push(Around::default());
            }
        }
        let mut awake = Awake {
            starts: vec![None; self.items.len()],
            order: Vec::new(),
            bodies,
            around: around_bodies,
        };
        for (i, item) in self.items.iter().enumerate() {
            if item.resting.is_none() {
                awake.add(i, item, around);
            }
        }

        let mut found: Vec<(solve::Key, [usize; 2], Touch)> = Vec::new();
        self.touching.clear();
        // Whoever is touched wakes up, which makes the list longer.
        let mut next = 0;
        while let Some(&i) = awake.order.get(next) {
            let is_done = |j: usize| awake.order[..=next].contains(&j);
            self.find_lost(i);
            let start = awake.start(i);
            self.touch_map(i, seconds, &mut |key, part, touch| {
                found.push((key, [0, start + part], touch));
            });
            self.touch_movers(i, seconds, &mut |mover, key, part, touch| {
                found.push((key, [mover_bodies[mover], start + part], touch));
            });
            self.touch_itself(i, seconds, &mut |key, parts, touch| {
                found.push((key, parts.map(|part| start + part), touch));
            });
            let others: Vec<usize> = (0..self.items.len()).filter(|j| !is_done(*j)).collect();
            for j in others {
                let pair = [i.min(j), i.max(j)];
                let before = found.len();
                self.touch_other(pair, seconds, &mut |key, parts, touch| {
                    found.push((key, parts, touch));
                });
                if found.len() == before {
                    continue;
                }
                self.touching.push((i, j));
                if let Some(number) = self.items[j].resting {
                    for (k, item) in self.items.iter().enumerate() {
                        if item.resting == Some(number) {
                            awake.add(k, item, around);
                        }
                    }
                    self.wake(j);
                }
                for (_, parts, _) in &mut found[before..] {
                    *parts = [0, 1].map(|side| awake.start(pair[side]) + parts[side]);
                }
            }
            next += 1;
        }
        awake.order.sort_unstable();
        // No key comes twice.
        found.sort_unstable_by_key(|(key, ..)| *key);

        let short = seconds / short_steps as f32;
        let longer = match self.short > 0.0 {
            true => short / self.short,
            false => 1.0,
        };
        self.short = short;
        let mut contacts = Vec::with_capacity(found.len());
        for (key, pair, touch) in &found {
            let mut contact = Contact::new(*key, *pair, touch, &awake.bodies);
            let old = self.contacts.binary_search_by_key(&contact.key, |c| c.key);
            if let Ok(old) = old {
                contact.remember(&self.contacts[old], longer);
            }
            contacts.push(contact);
        }
        for round in 0..short_steps {
            let longer = if round == 0 { longer } else { 1.0 };
            self.short_step(&mut awake, &mut contacts, short, longer);
        }

        for &i in &awake.order {
            self.items[i].finish(&awake.bodies[awake.start(i)..]);
        }
        for (mover, body) in self.movers.iter_mut().zip(&mover_bodies) {
            if *body > 0 {
                let body = awake.bodies[*body];
                let turn = (body.turn * mover.pose.turn()).normalize();
                let pose = Pose::new(body.position - mover.middle, turn, mover.middle);
                mover.place(pose.unwrap_or(mover.pose));
            }
        }
        // Contacts of what rests stay, so that it is held when it wakes up.
        let is_resting = |contact: &Contact| match contact.key.1 {
            Whose::Free(id, _) => self
                .find(AssemblyId(id))
                .is_some_and(|i| self.items[i].resting.is_some()),
            _ => false,
        };
        contacts.extend(self.contacts.iter().filter(|c| is_resting(c)).cloned());
        contacts.sort_by_key(|contact| contact.key);
        self.contacts = contacts;
    }

    fn short_step(
        &mut self,
        awake: &mut Awake,
        contacts: &mut [Contact],
        seconds: f32,
        longer: f32,
    ) {
        let springs = [30.0, 60.0].map(|often| Soft::new(often, 8.0, seconds));
        let hold = Soft::new(60.0, 3.0, seconds);
        for &i in &awake.order {
            let (item, start) = (&mut self.items[i], awake.starts[i].unwrap_or(0));
            for (piece, j) in item.pieces.iter().zip(start..) {
                let (body, around) = (&mut awake.bodies[j], &awake.around[j]);
                body.loose = solve::in_world(piece.loose, body.turn);
                let gained = body.velocity + around.gain * seconds - around.current;
                let velocity = around.current + gained / (1.0 + around.drag * seconds);
                let spin = body.spin / (1.0 + (around.drag + SPIN_LOSS) * seconds);
                body.velocity = velocity.clamp_length_max(MAX_SPEED);
                body.spin = spin.clamp_length_max(MAX_SPIN);
            }
            for (parts, joint) in &mut item.joints {
                let pair = parts.map(|part| start + part);
                if let Ok([a, b]) = awake.bodies.get_disjoint_mut(pair) {
                    joint.start(a, b, longer);
                }
            }
        }
        for contact in contacts.iter() {
            contact.start(&mut awake.bodies);
        }
        for correct in [true, false] {
            for &i in &awake.order {
                let start = awake.starts[i].unwrap_or(0);
                for (parts, joint) in &mut self.items[i].joints {
                    let pair = parts.map(|part| start + part);
                    if let Ok([a, b]) = awake.bodies.get_disjoint_mut(pair) {
                        joint.solve(a, b, correct.then_some(hold), seconds);
                    }
                }
            }
            for contact in contacts.iter_mut() {
                // Harder where one of the two can't give way.
                let is_hard = !matches!(contact.key.0, Whose::Free(..));
                let spring = springs[usize::from(is_hard)];
                contact.solve(&mut awake.bodies, correct.then_some(spring), seconds);
            }
            if correct {
                for body in &mut awake.bodies[1..] {
                    body.advance(seconds);
                }
            }
        }
    }

    /// Finds parts that are on the other side of a wall than the rest, such as the arms of
    /// someone who stands too close to it.
    fn find_lost(&mut self, i: usize) {
        let item = &self.items[i];
        let is_torn = |([a, b], joint): &([usize; 2], Hinge)| {
            let [a, b] = joint.ends(&item.pieces[*a].body, &item.pieces[*b].body);
            a.distance_squared(b) > TORN * TORN
        };
        if !item.is_lost && !item.joints.iter().any(is_torn) {
            return;
        }
        let mut behind: Vec<(usize, usize, usize)> = Vec::new();
        for &(joint, [from, to]) in &item.chain {
            let (parts, hinge) = &item.joints[joint];
            let bodies = parts.map(|part| &item.pieces[part].body);
            let end = hinge.ends(bodies[0], bodies[1])[usize::from(parts[0] != from)];
            let [start, goal] = [from, to].map(|part| item.pieces[part].body.position);
            let is_behind = |brush: usize, face: usize| {
                let hull = &self.brushes[brush];
                hull.normals[face].dot(goal) < hull.distances[face]
            };
            let known = behind.iter().filter(|(part, ..)| *part == from);
            let mut new: Vec<_> = known.map(|(_, brush, face)| (to, *brush, *face)).collect();
            let (min, max) = (start.min(goal).min(end), start.max(goal).max(end));
            for brush in self.places.near(min, max).into_iter().take(MAX_NEAR) {
                let hull = &self.brushes[brush];
                let (one, other) = (hull.cut(start, end), hull.cut(end, goal));
                let is_new = !new.iter().any(|(_, other, _)| *other == brush);
                if let Some(face) = one.0.or(other.0)
                    && is_new
                    && new.len() < MAX_NEAR
                    && one.1 + other.1 > THROUGH
                {
                    new.push((to, brush, face));
                }
            }
            behind.extend(
                new.into_iter()
                    .filter(|(_, brush, face)| is_behind(*brush, *face)),
            );
        }
        self.items[i].is_lost = !behind.is_empty();
        self.items[i].behind = behind;
    }

    fn touch_map(
        &mut self,
        i: usize,
        seconds: f32,
        found: &mut dyn FnMut(solve::Key, usize, Touch),
    ) {
        let item = &self.items[i];
        for (number, shape) in item.shapes.iter().enumerate() {
            let margin = MARGIN + (item.pieces[shape.part].speed() + GAIN) * seconds;
            let hull = &shape.world;
            let key = |brush: usize| {
                let free = Whose::Free(item.id.0, number as u32);
                (Whose::Fixed(brush as u32), free)
            };
            let behind = item.behind.iter().filter(|(part, ..)| *part == shape.part);
            for &(_, brush, face) in behind.clone() {
                let wall = &self.brushes[brush];
                let touch = collide::behind(wall.normals[face], wall.distances[face], hull);
                if let Some(touch) = touch {
                    found(key(brush), shape.part, touch);
                }
            }
            let mut near = self.places.near(hull.min - margin, hull.max + margin);
            near.truncate(MAX_NEAR);
            for &brush in &near {
                if behind.clone().any(|(_, other, _)| *other == brush) {
                    continue;
                }
                let wall = &self.brushes[brush];
                let Some(mut touch) = collide::touch(wall, hull, margin, &mut self.scratch) else {
                    continue;
                };
                if near.len() > 1 {
                    // Where another brush covers this one, nothing can touch it. Without
                    // this, things would stumble over the seams of a floor.
                    let normal = touch.normal;
                    let is_covered = |point: &Point| {
                        let out = point.at + normal * (point.apart.abs() / 2.0 + 0.01);
                        near.iter()
                            .any(|b| *b != brush && self.brushes[*b].distance(out) < 0.001)
                    };
                    touch.retain(|point| !is_covered(point));
                }
                if !touch.points().is_empty() {
                    found(key(brush), shape.part, touch);
                }
            }
        }
    }

    fn touch_movers(
        &mut self,
        i: usize,
        seconds: f32,
        found: &mut dyn FnMut(usize, solve::Key, usize, Touch),
    ) {
        let item = &self.items[i];
        let mut counts = vec![0; item.shapes.len()];
        for (m, mover) in self.movers.iter().enumerate() {
            let radius = mover.min.distance(mover.max) / 2.0;
            let speed = mover.velocity.length() + mover.spin.length() * radius + GAIN;
            let least = MARGIN + (item.speed + speed) * seconds;
            let space = (mover.min - least, mover.max + least);
            let passes = item.mover == Some(m) || item.passed.contains(&m);
            if passes || !are_near(space, (item.min, item.max)) {
                continue;
            }
            for (number, shape) in item.shapes.iter().enumerate() {
                let margin = MARGIN + (item.pieces[shape.part].speed() + speed) * seconds;
                let space = (shape.world.min - margin, shape.world.max + margin);
                for (k, hull) in mover.world.iter().enumerate() {
                    if !are_near(space, (hull.min, hull.max)) {
                        continue;
                    }
                    counts[number] += 1;
                    if counts[number] > MAX_NEAR {
                        break;
                    }
                    let touch = collide::touch(hull, &shape.world, margin, &mut self.scratch);
                    if let Some(touch) = touch {
                        let free = Whose::Free(item.id.0, number as u32);
                        let key = (Whose::Mover(m as u32, k as u32), free);
                        found(m, key, shape.part, touch);
                    }
                }
            }
        }
    }

    fn touch_itself(
        &mut self,
        i: usize,
        seconds: f32,
        found: &mut dyn FnMut(solve::Key, [usize; 2], Touch),
    ) {
        let item = &self.items[i];
        for (k, one) in item.shapes.iter().enumerate() {
            for (l, other) in item.shapes.iter().enumerate().skip(k + 1) {
                if item.pieces[one.part].passes >> other.part & 1 == 0 {
                    let pieces = [&item.pieces[one.part], &item.pieces[other.part]];
                    let touch = touch_pair([one, other], pieces, seconds, &mut self.scratch);
                    if let Some(touch) = touch {
                        let free = |n: usize| Whose::Free(item.id.0, n as u32);
                        found((free(k), free(l)), [one.part, other.part], touch);
                    }
                }
            }
        }
    }

    fn touch_other(
        &mut self,
        pair: [usize; 2],
        seconds: f32,
        found: &mut dyn FnMut(solve::Key, [usize; 2], Touch),
    ) {
        let [a, b] = pair.map(|i| &self.items[i]);
        let margin = MARGIN + (a.speed + b.speed + GAIN) * seconds;
        let space = (a.min - margin, a.max + margin);
        if !are_near(space, (b.min, b.max)) {
            return;
        }
        for (k, one) in a.shapes.iter().enumerate() {
            let space = (one.world.min - margin, one.world.max + margin);
            if !are_near(space, (b.min, b.max)) {
                continue;
            }
            for (l, other) in b.shapes.iter().enumerate() {
                let pieces = [&a.pieces[one.part], &b.pieces[other.part]];
                let touch = touch_pair([one, other], pieces, seconds, &mut self.scratch);
                if let Some(touch) = touch {
                    let key = (Whose::Free(a.id.0, k as u32), Whose::Free(b.id.0, l as u32));
                    found(key, [one.part, other.part], touch);
                }
            }
        }
    }

    /// Lets groups of touching assemblies rest that have hardly moved for a while.
    fn rest(&mut self, seconds: f32, around: &dyn Fn(AssemblyId, Vec3) -> Around) {
        let mut groups: Vec<usize> = (0..self.items.len()).collect();
        fn first(groups: &[usize], mut i: usize) -> usize {
            while groups[i] != i {
                i = groups[i];
            }
            i
        }
        for (a, b) in self.touching.drain(..) {
            let (a, b) = (first(&groups, a), first(&groups, b));
            groups[a.max(b)] = a.min(b);
        }
        let mut can_rest = vec![true; self.items.len()];
        for (i, item) in self.items.iter_mut().enumerate() {
            if item.resting.is_none() && !item.is_still(seconds) {
                can_rest[first(&groups, i)] = false;
            }
        }
        for i in 0..self.items.len() {
            let group = first(&groups, i);
            if can_rest[group] && self.items[i].resting.is_none() {
                let number = self.items[group].id.0;
                let item = &mut self.items[i];
                item.resting = Some(number);
                item.rested = item.all_around(around).collect();
                item.speed = 0.0;
                for piece in &mut item.pieces {
                    (piece.body.velocity, piece.body.spin) = (Vec3::ZERO, Vec3::ZERO);
                }
            }
        }
    }
}

/// What a step calculates with.
struct Awake {
    /// Where the bodies of each item begin.
    starts: Vec<Option<usize>>,
    /// Those that are awake.
    order: Vec<usize>,
    /// The first is everything that stands still.
    bodies: Vec<Body>,
    around: Vec<Around>,
}

impl Awake {
    fn add(&mut self, i: usize, item: &Item, around: &dyn Fn(AssemblyId, Vec3) -> Around) {
        self.starts[i] = Some(self.bodies.len());
        self.order.push(i);
        for piece in &item.pieces {
            self.bodies.push(Body {
                loose: solve::in_world(piece.loose, piece.body.turn),
                moved: Vec3::ZERO,
                turned: Vec3::ZERO,
                ..piece.body
            });
            self.around.push(around(item.id, piece.body.position));
        }
    }

    fn start(&self, i: usize) -> usize {
        self.starts[i].unwrap_or(0)
    }
}

fn touch_pair(
    shapes: [&Shape; 2],
    pieces: [&Piece; 2],
    seconds: f32,
    scratch: &mut Scratch,
) -> Option<Touch> {
    let [a, b] = shapes.map(|shape| &shape.world);
    let margin = MARGIN + (pieces[0].speed() + pieces[1].speed()) * seconds;
    let space = (a.min - margin, a.max + margin);
    if !are_near(space, (b.min, b.max)) {
        return None;
    }
    collide::touch(a, b, margin, scratch)
}

impl Piece {
    /// Of its fastest point, at most.
    fn speed(&self) -> f32 {
        self.body.velocity.length() + self.body.spin.length() * self.radius
    }

    fn set(&mut self, moving: &Moving) {
        let turn = moving.place.turn.normalize();
        self.body = Body {
            position: moving.place.position + turn * self.center,
            turn,
            velocity: moving.velocity.clamp_length_max(MAX_SPEED),
            spin: moving.spin.clamp_length_max(MAX_SPIN),
            light: 1.0 / self.mass,
            ..Body::FIXED
        };
        self.rested = (self.body.position, turn);
    }

    fn moving(&self) -> Moving {
        let body = &self.body;
        Moving {
            place: Place {
                position: body.position - body.turn * self.center,
                turn: body.turn,
            },
            velocity: body.velocity,
            spin: body.spin,
        }
    }
}

impl Item {
    /// `None` if a part has no volume.
    fn new(id: AssemblyId, assembly: &Assembly) -> Option<Self> {
        let (mut pieces, mut shapes) = (Vec::new(), Vec::new());
        for (number, part) in assembly.parts.iter().enumerate() {
            let hulls: Option<Vec<Hull>> = part.solids.iter().map(Hull::of_solid).collect();
            let hulls = hulls?;
            let weights: Vec<_> = hulls.iter().map(Hull::weight).collect();
            let volume: f32 = weights.iter().map(|w| w.volume).sum();
            let center = weights.iter().map(|w| w.center * w.volume).sum::<Vec3>() / volume;
            let spread = weights.iter().fold(Mat3::ZERO, |sum, weight| {
                sum + weight.spread + hull::outer(weight.center - center) * weight.volume
            });
            let loose = hull::inertia(spread * (part.mass / volume)).inverse();
            if !loose.is_finite() || !center.is_finite() {
                return None;
            }
            let corners = hulls.iter().flat_map(|hull| &hull.points);
            let radius = corners.map(|p| p.distance(center)).fold(0.0, f32::max);
            shapes.extend(hulls.into_iter().map(|hull| {
                let home = hull.moved(-center);
                Shape {
                    part: number,
                    world: home.clone(),
                    home,
                }
            }));
            pieces.push(Piece {
                center,
                mass: part.mass,
                loose,
                body: Body::FIXED,
                radius,
                passes: 1 << number,
                rested: (Vec3::ZERO, Quat::IDENTITY),
            });
        }
        let joints = assembly.joints.iter().map(|joint| {
            let [a, b] = joint.parts.map(|part| &pieces[part]);
            let hinge = Hinge::new(joint, [a.center, b.center], [a.mass, b.mass]);
            (joint.parts, hinge)
        });
        let mut item = Self {
            id,
            joints: joints.collect(),
            pieces,
            shapes,
            mover: assembly.mover,
            passed: Vec::new(),
            chain: Vec::new(),
            behind: Vec::new(),
            is_lost: false,
            min: Vec3::ZERO,
            max: Vec3::ZERO,
            speed: 0.0,
            still: 0.0,
            slow: 0.0,
            resting: None,
            rested: Vec::new(),
        };
        let moving: Vec<Moving> = assembly.parts.iter().map(|part| part.moving).collect();
        item.set(&moving);
        item.find_chain();
        let mut pass = |[a, b]: [usize; 2]| {
            item.pieces[a].passes |= 1 << b;
            item.pieces[b].passes |= 1 << a;
        };
        for joint in &assembly.joints {
            pass(joint.parts);
        }
        for (i, a) in item.shapes.iter().enumerate() {
            for b in &item.shapes[i + 1..] {
                if collide::overlap(&a.world, &b.world) > 0.0 {
                    pass([a.part, b.part]);
                }
            }
        }
        Some(item)
    }

    fn find_chain(&mut self) {
        let heaviest = (0..self.pieces.len()).max_by(|a, b| {
            let (a, b) = (&self.pieces[*a], &self.pieces[*b]);
            a.mass.total_cmp(&b.mass)
        });
        let mut known = vec![heaviest.unwrap_or(0)];
        let mut next = 0;
        while let Some(&from) = known.get(next) {
            for (i, (parts, _)) in self.joints.iter().enumerate() {
                let to = match parts {
                    [a, b] if *a == from => *b,
                    [a, b] if *b == from => *a,
                    _ => continue,
                };
                if !known.contains(&to) {
                    known.push(to);
                    self.chain.push((i, [from, to]));
                }
            }
            next += 1;
        }
    }

    fn set(&mut self, parts: &[Moving]) {
        for (piece, moving) in self.pieces.iter_mut().zip(parts) {
            piece.set(moving);
        }
        for (_, joint) in &mut self.joints {
            joint.forget();
        }
        (self.still, self.slow) = (0.0, 0.0);
        self.is_lost = true;
        self.refresh();
    }

    /// Fills in what follows from where the parts are.
    fn refresh(&mut self) {
        (self.min, self.max) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        for shape in &mut self.shapes {
            let body = &self.pieces[shape.part].body;
            shape.world.follow(&shape.home, body.turn, body.position);
            self.min = self.min.min(shape.world.min);
            self.max = self.max.max(shape.world.max);
        }
        self.speed = self.pieces.iter().map(Piece::speed).fold(0.0, f32::max);
    }

    fn finish(&mut self, bodies: &[Body]) {
        for (piece, body) in self.pieces.iter_mut().zip(bodies) {
            let all = [body.position, body.velocity, body.spin];
            if all.iter().all(|v| v.is_finite()) && body.turn.is_finite() {
                piece.body = Body {
                    position: body.position.clamp(Vec3::splat(-END), Vec3::splat(END)),
                    velocity: body.velocity.clamp_length_max(MAX_SPEED),
                    spin: body.spin.clamp_length_max(MAX_SPIN),
                    ..*body
                };
            } else {
                // Better still than nowhere.
                (piece.body.velocity, piece.body.spin) = (Vec3::ZERO, Vec3::ZERO);
            }
        }
        self.refresh();
    }

    /// Whether it has hardly moved for a while.
    fn is_still(&mut self, seconds: f32) -> bool {
        self.still += seconds;
        let mass: f32 = self.pieces.iter().map(|piece| piece.mass).sum();
        let speeds = self.pieces.iter().map(|piece| piece.speed() * piece.mass);
        self.slow = match speeds.sum::<f32>() < TIRED_SPEED * mass {
            true => self.slow + seconds,
            false => 0.0,
        };
        let tired = (1.0 + TIRED_SHARE * self.slow).min(MOST_TIRED);
        let least = match self.slow > TIRED_TIME {
            true => TIRED_WEIGHT * mass,
            false => 0.0,
        };
        let mut heavy = self.pieces.iter().filter(|piece| piece.mass >= least);
        let has_moved = heavy.any(|piece| {
            let (position, turn) = piece.rested;
            let way = piece.body.position.distance(position);
            // Half the sine of the angle, which needs no slow functions.
            let angle = (piece.body.turn * turn.inverse()).xyz().length() * 2.0;
            way > REST_WAY * tired || angle > REST_TURN * tired
        });
        if has_moved {
            self.still = 0.0;
            for piece in &mut self.pieces {
                piece.rested = (piece.body.position, piece.body.turn);
            }
        }
        self.still >= REST_TIME
    }
}

impl Rigid for Small {
    fn add(&mut self, assembly: &Assembly) -> Option<AssemblyId> {
        let parts: usize = self.items.iter().map(|item| item.pieces.len()).sum();
        if !assembly.is_possible()
            || self.items.len() >= MAX_ASSEMBLIES
            || parts + assembly.parts.len() > MAX_ALL_PARTS
        {
            return None;
        }
        let id = AssemblyId(self.next);
        let item = Item::new(id, assembly)?;
        self.next = self.next.checked_add(1)?;
        self.items.push(item);
        Some(id)
    }

    fn remove(&mut self, id: AssemblyId) {
        if let Some(i) = self.find(id) {
            self.wake(i);
            self.items.remove(i);
            self.contacts.retain(|contact| {
                let is_gone = |whose| matches!(whose, Whose::Free(other, _) if other == id.0);
                !is_gone(contact.key.0) && !is_gone(contact.key.1)
            });
        }
    }

    fn parts(&self, id: AssemblyId) -> Vec<Moving> {
        let item = self.find(id).map(|i| &self.items[i]);
        let pieces = item.into_iter().flat_map(|item| &item.pieces);
        pieces.map(Piece::moving).collect()
    }

    fn set_parts(&mut self, id: AssemblyId, parts: &[Moving]) {
        let is_possible = parts.iter().all(|part| {
            part.place.is_finite()
                && (part.place.turn.length_squared() - 1.0).abs() < 1e-3
                && part.velocity.is_finite()
                && part.spin.is_finite()
        });
        if let Some(i) = self.find(id)
            && is_possible
            && parts.len() == self.items[i].pieces.len()
        {
            self.wake(i);
            self.items[i].set(parts);
        }
    }

    fn push(&mut self, id: AssemblyId, part: Option<(usize, Vec3)>, velocity: Vec3) {
        let Some(i) = self.find(id).filter(|_| velocity.is_finite()) else {
            return;
        };
        self.wake(i);
        let item = &mut self.items[i];
        match part {
            None => {
                for piece in &mut item.pieces {
                    piece.body.velocity += velocity;
                }
            }
            Some((part, point)) => {
                let Some(piece) = item.pieces.get_mut(part).filter(|_| point.is_finite()) else {
                    return;
                };
                // As much as the point that is hit needs to get this velocity. So a blow
                // far from the middle turns it more, but never faster than the blow.
                let way = velocity.normalize_or_zero();
                let body = &mut piece.body;
                let arm = (point - body.position).clamp_length_max(piece.radius);
                let loose = solve::in_world(piece.loose, body.turn);
                let turning = loose * arm.cross(way);
                let hit = velocity.length() / (body.light + turning.dot(arm.cross(way)));
                body.velocity += way * (hit * body.light);
                body.spin += turning * hit;
            }
        }
        for piece in &mut item.pieces {
            piece.body.velocity = piece.body.velocity.clamp_length_max(MAX_SPEED);
            piece.body.spin = piece.body.spin.clamp_length_max(MAX_SPIN);
        }
        item.speed = item.pieces.iter().map(Piece::speed).fold(0.0, f32::max);
    }

    fn is_resting(&self, id: AssemblyId) -> bool {
        self.find(id)
            .is_some_and(|i| self.items[i].resting.is_some())
    }

    fn squeezed_by(&self, id: AssemblyId) -> Option<usize> {
        let deep = self.contacts.iter().filter_map(|contact| {
            let (Whose::Mover(mover, _), Whose::Free(other, _)) = contact.key else {
                return None;
            };
            let Mover {
                velocity,
                spin,
                pose,
                middle,
                ..
            } = self.movers.get(mover as usize).filter(|_| other == id.0)?;
            let center = pose.apply(*middle);
            let depth = contact.depth(|point| *velocity + spin.cross(point - center));
            Some((mover as usize, depth))
        });
        let (mover, depth) = deep.max_by(|a, b| a.1.total_cmp(&b.1))?;
        (depth > SQUEEZED).then_some(mover)
    }

    fn move_mover(&mut self, mover: usize, to: Pose) {
        if let Some(mover) = self.movers.get_mut(mover) {
            mover.target = Some(to);
        }
    }

    fn pass(&mut self, id: AssemblyId, movers: &[usize]) {
        if let Some(i) = self.find(id) {
            self.items[i].passed = movers.to_vec();
        }
    }

    fn step(&mut self, seconds: f32, around: &dyn Fn(AssemblyId, Vec3) -> Around) {
        let _time = measurements::time("rigid_small");
        if !seconds.is_finite() || seconds <= 0.0 {
            return;
        }
        self.start_movers(seconds);
        self.wake_changed(around);
        if self.items.iter().any(|item| item.resting.is_none()) {
            let looks = self.looks(seconds);
            let short_steps = SHORT_STEPS.div_ceil(looks).max(2);
            for _ in 0..looks {
                self.go_on(seconds / looks as f32, short_steps, around);
            }
            self.rest(seconds, around);
        }
        for mover in &mut self.movers {
            if let Some(to) = mover.target.take() {
                mover.place(to);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use map_api::Mover;
    use rigid_checks::{brush, person, room};

    #[test]
    fn a_map_with_far_too_much_in_one_place_takes_no_longer() {
        let many = || (0..1000).map(|i| -3.0 - i as f32 * 1e-4);
        let blocks = || many().map(|x| brush(Vec3::new(x, -3.0, 0.01), Vec3::new(-x, 3.0, 3.0)));
        let mut map = room();
        map.brushes.extend(blocks());
        map.movers.push(Mover {
            entity: 0,
            brushes: blocks().collect(),
            shadows: Vec::new(),
        });
        let mut small = Small::new(&map);
        // One arm reaches into all of it.
        let beside = person(Vec3::new(3.35, 0.0, 0.1), 0.0, Vec3::X);
        small.add(&beside).unwrap();
        small.step(1.0 / 60.0, &|_, _| Around::default());
        let item = &small.items[0];
        assert!(!item.behind.is_empty());
        assert!(item.behind.len() <= item.pieces.len() * MAX_NEAR);
        let most = item.shapes.len() * (2 * MAX_NEAR + item.shapes.len());
        assert!(!small.contacts.is_empty() && small.contacts.len() <= most);
    }
}
