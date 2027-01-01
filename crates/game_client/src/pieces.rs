// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The pieces of what broke. They are only for show: every client calculates its
//! own, they fall through players, and the server knows nothing of them.

use crate::movers::Break;
use crate::session::Session;
use glam::{Mat4, Quat, Vec3};
use map_api::{Brush, Force, Map};
use physics_api::{Bounds, Contact, Physics, Pose, WaterHere};
use std::collections::VecDeque;
use std::f32::consts::TAU;
use std::time::Duration;

/// When there are more, the oldest disappear.
pub const MAX_PIECES: usize = 256;
/// From one shape of the map.
const PER_SHAPE: (f32, f32) = (6.0, 36.0);
/// For each square metre of a shape's largest side.
const PER_AREA: f32 = 12.0;
/// In metres. Smaller or larger ones look like nothing that broke.
const SIZE: (f32, f32) = (0.04, 0.6);

const GRAVITY: f32 = 20.0;
/// Longer steps are split, or pieces would slide where they should come to rest.
const MAX_STEP: f32 = 1.0 / 60.0;
/// What happens in a longer pause of the program is left out.
const MAX_PAUSE: f32 = 0.25;
/// Pieces rest on slopes up to 45 degrees, as players do.
const LEVEL: f32 = 0.7;
/// In metres a second. Slower ones that touch a floor come to rest.
const REST_SPEED: f32 = 0.5;
/// The part of the speed along a surface that is left after touching it.
const FLOOR_GRIP: f32 = 0.6;
const WALL_GRIP: f32 = 0.9;
/// In metres. A lift that rose into a piece by less than this takes it along.
const LIFTED: f32 = 0.15;
/// How fast a piece lies down flat on the floor.
const LIE_DOWN: f32 = 14.0;

/// How long a piece stays, in seconds, at least and at most.
const STAYS: (f32, f32) = (4.0, 6.0);
/// How long it takes to shrink to nothing. Renderers can't fade a single draw.
const SHRINKS: f32 = 0.8;

/// How fast water slows down pieces, for each second and each metre a second.
const WATER_GRIP: f32 = 4.0;
/// How fast wood rises in water, and what is heavier sinks.
const RISE: f32 = 1.2;
const SINK: f32 = 1.5;

/// What breaks, which decides the shape and the sound of its pieces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Wood,
    Glass,
    Metal,
    Stone,
}

impl Kind {
    pub const ALL: [Self; 4] = [Self::Wood, Self::Glass, Self::Metal, Self::Stone];

    /// As maps and materials call it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Wood => "wood",
            Self::Glass => "glass",
            Self::Metal => "metal",
            Self::Stone => "stone",
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// How thick a piece is, compared to its size.
    pub(crate) fn thickness(self) -> f32 {
        match self {
            Self::Wood => 0.1,
            Self::Glass => 0.0,
            Self::Metal => 0.04,
            Self::Stone => 0.5,
        }
    }

    /// The part of the speed that a floor or a wall throws back.
    fn bounce(self) -> f32 {
        match self {
            Self::Wood => 0.35,
            Self::Glass => 0.2,
            Self::Metal => 0.4,
            Self::Stone => 0.25,
        }
    }
}

/// What pieces are painted with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Paint {
    /// A position in `Map::textures`.
    Texture(usize),
    /// As a model, a position in `Map::models`.
    Model(usize),
}

/// Something that breaks into pieces: a shape of the map, or a model.
struct Whole<'a> {
    paint: Paint,
    bounds: (Vec3, Vec3),
    /// `None` for a model that is not solid. Its pieces come from the box around it.
    brush: Option<&'a Brush>,
}

pub struct Piece {
    kind: Kind,
    /// Chooses one of the shapes of its kind.
    variant: u32,
    paint: Paint,
    size: f32,
    /// Its middle.
    position: Vec3,
    velocity: Vec3,
    rotation: Quat,
    /// An axis, as long as the angle it turns in a second.
    spin: Vec3,
    /// The way up from the last floor that it touched.
    floor: Option<Vec3>,
    rest: Option<Rest>,
    /// How many seconds it is still there, with the time in which it shrinks.
    left: f32,
}

struct Rest {
    /// The mover that it lies on, and where that was.
    on: Option<(usize, Pose)>,
}

impl Piece {
    pub fn position(&self) -> Vec3 {
        self.position
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn is_at_rest(&self) -> bool {
        self.rest.is_some()
    }

    pub(crate) fn variant(&self) -> usize {
        self.variant as usize
    }

    pub(crate) fn paint(&self) -> Paint {
        self.paint
    }

    /// How far any part of it can be from its middle.
    pub(crate) fn reach(&self) -> f32 {
        self.size * 1.5
    }

    fn half_thickness(&self) -> f32 {
        // Even glass needs some to be in front of a surface.
        (self.size * self.kind.thickness() / 2.0).max(0.004)
    }

    pub(crate) fn transform(&self) -> Mat4 {
        let share = (self.left / SHRINKS).clamp(0.0, 1.0);
        // It shrinks towards the floor.
        let down = self.floor.unwrap_or_default() * self.half_thickness() * (1.0 - share);
        let scale = Vec3::splat(self.size * share);
        Mat4::from_scale_rotation_translation(scale, self.rotation, self.position - down)
    }

    fn advance(&mut self, physics: &dyn Physics, movers: &[Pose], seconds: f32) {
        self.left -= seconds;
        // Wind can begin at any time.
        if self.rest.is_some() && self.force(physics).moves(GRAVITY) {
            self.rest = None;
        }
        if let Some(Rest { on }) = &mut self.rest {
            if let Some((mover, before)) = on {
                let pose = movers.get(*mover).copied().unwrap_or_default();
                if pose.is_gone() {
                    self.rest = None;
                } else {
                    let before = std::mem::replace(before, pose);
                    self.position = before.carry(pose, self.position);
                    let turn = pose.turn() * before.turn().inverse();
                    self.rotation = turn * self.rotation;
                    self.floor = self.floor.map(|floor| turn * floor);
                }
            }
        } else {
            self.fly(physics, movers, seconds);
        }
        let turn = Quat::from_scaled_axis(self.spin * seconds);
        self.rotation = (turn * self.rotation).normalize();
        if let Some(floor) = self.floor {
            let up = self.rotation * Vec3::Z;
            let flat = Quat::from_rotation_arc(up, floor * up.dot(floor).signum());
            let share = 1.0 - (-LIE_DOWN * seconds).exp();
            self.rotation = (Quat::IDENTITY.slerp(flat, share) * self.rotation).normalize();
        }
    }

    fn force(&self, physics: &dyn Physics) -> Force {
        let half = Vec3::splat(self.half_thickness());
        let space = Bounds {
            min: self.position - half,
            max: self.position + half,
        };
        physics.force(&space, None)
    }

    fn fly(&mut self, physics: &dyn Physics, movers: &[Pose], seconds: f32) {
        let half = Vec3::splat(self.half_thickness());
        let force = self.force(physics);
        self.velocity = force.thrown(self.velocity);
        if let Some(water) = physics.water(self.position) {
            let WaterHere {
                depth,
                drag,
                current,
            } = water;
            let wanted = match self.kind {
                // Just enough to get to the surface and stay there.
                Kind::Wood => RISE.min(depth / seconds),
                _ => -SINK / drag,
            };
            let share = 1.0 - (-WATER_GRIP * drag * seconds).exp();
            let wanted = current + Vec3::Z * wanted;
            self.velocity += (wanted - self.velocity) * share;
            self.spin *= 1.0 - share;
        } else {
            self.velocity += (force.push - Vec3::Z * GRAVITY * force.gravity) * seconds;
        }
        let mut left = seconds;
        for _ in 0..3 {
            let by = self.velocity * left;
            let Some(mut contact) = physics.sweep(self.position, by, half) else {
                self.position += by;
                return;
            };
            if contact.normal == Vec3::ZERO {
                let up = Vec3::Z * LIFTED;
                let floor = physics.sweep(self.position + up, -up, half);
                let Some(floor) = floor.filter(|floor| floor.normal.z >= LEVEL) else {
                    // Something closed on it, so it can't be seen for long.
                    self.left = self.left.min(SHRINKS);
                    self.velocity = Vec3::ZERO;
                    return;
                };
                self.position += up * (1.0 - floor.share);
                contact = Contact {
                    share: 0.0,
                    ..floor
                };
            }
            let normal = contact.normal;
            self.position += by * contact.share;
            left *= 1.0 - contact.share;
            // Not away from it, as when a lift is faster than the piece.
            let into = normal * self.velocity.dot(normal).min(0.0);
            let along = self.velocity - into;
            let is_level = normal.z >= LEVEL;
            let grip = if is_level { FLOOR_GRIP } else { WALL_GRIP };
            self.velocity = along * grip - into * self.kind.bounce();
            if is_level {
                self.floor = Some(normal);
                self.spin = normal * self.spin.dot(normal) * 0.5;
                let drift = force.drift();
                if drift != Vec3::ZERO {
                    self.velocity = drift;
                } else if self.velocity.length() < REST_SPEED {
                    self.velocity = Vec3::ZERO;
                    self.spin = Vec3::ZERO;
                    let on = contact.mover;
                    let on = on.map(|on| (on, movers.get(on).copied().unwrap_or_default()));
                    self.rest = Some(Rest { on });
                    return;
                }
            }
        }
    }
}

/// All pieces there are, oldest first.
#[derive(Default)]
pub struct Pieces {
    list: VecDeque<Piece>,
    last: Option<Duration>,
}

impl Pieces {
    /// Breaks what has broken since the last call, and moves everything to this
    /// moment. Returns what broke, and where. `made_of` is as `Scene::made_of`.
    pub fn follow<'a>(
        &mut self,
        session: &mut Session,
        now: Duration,
        made_of: impl Fn(usize) -> Option<&'a str>,
    ) -> Vec<(Kind, Vec3)> {
        let passed = now.saturating_sub(self.last.replace(now).unwrap_or(now));
        let breaks = session.take_breaks();
        let mut news = Vec::new();
        if let Some((map, _)) = session.map() {
            for broken in &breaks {
                news.extend(self.shatter(map, broken, &made_of));
            }
        }
        if let Some(physics) = session.physics() {
            self.advance(physics, &session.movers(now), passed);
        }
        news
    }

    pub fn iter(&self) -> impl Iterator<Item = &Piece> {
        self.list.iter()
    }

    /// Returns the kind of its first shape, and its middle.
    fn shatter<'a>(
        &mut self,
        map: &Map,
        broken: &Break,
        made_of: impl Fn(usize) -> Option<&'a str>,
    ) -> Option<(Kind, Vec3)> {
        let mover = map.movers.get(broken.mover)?;
        let wanted = wanted_kind(map, mover.entity);
        let mut dice = Dice::new(broken.mover);
        let mut first = None;
        // More shapes than this would only replace each other's pieces.
        let most = MAX_PIECES / PER_SHAPE.0 as usize;
        let wholes = wholes(map, broken.mover);
        let every = wholes.len().div_ceil(most).max(1);
        for whole in wholes.iter().step_by(every) {
            let own = || match whole.paint {
                Paint::Texture(texture) => Kind::named(made_of(texture)?),
                Paint::Model(_) => None,
            };
            // Most of what says nothing about itself is a wall.
            let kind = wanted.or_else(own).unwrap_or(Kind::Stone);
            first.get_or_insert(kind);
            self.break_whole(whole, kind, broken.pose, &mut dice);
        }
        let excess = self.list.len().saturating_sub(MAX_PIECES);
        self.list.drain(..excess);
        let (min, max) = map.mover_bounds(broken.mover)?;
        Some((first?, broken.pose.apply((min + max) / 2.0)))
    }

    fn break_whole(&mut self, whole: &Whole, kind: Kind, pose: Pose, dice: &mut Dice) {
        let (min, max) = whole.bounds;
        let middle = (min + max) / 2.0;
        let [x, y, z] = (max - min).to_array();
        let area = (x * y).max(y * z).max(z * x);
        let count = (area * PER_AREA).clamp(PER_SHAPE.0, PER_SHAPE.1).round();
        let size = (area / count).sqrt();
        for _ in 0..count as usize {
            let mut piece = Piece {
                kind,
                variant: dice.roll(),
                paint: whole.paint,
                size: (size * dice.between(0.8, 1.4)).clamp(SIZE.0, SIZE.1),
                position: middle,
                velocity: Vec3::ZERO,
                rotation: pose.turn() * Quat::from_scaled_axis(dice.within(TAU / 2.0)),
                spin: dice.within(9.0),
                floor: None,
                rest: None,
                left: dice.between(STAYS.0, STAYS.1) + SHRINKS,
            };
            // Clear of the floor and the walls around it, and not in a corner that
            // a turned shape does not have.
            let half = ((max - min) / 2.0 - piece.half_thickness() - 0.01).max(Vec3::ZERO);
            for _ in 0..8 {
                let at = middle + dice.within(1.0) * half;
                if whole.brush.is_none_or(|brush| brush.contains(at)) {
                    piece.position = at;
                    break;
                }
            }
            let away = (piece.position - middle) * 2.0;
            piece.velocity =
                pose.turn() * away + dice.within(1.0) + Vec3::Z * dice.between(0.5, 2.5);
            piece.position = pose.apply(piece.position);
            self.list.push_back(piece);
        }
    }

    /// `movers` says where they are.
    fn advance(&mut self, physics: &dyn Physics, movers: &[Pose], passed: Duration) {
        let seconds = passed.as_secs_f32().min(MAX_PAUSE);
        let steps = (seconds / MAX_STEP).ceil();
        for piece in &mut self.list {
            for _ in 0..steps as u32 {
                piece.advance(physics, movers, seconds / steps);
            }
        }
        self.list.retain(|piece| piece.left > 0.0);
    }
}

/// Everything of a mover that can be seen. A model without its file can not.
fn wholes(map: &Map, mover: usize) -> Vec<Whole<'_>> {
    let shapes = map.movers.get(mover).into_iter().flat_map(|m| &m.brushes);
    let shapes = shapes.filter(|brush| !brush.unseen);
    let shapes = shapes.map(|brush| Whole {
        paint: Paint::Texture(brush.main_texture()),
        bounds: brush.bounds(),
        brush: Some(brush),
    });
    let models = map.models.iter().enumerate();
    let models = models.filter(|(_, model)| model.mover == Some(mover) && model.shape.is_some());
    let models = models.map(|(index, model)| {
        let brush = model.brushes.first();
        Whole {
            paint: Paint::Model(index),
            bounds: brush.map_or_else(|| model.bounds(), Brush::bounds),
            brush,
        }
    });
    shapes.chain(models).collect()
}

/// What the map says that an entity breaks into, if it does.
fn wanted_kind(map: &Map, entity: usize) -> Option<Kind> {
    let properties = map.entities.get(entity)?.properties.iter();
    let (_, value) = properties.into_iter().find(|(name, _)| name == "pieces")?;
    let kind = Kind::named(value);
    if kind.is_none() && !value.is_empty() {
        tracing::warn!(pieces = value, "unknown kind of pieces");
    }
    kind
}

/// The same numbers every time, so that pictures can be taken again.
pub(crate) struct Dice(u32);

impl Dice {
    pub fn new(seed: usize) -> Self {
        // Never 0, which would stay 0.
        Self((seed as u32).wrapping_mul(0x9E37_79B9) | 1)
    }

    fn roll(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    pub fn between(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * (self.roll() as f32 / u32::MAX as f32)
    }

    /// Up to this far from 0 on each axis.
    pub fn within(&mut self, most: f32) -> Vec3 {
        Vec3::from_array([0; 3].map(|_| self.between(-most, most)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    #[test]
    fn a_piece_that_lies_on_something_turns_with_it() {
        let text = "isotope-map 1\nspawn at 0 0 1\nbox min -1 -1 -1 max 1 1 0 texture a";
        let map = map_text::parse(text.as_bytes()).unwrap();
        let physics = (physics_classic::BACKEND.create)(&map);
        let mut piece = Piece {
            kind: Kind::Wood,
            variant: 0,
            paint: Paint::Texture(0),
            size: 0.1,
            position: Vec3::new(3.0, 0.0, 1.0),
            velocity: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            spin: Vec3::ZERO,
            floor: Some(Vec3::Z),
            rest: Some(Rest {
                on: Some((0, Pose::HOME)),
            }),
            left: 9.0,
        };
        let turn = Quat::from_rotation_z(FRAC_PI_2);
        let turned = Pose::new(Vec3::Z, turn, Vec3::X).unwrap();
        piece.advance(&*physics, &[turned], 0.1);
        let place = Vec3::new(1.0, 2.0, 2.0);
        assert!(piece.position.distance(place) < 1e-5, "{}", piece.position);
        assert!(piece.rotation.angle_between(turn) < 1e-3);
        assert!(piece.rest.is_some());
    }
}
