// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Movement that feels like Half-Life: quick to start and stop on the ground,
//! steerable in the air, sliding along walls and walking up steps.

use glam::Vec3;
use map_api::{Brush, Map, Plane};
use modules::{Module, Provides, RegisterError, Registry};
use physics_api::*;

pub const BACKEND: Backend = Backend {
    name: "classic",
    create: |map| Box::new(Classic::new(map)),
};

pub struct ClassicModule;

impl Module for ClassicModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "physics_classic",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Only("physics")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.provide(BACKEND)
    }
}

/// One Half-Life unit, an inch, in metres. The values below are the original's.
const UNIT: f32 = 0.0254;
const GRAVITY: f32 = 800.0 * UNIT;
const MAX_SPEED: f32 = 320.0 * UNIT;
const DUCKED_SPEED: f32 = 0.333;
const FRICTION: f32 = 4.0;
/// Below this speed friction no longer weakens, so players really stop.
const STOP_SPEED: f32 = 100.0 * UNIT;
const ACCELERATION: f32 = 10.0;
/// Speed that can be gained in any one direction while in the air.
const AIR_SPEED: f32 = 30.0 * UNIT;
const JUMP_HEIGHT: f32 = 45.0 * UNIT;
const STEP_HEIGHT: f32 = 18.0 * UNIT;
/// Steeper slopes than this are walls: the upward part of their normal.
const WALKABLE: f32 = 0.7;
/// How far below the feet the ground may be.
const GROUND_REACH: f32 = 2.0 * UNIT;
/// Moving up faster than this always leaves the ground.
const LEAVE_GROUND_SPEED: f32 = 180.0 * UNIT;
const MAX_VELOCITY: f32 = 2000.0 * UNIT;
/// Movement stops this far from a surface, so rounding never puts a player in it.
const GAP: f32 = 0.001;
/// Rounding, or a spawn exactly on the floor, still counts as outside.
const TOUCHING: f32 = GAP / 2.0;
/// Coming closer to a surface by less than this in one move is only rounding.
/// Without it, players sliding along a turned wall would hang in the air.
const PARALLEL: f32 = 1e-4;
/// Speed away from a surface after touching it: more than rounding can add up to
/// at the edge of the largest map.
const NUDGE: f32 = 0.004;

pub struct Classic {
    solids: Vec<Solid>,
    movers: Vec<Mover>,
}

/// The shapes of one entity, and how far they are from where the map puts them.
struct Mover {
    solids: Vec<Solid>,
    place: Vec3,
}

impl Mover {
    fn sweep(&self, from: Vec3, to: Vec3, half: Vec3, hit: &mut Hit) {
        for solid in &self.solids {
            // As if everything else had moved the other way.
            solid.sweep(from - self.place, to - self.place, half, hit);
        }
    }
}

struct Solid {
    bounds: Bounds,
    planes: Vec<Plane>,
}

/// The first thing in the way of a player's box.
fn sweep(player: &PlayerState, by: Vec3, shapes: impl Fn(Vec3, Vec3, Vec3, &mut Hit)) -> Hit {
    let bounds = player.bounds();
    let half = (bounds.max - bounds.min) / 2.0;
    let from = bounds.min + half;
    let mut hit = Hit {
        fraction: 1.0,
        normal: Vec3::ZERO,
        stuck: false,
    };
    shapes(from, from + by, half, &mut hit);
    if hit.stuck {
        hit.fraction = 0.0;
    }
    hit
}

struct Hit {
    /// How much of the way was free, from 0 to 1.
    fraction: f32,
    normal: Vec3,
    /// The start was already inside something.
    stuck: bool,
}

impl Solid {
    fn new(brush: &Brush) -> Self {
        let (min, max) = brush.bounds();
        let mut planes: Vec<Plane> = brush.faces().iter().map(|f| f.plane).collect();
        // Growing a shape by the size of a box adds faces at its corners and
        // edges. Without these, players would catch on thin air near slopes.
        for axis in Vec3::AXES {
            add_plane(&mut planes, axis, max.dot(axis));
            add_plane(&mut planes, -axis, -min.dot(axis));
        }
        let corners: Vec<Vec3> = brush
            .faces()
            .iter()
            .flat_map(|f| f.corners().iter().copied())
            .collect();
        for face in brush.faces() {
            let next = face.corners().iter().cycle().skip(1);
            for (&a, &b) in face.corners().iter().zip(next) {
                for axis in Vec3::AXES {
                    let normal = (b - a).normalize_or_zero().cross(axis);
                    if normal.length() < 0.01 {
                        continue;
                    }
                    for normal in [normal.normalize(), -normal.normalize()] {
                        let distance = normal.dot(a);
                        if corners.iter().all(|c| normal.dot(*c) <= distance + 1e-3) {
                            add_plane(&mut planes, normal, distance);
                        }
                    }
                }
            }
        }
        Self {
            bounds: Bounds { min, max },
            planes,
        }
    }

    fn from_box(bounds: &Bounds) -> Self {
        let sides = Vec3::AXES.into_iter().flat_map(|axis| {
            [
                Plane {
                    normal: axis,
                    distance: bounds.max.dot(axis),
                },
                Plane {
                    normal: -axis,
                    distance: -bounds.min.dot(axis),
                },
            ]
        });
        Self {
            bounds: *bounds,
            planes: sides.collect(),
        }
    }

    /// Moves a box of the given half size and keeps the nearest hit.
    fn sweep(&self, from: Vec3, to: Vec3, half: Vec3, hit: &mut Hit) {
        let reach = half + GAP;
        if (from.max(to) + reach).cmplt(self.bounds.min).any()
            || (from.min(to) - reach).cmpgt(self.bounds.max).any()
        {
            return;
        }
        let (mut enter, mut leave) = (f32::MIN, 1.0f32);
        let mut normal = Vec3::ZERO;
        let mut starts_outside = false;
        for plane in &self.planes {
            let distance = plane.distance + plane.normal.abs().dot(half);
            let a = plane.normal.dot(from) - distance;
            let b = plane.normal.dot(to) - distance;
            if a > -TOUCHING {
                let parallel = b >= a || (a - b < PARALLEL && b > 0.0);
                if parallel || b >= GAP {
                    return; // Never gets to this face.
                }
                starts_outside = true;
                let t = (a - GAP) / (a - b);
                if t > enter {
                    (enter, normal) = (t, plane.normal);
                }
            } else if b > 0.0 {
                leave = leave.min(a / (a - b));
            }
        }
        if !starts_outside {
            hit.stuck = true;
        } else if enter < leave && enter < hit.fraction {
            hit.fraction = enter.max(0.0);
            hit.normal = normal;
        }
    }
}

fn add_plane(planes: &mut Vec<Plane>, normal: Vec3, distance: f32) {
    if planes.iter().all(|p| p.normal.dot(normal) < 0.9999) {
        planes.push(Plane { normal, distance });
    }
}

impl Classic {
    pub fn new(map: &Map) -> Self {
        let solids = |brushes: &[Brush]| brushes.iter().map(Solid::new).collect();
        let mover = |mover: &map_api::Mover| Mover {
            solids: solids(&mover.brushes),
            place: Vec3::ZERO,
        };
        Self {
            solids: solids(&map.brushes),
            movers: map.movers.iter().map(mover).collect(),
        }
    }

    /// Only the shapes of the map, with the movers that `wanted` picks.
    fn step_among(&self, wanted: impl Fn(usize) -> bool) -> Step<'_> {
        let movers = self.movers.iter().enumerate();
        Step {
            world: &self.solids,
            movers: movers.filter(|(i, _)| wanted(*i)).map(|(_, m)| m).collect(),
            others: Vec::new(),
            seconds: 0.0,
        }
    }

    /// Sweeps a player's box through nothing but one mover.
    fn sweep_mover(&self, mover: usize, player: &PlayerState, by: Vec3) -> Hit {
        sweep(player, by, |from, to, half, hit| {
            self.movers[mover].sweep(from, to, half, hit);
        })
    }

    fn rides(&self, player: &PlayerState, mover: usize) -> bool {
        if !player.on_ground {
            return false;
        }
        let down = Vec3::NEG_Z * GROUND_REACH;
        let hit = self.sweep_mover(mover, player, down);
        if hit.stuck || hit.fraction == 1.0 || hit.normal.z < WALKABLE {
            return false;
        }
        // Unless the mover is sunk into a floor that is higher.
        let rest = self.step_among(|i| i != mover).sweep(player, down);
        rest.stuck || rest.fraction >= hit.fraction
    }

    /// Where a mover on its way by `by` takes a player. `None` if there is no room.
    fn pushed(&self, player: &PlayerState, mover: usize, by: Vec3) -> Option<PlayerState> {
        let inside = |position| {
            let player = PlayerState {
                position,
                ..*player
            };
            self.sweep_mover(mover, &player, Vec3::ZERO).stuck
        };
        let start = player.position;
        // Someone who is already inside must be able to get out.
        if inside(start) || !(inside(start - by) || self.rides(player, mover)) {
            return Some(*player);
        }
        let hit = self.step_among(|i| i != mover).sweep(player, by);
        let position = start + by * hit.fraction;
        // The mover is not there yet, so this looks where it was.
        (!inside(position - by)).then_some(PlayerState {
            position,
            ..*player
        })
    }
}

/// One player's step: the world, and the others who are in the way.
struct Step<'a> {
    world: &'a [Solid],
    movers: Vec<&'a Mover>,
    others: Vec<Solid>,
    seconds: f32,
}

impl Step<'_> {
    /// Sweeps the player's box by `by`.
    fn sweep(&self, player: &PlayerState, by: Vec3) -> Hit {
        sweep(player, by, |from, to, half, hit| {
            for solid in self.world.iter().chain(&self.others) {
                solid.sweep(from, to, half, hit);
            }
            for mover in &self.movers {
                mover.sweep(from, to, half, hit);
            }
        })
    }

    fn fits(&self, player: &PlayerState) -> bool {
        !self.sweep(player, Vec3::ZERO).stuck
    }

    fn find_ground(&self, player: &mut PlayerState) {
        player.on_ground = false;
        if player.velocity.z > LEAVE_GROUND_SPEED {
            return;
        }
        let down = Vec3::NEG_Z * GROUND_REACH;
        let hit = self.sweep(player, down);
        if !hit.stuck && hit.fraction < 1.0 && hit.normal.z >= WALKABLE {
            player.on_ground = true;
            player.position += down * hit.fraction;
        }
    }

    fn duck(&self, player: &mut PlayerState, wanted: bool) {
        if wanted == player.ducked {
            return;
        }
        let mut changed = *player;
        changed.ducked = wanted;
        // In the air the legs are pulled up instead of the head going down,
        // which lets players jump onto higher ledges.
        if !player.on_ground {
            let shift = (STANDING_HEIGHT - DUCKED_HEIGHT) / 2.0;
            changed.position.z += if wanted { shift } else { -shift };
        }
        if wanted || self.fits(&changed) {
            *player = changed;
        }
    }

    fn friction(&self, player: &mut PlayerState) {
        let speed = player.velocity.length();
        if speed > 0.0 {
            let drop = speed.max(STOP_SPEED) * FRICTION * self.seconds;
            player.velocity *= (speed - drop).max(0.0) / speed;
        }
    }

    /// Moves along surfaces instead of stopping at them.
    fn slide(&self, player: &mut PlayerState) {
        let mut left = self.seconds;
        let mut surfaces: Vec<Vec3> = Vec::new();
        for _ in 0..4 {
            if player.velocity.length_squared() < 1e-8 {
                return;
            }
            let by = player.velocity * left;
            let hit = self.sweep(player, by);
            if hit.stuck {
                player.velocity = Vec3::ZERO;
                return;
            }
            player.position += by * hit.fraction;
            if hit.fraction == 1.0 {
                return;
            }
            left *= 1.0 - hit.fraction;
            surfaces.push(hit.normal);
            player.velocity = redirect(player.velocity, &surfaces);
        }
    }

    fn walk(&self, player: &mut PlayerState) {
        let start = *player;
        self.slide(player);
        let low = *player;

        // Try the same again from one step higher, then settle down.
        let mut high = start;
        let up = Vec3::Z * STEP_HEIGHT;
        high.position += up * self.sweep(&high, up).fraction;
        self.slide(&mut high);
        let hit = self.sweep(&high, -up);
        high.position -= up * hit.fraction;
        let landed = !hit.stuck && (hit.fraction == 1.0 || hit.normal.z >= WALKABLE);

        let distance = |p: &PlayerState| (p.position - start.position).truncate().length_squared();
        if landed && distance(&high) > distance(&low) {
            high.velocity.z = low.velocity.z;
            *player = high;
        }
    }
}

/// The part of a velocity that runs along every surface touched so far.
fn redirect(velocity: Vec3, surfaces: &[Vec3]) -> Vec3 {
    let along = |v: Vec3, normal: Vec3| v - normal * (v.dot(normal) - NUDGE);
    let is_free = |v: Vec3| surfaces.iter().all(|n| v.dot(*n) >= -2.0 * NUDGE);
    for &normal in surfaces {
        let v = along(velocity, normal);
        if is_free(v) {
            return v;
        }
    }
    // In a crease between two surfaces, only the crease's own direction is left.
    for (i, a) in surfaces.iter().enumerate() {
        for b in &surfaces[i + 1..] {
            let crease = a.cross(*b).normalize_or_zero();
            let v = crease * crease.dot(velocity);
            if is_free(v) {
                return v;
            }
        }
    }
    Vec3::ZERO
}

fn accelerate(velocity: &mut Vec3, direction: Vec3, wanted: f32, limit: f32, seconds: f32) {
    let missing = wanted.min(limit) - velocity.dot(direction);
    if missing > 0.0 {
        *velocity += direction * missing.min(ACCELERATION * wanted * seconds);
    }
}

impl Physics for Classic {
    fn move_player(
        &self,
        player: &mut PlayerState,
        command: &Command,
        others: &[Bounds],
        seconds: f32,
    ) {
        let here = player.bounds();
        let step = Step {
            // Players who already overlap must be able to walk apart.
            others: others
                .iter()
                .filter(|o| !o.overlaps(&here))
                .map(Solid::from_box)
                .collect(),
            seconds,
            ..self.step_among(|_| true)
        };
        step.find_ground(player);
        step.duck(player, command.duck);

        if command.jump && !player.jump_held && player.on_ground {
            player.velocity.z = (2.0 * GRAVITY * JUMP_HEIGHT).sqrt();
            player.on_ground = false;
        }
        player.jump_held = command.jump;

        let (sin, cos) = command.yaw.sin_cos();
        let forward = Vec3::new(cos, sin, 0.0) * f32::from(command.forward);
        let right = Vec3::new(sin, -cos, 0.0) * f32::from(command.side);
        let wish = (forward + right) / 127.0;
        let direction = wish.normalize_or_zero();
        let mut speed = wish.length().min(1.0) * MAX_SPEED;
        if player.ducked {
            speed *= DUCKED_SPEED;
        }

        if player.on_ground {
            player.velocity.z = 0.0;
            step.friction(player);
            accelerate(&mut player.velocity, direction, speed, speed, seconds);
            step.walk(player);
        } else {
            accelerate(&mut player.velocity, direction, speed, AIR_SPEED, seconds);
            // Half before and half after moving gives the same jump height at
            // every step length.
            player.velocity.z -= GRAVITY * seconds / 2.0;
            step.slide(player);
            player.velocity.z -= GRAVITY * seconds / 2.0;
        }
        player.velocity = player.velocity.clamp_length_max(MAX_VELOCITY);
        step.find_ground(player);
        if player.on_ground {
            player.velocity.z = 0.0;
        }
    }

    fn move_mover(&mut self, mover: usize, to: Vec3, players: &mut [&mut PlayerState]) -> bool {
        let Some(by) = self.movers.get(mover).map(|m| to - m.place) else {
            return true;
        };
        let pushed = players.iter().map(|p| self.pushed(p, mover, by));
        let Some(pushed) = pushed.collect::<Option<Vec<_>>>() else {
            return false;
        };
        for (player, pushed) in players.iter_mut().zip(pushed) {
            **player = pushed;
        }
        self.movers[mover].place = to;
        true
    }

    fn place_mover(&mut self, mover: usize, to: Vec3) {
        if let Some(mover) = self.movers.get_mut(mover) {
            mover.place = to;
        }
    }

    fn ridden(&self, player: &PlayerState) -> Option<usize> {
        (0..self.movers.len()).find(|mover| self.rides(player, *mover))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: f32 = 1.0 / 60.0;
    const RUN: Command = Command {
        forward: 127,
        side: 0,
        yaw: 0.0,
        pitch: 0.0,
        jump: false,
        duck: false,
    };

    /// A floor from -10 to 10 with walls, and whatever the test adds.
    fn world(extra: &str) -> Classic {
        let text = format!(
            "isotope-map 1
            spawn at 0 0 0
            box min -10 -10 -1 max 10 10 0 texture a
            box min -10 -10 5 max 10 10 6 texture a
            box min 9 -10 0 max 10 10 5 texture a
            box min -10 -10 0 max -9 10 5 texture a
            box min -9 9 0 max 9 10 5 texture a
            box min -9 -10 0 max 9 -9 5 texture a
            {extra}"
        );
        Classic::new(&map_text::parse(text.as_bytes()).unwrap())
    }

    fn walk(world: &Classic, from: Vec3, command: Command, ticks: u32) -> PlayerState {
        let mut player = PlayerState::at(from);
        for _ in 0..ticks {
            world.move_player(&mut player, &command, &[], TICK);
        }
        player
    }

    #[test]
    fn running_reaches_full_speed_and_stops_without_input() {
        let world = world("");
        let mut player = walk(&world, Vec3::new(-8.0, 0.0, 0.0), RUN, 60);
        assert!((player.velocity.x - MAX_SPEED).abs() < 0.01);
        assert!(player.on_ground);
        for _ in 0..60 {
            world.move_player(&mut player, &Command::default(), &[], TICK);
        }
        assert_eq!(player.velocity, Vec3::ZERO);
    }

    #[test]
    fn diagonal_running_is_not_faster() {
        let command = Command { side: 127, ..RUN };
        let player = walk(&world(""), Vec3::new(-8.0, 5.0, 0.0), command, 60);
        assert!((player.velocity.length() - MAX_SPEED).abs() < 0.01);
    }

    #[test]
    fn walls_stop_and_deflect() {
        let straight = walk(&world(""), Vec3::ZERO, RUN, 200);
        let wall = 9.0 - PLAYER_WIDTH / 2.0;
        assert!((straight.position.x - wall).abs() < 0.01);
        let command = Command { yaw: 0.5, ..RUN };
        let slanted = walk(&world(""), Vec3::new(8.0, 0.0, 0.0), command, 60);
        assert!((slanted.position.x - wall).abs() < 0.01);
        assert!(slanted.position.y > 2.0, "slides along the wall");
    }

    #[test]
    fn falling_along_a_turned_wall_never_stops() {
        for degrees in 1..90 {
            let world = world(&format!(
                "box min -2 -2 0 max 2 2 5 texture a turn {degrees}"
            ));
            for i in 0..20 {
                let yaw = i as f32 * 0.3;
                let from = Vec3::new(-4.0 * yaw.cos(), -4.0 * yaw.sin(), 2.0);
                let mut player = PlayerState::at(from);
                player.velocity = -from * 2.0;
                let command = Command { yaw, ..RUN };
                for _ in 0..60 {
                    world.move_player(&mut player, &command, &[], TICK);
                }
                assert!(player.on_ground, "turned {degrees}: {player:?}");
            }
        }
    }

    #[test]
    fn steps_are_climbed_up_to_half_life_height() {
        for (height, climbs) in [(0.45, true), (0.47, false)] {
            let world = world(&format!("box min 2 -9 0 max 6 9 {height} texture a"));
            let player = walk(&world, Vec3::ZERO, RUN, 50);
            assert_eq!(player.position.z > 0.4, climbs, "{height}");
            assert_eq!(player.position.x > 2.0, climbs, "{height}");
        }
    }

    #[test]
    fn stairs_and_ramps_lead_up() {
        let stairs: String = (0..6)
            .map(|i| {
                let (x, z) = (2.0 + 0.4 * i as f32, 0.3 * (i + 1) as f32);
                format!("box min {x} -9 0 max 6 9 {z} texture a\n")
            })
            .collect();
        for shape in [
            stairs.as_str(),
            "wedge min 1 -9 0 max 4 9 1.8 texture a rises +x\nbox min 4 -9 0 max 6 9 1.8 texture a",
        ] {
            let player = walk(&world(shape), Vec3::ZERO, RUN, 48);
            assert!((player.position.z - 1.8).abs() < 0.01, "{player:?}");
            assert!(player.on_ground);
        }
    }

    #[test]
    fn steep_slopes_cannot_be_climbed() {
        let world = world("wedge min 2 -9 0 max 4 9 4 texture a rises +x");
        let player = walk(&world, Vec3::ZERO, RUN, 200);
        assert!(player.position.z < 0.6, "{player:?}");
    }

    #[test]
    fn a_jump_reaches_half_life_height_and_needs_a_new_press() {
        let world = world("");
        let mut player = walk(&world, Vec3::ZERO, Command::default(), 1);
        let jump = Command {
            jump: true,
            ..Default::default()
        };
        let (mut top, mut landings) = (0.0f32, 0);
        for _ in 0..120 {
            let was = player.on_ground;
            world.move_player(&mut player, &jump, &[], TICK);
            top = top.max(player.position.z);
            landings += u32::from(player.on_ground && !was);
        }
        assert!((top - JUMP_HEIGHT).abs() < 0.02, "{top}");
        assert_eq!(landings, 1);
    }

    #[test]
    fn ducking_fits_under_a_beam_and_standing_up_waits_for_room() {
        let world = world("box min 2 -9 1.2 max 4 9 2 texture a");
        assert!(walk(&world, Vec3::ZERO, RUN, 60).position.x < 2.0);
        let duck = Command { duck: true, ..RUN };
        let mut player = walk(&world, Vec3::new(1.0, 0.0, 0.0), duck, 45);
        assert!(player.position.x > 2.0 && player.position.x < 4.0);
        world.move_player(&mut player, &Command::default(), &[], TICK);
        assert!(player.ducked, "no room to stand");
        for _ in 0..90 {
            world.move_player(&mut player, &RUN, &[], TICK);
        }
        assert!(!player.ducked && player.position.x > 4.0);
    }

    #[test]
    fn players_block_each_other_but_never_get_stuck() {
        let world = world("");
        let other = PlayerState::at(Vec3::new(2.0, 0.0, 0.0)).bounds();
        let mut player = PlayerState::at(Vec3::ZERO);
        for _ in 0..60 {
            world.move_player(&mut player, &RUN, &[other], TICK);
        }
        assert!((player.position.x - (2.0 - PLAYER_WIDTH)).abs() < 0.01);
        player.position.x = 1.8;
        for _ in 0..60 {
            world.move_player(&mut player, &RUN, &[other], TICK);
        }
        assert!(player.position.x > 3.0, "walks out of an overlap");
    }

    const LIFT: &str = "entity lift name lift
        box min -1 -1 0 max 1 1 0.2 texture a entity lift";

    /// Stands on the lift, and moves it a step at a time until something is in
    /// the way.
    fn ride(world: &mut Classic, player: &mut PlayerState, step: Vec3, steps: u32) -> u32 {
        let mut place = world.movers[0].place;
        for i in 0..steps {
            place += step;
            if !world.move_mover(0, place, &mut [player]) {
                return i;
            }
            world.move_player(player, &Command::default(), &[], TICK);
        }
        steps
    }

    #[test]
    fn a_lift_carries_whoever_stands_on_it() {
        let mut world = world(LIFT);
        let mut player = walk(&world, Vec3::new(0.5, 0.0, 0.3), Command::default(), 30);
        assert_eq!(world.ridden(&player), Some(0));
        let floor = player.position.z;
        for (step, x, z) in [
            (Vec3::Z * 0.04, 0.5, 1.6),
            (Vec3::X * 0.05, 2.5, 1.6),
            (Vec3::Z * -0.04, 2.5, 0.0),
        ] {
            assert_eq!(ride(&mut world, &mut player, step, 40), 40);
            let expected = Vec3::new(x, 0.0, floor + z);
            assert!(player.position.distance(expected) < 0.01, "{player:?}");
            assert!(player.on_ground);
        }
        // Walking works as on any floor, and leads off the lift.
        for _ in 0..30 {
            world.move_player(&mut player, &RUN, &[], TICK);
        }
        assert!(player.position.x > 4.0 && player.position.z < 0.01);
        assert_eq!(world.ridden(&player), None);
        // Others are left alone.
        let start = player;
        assert!(world.move_mover(0, Vec3::Z, &mut [&mut player]));
        assert_eq!(player, start);
    }

    #[test]
    fn a_mover_pushes_players_until_they_have_no_room() {
        // The door comes from the left, and the wall is at 9.
        let door = "entity door name door
            box min -1 -1 0 max 0 1 3 texture a entity door";
        let mut door = world(door);
        let mut player = walk(&door, Vec3::new(2.0, 0.0, 0.0), Command::default(), 1);
        let steps = ride(&mut door, &mut player, Vec3::X * 0.05, 1000);
        assert!((player.position.x - (9.0 - PLAYER_WIDTH / 2.0)).abs() < 0.01);
        let free = 9.0 - PLAYER_WIDTH;
        assert_eq!(steps, (free / 0.05) as u32);
        assert!((door.movers[0].place.x - free).abs() < 0.06);

        // Up to the ceiling at 5, and down again on someone who stands below.
        let mut lift = world(LIFT);
        let mut player = walk(&lift, Vec3::new(0.0, 0.0, 0.3), Command::default(), 30);
        ride(&mut lift, &mut player, Vec3::Z * 0.05, 1000);
        let top = lift.movers[0].place.z;
        assert!(
            (4.7 - STANDING_HEIGHT..4.8 - STANDING_HEIGHT).contains(&top),
            "{top}"
        );
        assert!(player.position.z + STANDING_HEIGHT < 5.0);
        let mut below = walk(&lift, Vec3::new(0.0, 0.0, 0.0), Command::default(), 1);
        let steps = ride(&mut lift, &mut below, Vec3::Z * -0.05, 1000);
        assert!((18..30).contains(&steps), "{steps}");
        assert!(below.position.z.abs() < 0.01);
        // One who is in the way stops it for everyone.
        let (before, mut above) = (player, player);
        let down = lift.movers[0].place - Vec3::Z * 0.05;
        assert!(!lift.move_mover(0, down, &mut [&mut above, &mut below]));
        assert_eq!(above, before);
    }

    #[test]
    fn someone_inside_a_mover_does_not_stop_it_and_can_be_freed() {
        let mut world = world(LIFT);
        let mut player = PlayerState::at(Vec3::new(0.0, 0.0, 0.1));
        assert_eq!(ride(&mut world, &mut player, Vec3::Z * 0.05, 20), 20);
        assert!(player.position.z < 0.2);
        world.place_mover(0, Vec3::X * 5.0);
        for _ in 0..30 {
            world.move_player(&mut player, &Command::default(), &[], TICK);
        }
        assert!(player.on_ground);
        // Numbers of movers can come from a server.
        assert!(world.move_mover(7, Vec3::X, &mut [&mut player]));
        world.place_mover(7, Vec3::X);
    }

    /// Random input for minutes in a cluttered room, always inside and never stuck.
    #[test]
    fn nobody_leaves_the_room_and_every_run_is_the_same() {
        assert_eq!(wander(), wander());
    }

    fn wander() -> Vec<PlayerState> {
        let mut ends = Vec::new();
        let world = world(
            "wedge min 1 -3 0 max 4 0 1.5 texture a rises +x
            box min 4 -3 0 max 6 0 1.5 texture a turn 20
            wedge min -6 -6 0 max -3 -2 3 texture a rises -y turn 35
            box min -5 3 0 max -4 4 5 texture a turn 45
            box min -4.2 3.4 1 max 2 4 1.4 texture a",
        );
        let mut random = 7u64;
        for run in 0..20 {
            let mut player = PlayerState::at(Vec3::new(0.0, run as f32 * 0.1, 0.0));
            let mut command = RUN;
            for tick in 0..3000 {
                if tick % 20 == 0 {
                    random = random
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    command = Command {
                        forward: (random >> 40) as i8,
                        side: (random >> 48) as i8,
                        yaw: (random >> 56) as f32 / 40.0,
                        pitch: 0.0,
                        jump: random >> 33 & 1 == 1,
                        duck: random >> 34 & 3 == 0,
                    };
                }
                world.move_player(&mut player, &command, &[], TICK);
                let p = player.position;
                assert!(p.x.abs() < 9.0 && p.y.abs() < 9.0, "{p}");
                assert!(p.z > -0.01 && p.z < 5.0, "{p}");
                let step = world.step_among(|_| true);
                assert!(step.fits(&player), "stuck at {p} in run {run}");
            }
            ends.push(player);
        }
        ends
    }
}
