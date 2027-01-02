// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a map is, whichever file format it came from.
//!
//! A map is made of brushes: solid convex shapes, each the space behind a set
//! of flat faces. The renderer's geometry and the walls that players bump into
//! both come from them. World space is as in `render_api`: metres, +Z up.

pub mod hull;
mod model;

pub use model::*;

use glam::{DMat3, DVec3, Vec3, Vec4};
use paths::{Path, Paths};
use std::borrow::Cow;
use std::fmt;

/// Limits every format must respect, because a map can come from a stranger.
pub const MAX_FILE_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_BRUSHES: usize = 8192;
pub const MAX_LIGHTS: usize = 1024;
pub const MAX_SPAWNS: usize = 256;
pub const MAX_TEXTURES: usize = 256;
pub const MAX_ENTITIES: usize = 8192;
/// Entities with shapes of their own.
pub const MAX_MOVERS: usize = 1024;
/// Entities that can change lights.
pub const MAX_SWITCHED: usize = 64;
pub const MAX_VOLUMES: usize = 256;
/// Entities that can switch forces and currents.
pub const MAX_FLOWS: usize = 64;
/// Of a force: in metres a second, every second. Gravity is a fifth of it.
pub const MAX_PUSH: f32 = 100.0;
/// As fast as players can ever be, in metres a second.
pub const MAX_THROW: f32 = 50.0;
pub const MAX_CARRY: f32 = 10.0;
/// How many times as strong as elsewhere.
pub const MAX_GRAVITY: f32 = 5.0;
pub const MAX_PATHS: usize = 256;
pub const MAX_SPRITES: usize = 2048;
pub const MAX_MARKS: usize = 2048;
/// How wide and tall a sprite or mark can be, in metres.
pub const MIN_PICTURE: f32 = 0.05;
pub const MAX_PICTURE: f32 = 100.0;
/// Of all paths together.
pub const MAX_PATH_POINTS: usize = 4096;
/// For each entity.
pub const MAX_PROPERTIES: usize = 64;
/// Bytes in the value of one property.
pub const MAX_VALUE: usize = 1024;
/// Furthest any corner may be from the origin, on each axis.
pub const MAX_COORDINATE: f32 = 1000.0;
/// For each brush.
pub const MAX_FACES: usize = 32;
/// Water less deep than this is a mistake, in metres.
pub const MIN_WATER: f32 = 0.01;
/// Corners closer than this are the same corner.
const TOLERANCE: f64 = 1e-4;
/// How far given corners may be off the plane of their face, because they are rounded.
const UNEVEN: f64 = 1e-3;

#[derive(Clone, Debug, Default)]
pub struct Map {
    /// Light that reaches everywhere.
    pub ambient: Vec3,
    /// The light from above that comes in wherever the map is open. Every
    /// direction of the sky is equally bright.
    pub sky: Vec3,
    /// What the sky looks like. It changes no light.
    pub backdrop: Backdrop,
    pub sun: Option<Sun>,
    /// Texture names, which faces refer to by position.
    pub textures: Vec<String>,
    /// The shapes that never move.
    pub brushes: Vec<Brush>,
    /// The shapes of entities, such as doors. `MAX_BRUSHES` counts these too.
    pub movers: Vec<Mover>,
    pub lights: Vec<Light>,
    pub spawns: Vec<Spawn>,
    pub entities: Vec<Entity>,
    pub volumes: Vec<Volume>,
    /// No two have the same name.
    pub paths: Vec<NamedPath>,
    /// The lines whose shapes or models follow a path.
    pub followers: Vec<Follower>,
    /// Models from files. Some belong to a mover.
    pub models: Vec<PlacedModel>,
    /// Flat pictures that always face the camera.
    pub sprites: Vec<Sprite>,
    /// Fixed flat pictures placed on surfaces. Some belong to a mover.
    pub marks: Vec<Mark>,
}

/// How a sprite mixes with what is behind it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpriteBlend {
    #[default]
    Alpha,
    Add,
    Multiply,
}

impl SpriteBlend {
    pub const ALL: [Self; 3] = [Self::Alpha, Self::Add, Self::Multiply];

    /// As maps call it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Alpha => "alpha",
            Self::Add => "add",
            Self::Multiply => "multiply",
        }
    }
}

/// A flat picture placed in a map that always faces the camera.
#[derive(Clone, Debug, PartialEq)]
pub struct Sprite {
    pub texture: String,
    pub position: Vec3,
    pub width: f32,
    pub height: f32,
    pub color: [u8; 3],
    pub alpha: f32,
    pub brightness: f32,
    pub blend: SpriteBlend,
    pub line: Option<usize>,
}

impl Sprite {
    /// The smallest upright box around it, from wherever people on the ground look at it.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let half = Vec3::new(self.width, self.width, self.height) / 2.0;
        (self.position - half, self.position + half)
    }
}

/// A fixed flat picture placed on a surface in a map, such as a sign or stain.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub texture: String,
    pub position: Vec3,
    /// Straight out of the surface, with a length of 1.
    pub normal: Vec3,
    pub size: f32,
    /// Degrees around `normal`, counter-clockwise when looking at the mark.
    pub turn: f32,
    /// Index into `Map::movers`, if it moves with an entity.
    pub mover: Option<usize>,
    pub line: Option<usize>,
}

impl Mark {
    /// Where the right side and the top of a mark point that looks along `normal`, and is
    /// turned by so many degrees. Each is 1 long.
    pub fn axes(normal: DVec3, turn: f64) -> (DVec3, DVec3) {
        let normal = normal.normalize();
        let is_steep = normal.z.abs() as f32 >= 0.99;
        let reference = if is_steep { DVec3::X } else { DVec3::Z };
        let right = reference.cross(normal).normalize();
        let up = normal.cross(right);
        let (sin, cos) = turn.to_radians().sin_cos();
        (right * cos + up * sin, up * cos - right * sin)
    }

    /// The smallest upright box around it. It is flat.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let (right, up) = Self::axes(self.normal.as_dvec3(), self.turn.into());
        let half = (right.abs() + up.abs()).as_vec3() * self.size / 2.0;
        (self.position - half, self.position + half)
    }
}

/// What a player sees of the sky. Whatever is missing follows from `Map::sky`.
#[derive(Clone, Debug, Default)]
pub struct Backdrop {
    /// Linear, like light.
    pub top: Option<Vec3>,
    pub horizon: Option<Vec3>,
    /// The name of a picture that goes around the horizon.
    pub texture: Option<String>,
}

/// A lamp. All light in a map is linear, so that light from two lamps can be
/// added up, and 1 shows textures as they are. It can be more.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    /// Where it is in the file, if the file has lines.
    pub line: Option<usize>,
    pub position: Vec3,
    /// How bright it makes something that is right next to it.
    pub color: Vec3,
    /// Where it has faded out completely.
    pub radius: f32,
    /// The radius of the shining ball. A larger one has softer shadows.
    pub size: f32,
    /// `None` shines in all directions.
    pub cone: Option<Cone>,
    /// The entity that can change it while the game runs, as an index into `Map::entities`.
    pub entity: Option<usize>,
}

/// Where a spotlight shines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cone {
    /// 1 long.
    pub direction: Vec3,
    /// The cosine of the angle between the direction and the edge of the cone.
    pub edge: f32,
    /// The same for the part with the full light, so it is larger.
    pub full: f32,
}

/// Light that comes from one direction, wherever the map is open to it.
#[derive(Clone, Copy, Debug)]
pub struct Sun {
    /// Where the light goes, 1 long.
    pub direction: Vec3,
    pub color: Vec3,
}

/// Where a player appears.
#[derive(Clone, Copy, Debug)]
pub struct Spawn {
    /// Where it is in the file, if the file has lines.
    pub line: Option<usize>,
    /// The middle of the player's feet.
    pub position: Vec3,
    /// Radians around +Z; 0 looks along +X.
    pub yaw: f32,
}

/// Something that a module brings to life, such as a door. Whether its type and
/// properties exist is only known once the modules are, so nobody checked them.
#[derive(Clone, Debug, PartialEq)]
pub struct Entity {
    /// Where it is in the file, if the file has lines.
    pub line: Option<usize>,
    pub type_name: String,
    /// Names and values. No name comes twice.
    pub properties: Vec<(String, String)>,
}

/// A path that something can follow. Nobody sees it.
#[derive(Clone, Debug)]
pub struct NamedPath {
    /// Where it is in the file, if the file has lines.
    pub line: Option<usize>,
    pub name: String,
    pub path: Path,
}

/// A line of the file whose shapes or models follow a path. They change with it, and have no
/// place of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Follower {
    /// None if the file has no lines.
    pub line: Option<usize>,
    /// Index into `Map::paths`.
    pub path: usize,
}

/// The shapes of one entity, which move together. The map puts them where they
/// start, and they stay there unless something moves the entity.
#[derive(Clone, Debug)]
pub struct Mover {
    /// Index into `Map::entities`. No entity comes twice.
    pub entity: usize,
    /// Empty if only models belong to the entity.
    pub brushes: Vec<Brush>,
    /// The positions in `brushes` of those that block light while they are where the map
    /// puts them, in order.
    pub shadows: Vec<usize>,
}

impl Map {
    /// The paths by their position in `paths`, with their names, for what follows them.
    pub fn numbered_paths(&self) -> Paths {
        let paths = self.paths.iter();
        paths
            .map(|named| (named.name.clone(), named.path.clone()))
            .collect()
    }

    /// The entities that can change lights, in order, each once. Everywhere else, lights are
    /// known by their position in this list.
    pub fn switched(&self) -> Vec<usize> {
        let mut entities: Vec<usize> = self.lights.iter().filter_map(|l| l.entity).collect();
        entities.sort_unstable();
        entities.dedup();
        entities
    }

    /// The entities that can switch forces and currents, in order, each once. Everywhere
    /// else, they are known by their position in this list.
    pub fn flows(&self) -> Vec<usize> {
        let mut entities: Vec<usize> = self.volumes.iter().filter_map(|v| v.switch).collect();
        entities.sort_unstable();
        entities.dedup();
        entities
    }

    /// The models that belong to a mover, a position in `movers`.
    pub fn models_of(&self, mover: usize) -> impl Iterator<Item = &PlacedModel> {
        let models = self.models.iter();
        models.filter(move |model| model.mover == Some(mover))
    }

    /// The marks that belong to a mover, a position in `movers`.
    pub fn marks_of(&self, mover: usize) -> impl Iterator<Item = &Mark> {
        let marks = self.marks.iter();
        marks.filter(move |mark| mark.mover == Some(mover))
    }

    /// Everything solid of a mover, a position in `movers`: its shapes, and what
    /// players bump into at its models.
    pub fn solids_of(&self, mover: usize) -> impl Iterator<Item = &Brush> {
        let shapes = self.movers.get(mover).into_iter().flat_map(|m| &m.brushes);
        shapes.chain(self.models_of(mover).flat_map(|model| &model.brushes))
    }

    /// The path that this line follows, if it follows one.
    pub fn followed_by(&self, line: usize) -> Option<&NamedPath> {
        let mut followers = self.followers.iter();
        let follower = followers.find(|follower| follower.line == Some(line))?;
        self.paths.get(follower.path)
    }

    /// The smallest box around everything solid of a mover, or around its models if
    /// nothing is. `None` if there is no such mover.
    pub fn mover_bounds(&self, mover: usize) -> Option<(Vec3, Vec3)> {
        let around = |(min, max): (Vec3, Vec3), (low, high)| (min.min(low), max.max(high));
        let solids = self.solids_of(mover).map(Brush::bounds).reduce(around);
        solids.or_else(|| {
            self.models_of(mover)
                .map(PlacedModel::bounds)
                .reduce(around)
        })
    }
}

/// An upright box that is no shape itself, but changes how players move in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volume {
    /// Where it is in the file, if the file has lines.
    pub line: Option<usize>,
    pub min: Vec3,
    pub max: Vec3,
    pub kind: VolumeKind,
    /// What it moves with, as an index into `Map::movers`. Only for forces. The box and all
    /// directions are as the map puts them.
    pub mover: Option<usize>,
    /// The entity that says how strong a force or a current is, as an index into
    /// `Map::entities`.
    pub switch: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VolumeKind {
    Ladder {
        /// Where someone looks who climbs it. Level, and 1 long.
        facing: Vec3,
    },
    /// Nothing solid. Its surface is the upper side of the box.
    Water {
        /// Of the surface.
        paint: Paint,
        liquid: Liquid,
        /// How hard it is to move in it, compared to water. Above 0.
        drag: f32,
        /// How fast it carries along what is in it, in metres a second.
        current: Vec3,
    },
    /// Wind, conveyors, jump pads and other gravity.
    Force(Force),
}

/// What an area does to whatever moves in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Force {
    /// Speed that everything gains, in metres a second, every second.
    pub push: Vec3,
    /// How fast everything flies off, in metres a second. 0 on an axis changes nothing
    /// there.
    pub throw: Vec3,
    /// How fast it carries what stands on the ground, in metres a second. Level.
    pub carry: Vec3,
    /// How strong gravity is, compared to elsewhere. 0 or more.
    pub gravity: f32,
}

impl Default for Force {
    fn default() -> Self {
        Self {
            push: Vec3::ZERO,
            throw: Vec3::ZERO,
            carry: Vec3::ZERO,
            gravity: 1.0,
        }
    }
}

impl Force {
    /// What becomes of a velocity. Nothing gets slower than it was in that direction, and
    /// whoever jumps onto a jump pad straight up keeps their way.
    pub fn thrown(&self, mut velocity: Vec3) -> Vec3 {
        if self.throw.z != 0.0 {
            let sign = self.throw.z.signum();
            velocity.z = sign * (velocity.z * sign).max(self.throw.z * sign);
        }
        let level = self.throw.with_z(0.0);
        let way = level.normalize_or_zero();
        velocity + way * (level.length() - velocity.dot(way)).max(0.0)
    }

    /// How fast it moves what stands on the ground. Friction there leaves a quarter of
    /// the speed that wind gives in a second.
    pub fn drift(&self) -> Vec3 {
        (self.carry + self.push / 4.0).with_z(0.0)
    }

    /// The same with another strength, from -1 to 1: 0 does nothing, and less than 0 goes the
    /// other way.
    pub fn scaled(&self, strength: f32) -> Self {
        if strength == 1.0 {
            return *self;
        }
        Self {
            push: self.push * strength,
            throw: self.throw * strength,
            carry: self.carry * strength,
            gravity: (1.0 + (self.gravity - 1.0) * strength).max(0.0),
        }
    }

    /// Whether it throws something that lies on the ground anywhere.
    pub fn throws(&self) -> bool {
        self.throw.z > 0.0 || self.throw.with_z(0.0) != Vec3::ZERO
    }

    /// Whether something that lies on the ground can't stay there, and falls with this
    /// acceleration elsewhere.
    pub fn moves(&self, gravity: f32) -> bool {
        self.drift() != Vec3::ZERO || self.throws() || self.lifts(gravity)
    }

    /// Whether it takes off the ground what falls with this acceleration elsewhere.
    pub fn lifts(&self, gravity: f32) -> bool {
        self.throw.z > 0.0 || self.push.z > gravity * self.gravity
    }
}

/// All that several areas do together, in the order of the map. Pushes and conveyors add up,
/// gravity is multiplied, and the last one that throws decides where. Together they are no
/// stronger than one may be.
impl std::iter::Sum for Force {
    fn sum<I: Iterator<Item = Self>>(forces: I) -> Self {
        let mut all = Self::default();
        for force in forces {
            all.push += force.push;
            all.carry += force.carry;
            all.gravity *= force.gravity;
            if force.throw != Vec3::ZERO {
                all.throw = force.throw;
            }
            // Each time, or hundreds of them would leave the numbers that there are.
            all.gravity = all.gravity.min(MAX_GRAVITY);
        }
        all.push = all.push.clamp_length_max(MAX_PUSH);
        all.carry = all.carry.clamp_length_max(MAX_CARRY);
        all
    }
}

impl VolumeKind {
    /// The same with a force or a current of another strength, as [`Force::scaled`].
    pub fn scaled(mut self, strength: f32) -> Self {
        match &mut self {
            Self::Ladder { .. } => {}
            Self::Water { current, .. } => *current *= strength,
            Self::Force(force) => *force = force.scaled(strength),
        }
        self
    }
}

/// What fills an area of water. Rules decide what it does to a player.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Liquid {
    #[default]
    Water,
    Slime,
    Lava,
}

impl Liquid {
    pub const ALL: [Self; 3] = [Self::Water, Self::Slime, Self::Lava];

    /// As maps and scripts call it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Water => "water",
            Self::Slime => "slime",
            Self::Lava => "lava",
        }
    }

    /// Unless a map says something else.
    pub fn drag(self) -> f32 {
        match self {
            Self::Water => 1.0,
            Self::Slime => 1.5,
            Self::Lava => 3.0,
        }
    }
}

impl Volume {
    /// The space of water as a shape, to light and draw it. `None` for others.
    pub fn water(&self) -> Option<Brush> {
        match self.kind {
            VolumeKind::Water { paint, .. } => self.shape(paint),
            VolumeKind::Ladder { .. } | VolumeKind::Force(_) => None,
        }
    }

    /// Its space as a shape, with this paint on all sides. `None` if it is too thin.
    pub fn shape(&self, paint: Paint) -> Option<Brush> {
        let sides = [
            (Vec3::X, self.max.x, self.min.x),
            (Vec3::Y, self.max.y, self.min.y),
            (Vec3::Z, self.max.z, self.min.z),
        ];
        let sides = sides.map(|(normal, high, low)| {
            [(normal, high), (-normal, -low)]
                .map(|(normal, distance)| (Plane { normal, distance }, paint))
        });
        Brush::new(sides.as_flattened()).ok()
    }
}

/// Where a point is under water.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnderWater {
    /// How far the surface is above the point.
    pub depth: f32,
    /// The volume with this surface, as an index into `Map::volumes`.
    pub volume: usize,
}

/// `None` for a point that is not under water. `volumes` are those of a map.
/// Where one ends inside or right below another, the water goes on. Physics, game
/// rules and views all ask this, so that they never disagree.
pub fn under_water(volumes: &[Volume], point: Vec3) -> Option<UnderWater> {
    let mut found: Option<(f32, usize)> = None;
    loop {
        let at = point.with_z(found.map_or(point.z, |(top, _)| top));
        let above = volumes.iter().enumerate().filter(|(_, volume)| {
            matches!(volume.kind, VolumeKind::Water { .. })
                && at.cmpge(volume.min).all()
                && at.cmple(volume.max).all()
                && at.z < volume.max.z
        });
        let above = above.map(|(index, volume)| (volume.max.z, index));
        let Some(highest) = above.max_by(|a, b| a.0.total_cmp(&b.0)) else {
            let (top, volume) = found?;
            let depth = top - point.z;
            return Some(UnderWater { depth, volume });
        };
        found = Some(highest);
    }
}

/// The points `p` where `normal.dot(p) == distance`.
#[derive(Clone, Copy, Debug)]
pub struct Plane {
    pub normal: Vec3,
    pub distance: f32,
}

/// How a face is painted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    /// Index into `Map::textures`.
    pub texture: usize,
    /// The texture coordinates of a point are its dot products with these,
    /// taking the point's fourth component as 1.
    pub u: Vec4,
    pub v: Vec4,
}

#[derive(Clone, Debug)]
pub struct Face {
    pub plane: Plane,
    pub paint: Paint,
    /// What the file calls this side of the shape, if it can name a texture for it
    /// alone, such as "+x". That is from before the shape was turned. A tool can write
    /// it into the file to mean this side.
    pub side: Option<Cow<'static, str>>,
    corners: Vec<Vec3>,
    /// For each corner, where a curved surface faces there. Empty if it is flat.
    normals: Vec<Vec3>,
}

impl Face {
    /// Counter-clockwise, seen from outside the brush. At least three.
    pub fn corners(&self) -> &[Vec3] {
        &self.corners
    }

    /// Where the surface seems to face at each corner, 1 long, so that light runs
    /// smoothly over the edges of a curve. Empty for a flat face, which faces along
    /// its plane everywhere.
    pub fn normals(&self) -> &[Vec3] {
        &self.normals
    }
}

/// A solid convex shape. One that exists is always closed and has volume.
#[derive(Clone, Debug)]
pub struct Brush {
    /// Where it is in the file, if the file has lines. One line can make several.
    pub line: Option<usize>,
    /// Whether it is only there to be bumped into: nobody draws it, and it gets no light
    /// and holds none back. Everything that moves still stops at it.
    pub unseen: bool,
    faces: Vec<Face>,
    min: Vec3,
    max: Vec3,
}

impl Brush {
    /// The space behind all the planes, whose normals point out of the brush.
    pub fn new(sides: &[(Plane, Paint)]) -> Result<Self, &'static str> {
        if sides.len() > MAX_FACES {
            return Err("too many faces");
        }
        let mut planes = Vec::with_capacity(sides.len());
        for (plane, _) in sides {
            let (normal, distance) = (plane.normal.as_dvec3(), f64::from(plane.distance));
            let length = normal.length();
            if !length.is_finite() || length < 1e-6 || !distance.is_finite() {
                return Err("a face has no direction");
            }
            planes.push((normal / length, distance / length));
        }
        let corners = corners(&planes);
        let faces: Vec<Face> = sides
            .iter()
            .zip(&planes)
            .filter_map(|((_, paint), &(normal, distance))| {
                let corners = outline(&corners, normal, distance);
                (corners.len() >= 3).then(|| Face {
                    plane: Plane {
                        normal: normal.as_vec3(),
                        distance: distance as f32,
                    },
                    paint: *paint,
                    side: None,
                    corners,
                    normals: Vec::new(),
                })
            })
            .collect();
        Self::enclosed_by(faces)
    }

    /// The shape with these faces, each with its corners, counter-clockwise seen
    /// from outside. Corners stay exactly where they are, so shapes that share some
    /// meet without a gap.
    pub fn from_outlines(outlines: Vec<(Vec<Vec3>, Paint)>) -> Result<Self, &'static str> {
        if outlines.len() > MAX_FACES {
            return Err("too many faces");
        }
        let mut faces = Vec::with_capacity(outlines.len());
        for (corners, paint) in outlines {
            let (normal, distance) = plane_of(&corners)?;
            faces.push(Face {
                plane: Plane {
                    normal: normal.as_vec3(),
                    distance: distance as f32,
                },
                paint,
                side: None,
                corners,
                normals: Vec::new(),
            });
        }
        let corners = || faces.iter().flat_map(|f| &f.corners);
        for Face { plane, .. } in &faces {
            let (normal, distance) = (plane.normal.as_dvec3(), f64::from(plane.distance));
            let heights = || corners().map(|p| normal.dot(p.as_dvec3()) - distance);
            if heights().any(|height| height > UNEVEN) {
                return Err("the shape is not convex");
            }
            if heights().all(|height| height > -TOLERANCE) {
                return Err("too thin");
            }
        }
        Self::enclosed_by(faces)
    }

    fn enclosed_by(faces: Vec<Face>) -> Result<Self, &'static str> {
        if !is_closed(&faces) {
            return Err("the faces do not enclose a solid shape");
        }
        let all = || faces.iter().flat_map(|f| f.corners.iter().copied());
        let min = all().fold(Vec3::MAX, Vec3::min);
        let max = all().fold(Vec3::MIN, Vec3::max);
        if min.min_element() < -MAX_COORDINATE || max.max_element() > MAX_COORDINATE {
            return Err("too far from the middle of the map");
        }
        if (max - min).min_element() < 0.001 {
            return Err("too thin");
        }
        Ok(Self {
            line: None,
            unseen: false,
            faces,
            min,
            max,
        })
    }

    pub fn faces(&self) -> &[Face] {
        &self.faces
    }

    /// Fills in `Face::side`.
    pub fn name_sides(&mut self, mut name: impl FnMut(&Face) -> Option<Cow<'static, str>>) {
        for face in &mut self.faces {
            face.side = name(face);
        }
    }

    /// The texture that covers most of the shape, for what can only have one, such
    /// as the pieces it breaks into.
    pub fn main_texture(&self) -> usize {
        let area = |face: &Face| {
            let corners = &face.corners;
            let triangles = corners[1..].windows(2);
            let twice = triangles.map(|p| (p[0] - corners[0]).cross(p[1] - corners[0]).length());
            twice.sum::<f32>()
        };
        let mut areas: Vec<(usize, f32)> = Vec::new();
        for face in &self.faces {
            let texture = face.paint.texture;
            match areas.iter_mut().find(|(other, _)| *other == texture) {
                Some((_, sum)) => *sum += area(face),
                None => areas.push((texture, area(face))),
            }
        }
        let largest = areas.into_iter().max_by(|a, b| a.1.total_cmp(&b.1));
        largest.map_or(0, |(texture, _)| texture)
    }

    /// Makes faces look curved. `normal` gets a face and one of its corners, and
    /// returns where the curve faces there, or `None` for a face that is flat. A
    /// direction that points into the face is left out, like one without a length.
    pub fn curve(&mut self, normal: impl Fn(&Face, Vec3) -> Option<Vec3>) {
        for face in &mut self.faces {
            let normals = face.corners.iter().map(|&corner| {
                let normal = normal(face, corner)?.try_normalize()?;
                (normal.dot(face.plane.normal) > 0.1).then_some(normal)
            });
            face.normals = normals.collect::<Option<_>>().unwrap_or_default();
        }
    }

    /// The smallest box around the brush.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        (self.min, self.max)
    }

    /// Whether a point is inside. Points on its surface are not.
    pub fn contains(&self, p: Vec3) -> bool {
        let mut faces = self.faces.iter();
        p.cmpge(self.min).all()
            && p.cmple(self.max).all()
            && faces.all(|f| f.plane.normal.dot(p) < f.plane.distance)
    }

    /// Where a straight way from `start` gets into the brush: the share of `way`
    /// until there, and where that face looks. `None` if it starts inside.
    pub fn hit(&self, start: Vec3, way: Vec3) -> Option<(f32, Vec3)> {
        let (mut enter, mut leave, mut normal) = (f32::MIN, 1.0f32, Vec3::ZERO);
        for Face { plane, .. } in &self.faces {
            let outside = plane.normal.dot(start) - plane.distance;
            let speed = plane.normal.dot(way);
            if speed.abs() < 1e-6 {
                if outside > 0.0 {
                    return None;
                }
            } else if speed > 0.0 {
                leave = leave.min(outside / -speed);
            } else if outside / -speed > enter {
                (enter, normal) = (outside / -speed, plane.normal);
            }
        }
        (enter >= 0.0 && enter < leave).then_some((enter, normal))
    }
}

/// Which way the picture's right and down point, seen from outside. Pictures
/// stand upright on walls, and their top points to +Y on floors and ceilings.
pub fn paint_axes(normal: Vec3) -> (Vec3, Vec3) {
    // Rounded corners must not decide how a side at 45 degrees is painted.
    const EVEN: f32 = 1e-4;
    let n = normal.abs() + Vec3::new(EVEN, 0.0, 2.0 * EVEN);
    let (facing, up) = if n.z >= n.x && n.z >= n.y {
        (Vec3::Z * normal.z.signum(), Vec3::Y)
    } else if n.x >= n.y {
        (Vec3::X * normal.x.signum(), Vec3::Z)
    } else {
        (Vec3::Y * normal.y.signum(), Vec3::Z)
    };
    ((-facing).cross(up), -up)
}

/// The normal and distance of the plane through the corners of a face.
fn plane_of(corners: &[Vec3]) -> Result<(DVec3, f64), &'static str> {
    let first = corners.first().ok_or("a face has no corners")?.as_dvec3();
    let next = corners.iter().cycle().skip(1);
    let mut twice_area = DVec3::ZERO;
    for (a, b) in corners.iter().zip(next) {
        let (a, b) = (a.as_dvec3(), b.as_dvec3());
        let apart = a.distance(b);
        if apart.is_nan() || apart <= TOLERANCE {
            return Err("two corners are at the same place");
        }
        twice_area += (a - first).cross(b - first);
    }
    let normal = twice_area.try_normalize().ok_or("a face has no area")?;
    let sum: f64 = corners.iter().map(|p| normal.dot(p.as_dvec3())).sum();
    let distance = sum / corners.len() as f64;
    let is_off = |p: &Vec3| (normal.dot(p.as_dvec3()) - distance).abs() > UNEVEN;
    match corners.iter().any(is_off) {
        true => Err("a face is not flat"),
        false => Ok((normal, distance)),
    }
}

/// Every point where three planes meet that is not outside another plane.
fn corners(planes: &[(DVec3, f64)]) -> Vec<DVec3> {
    let mut found: Vec<DVec3> = Vec::new();
    for (i, a) in planes.iter().enumerate() {
        for (j, b) in planes.iter().enumerate().skip(i + 1) {
            for c in &planes[j + 1..] {
                let matrix = DMat3::from_cols(a.0, b.0, c.0).transpose();
                if matrix.determinant().abs() < 1e-6 {
                    continue;
                }
                let point = matrix.inverse() * DVec3::new(a.1, b.1, c.1);
                let inside = planes.iter().all(|(n, d)| n.dot(point) <= d + TOLERANCE);
                if inside && found.iter().all(|p| p.distance(point) > TOLERANCE) {
                    found.push(point);
                }
            }
        }
    }
    found
}

/// The corners on one plane, in counter-clockwise order around its normal.
fn outline(corners: &[DVec3], normal: DVec3, distance: f64) -> Vec<Vec3> {
    let mut on: Vec<DVec3> = corners
        .iter()
        .copied()
        .filter(|p| (normal.dot(*p) - distance).abs() <= 2.0 * TOLERANCE)
        .collect();
    if on.len() < 3 {
        return Vec::new();
    }
    let middle = on.iter().sum::<DVec3>() / on.len() as f64;
    let right = normal.any_orthonormal_vector();
    let up = normal.cross(right);
    let angle = |p: &DVec3| (*p - middle).dot(up).atan2((*p - middle).dot(right));
    on.sort_by(|a, b| angle(a).total_cmp(&angle(b)));
    on.into_iter().map(|p| p.as_vec3()).collect()
}

/// Each edge of a closed shape is used once in each direction.
fn is_closed(faces: &[Face]) -> bool {
    let edges: Vec<(Vec3, Vec3)> = faces
        .iter()
        .flat_map(|f| {
            let next = f.corners.iter().cycle().skip(1);
            f.corners.iter().copied().zip(next.copied())
        })
        .collect();
    faces.len() >= 4 && edges.iter().all(|&(a, b)| edges.contains(&(b, a)))
}

/// What went wrong, and on which line of the file if it has lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapError {
    pub line: Option<usize>,
    pub message: String,
    /// What to write instead, if that is known.
    pub fix: Option<String>,
}

impl fmt::Display for MapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "map error on line {line}: {}", self.message),
            None => write!(f, "map error: {}", self.message),
        }
    }
}

impl std::error::Error for MapError {}

/// What a map format crate exports.
#[derive(Clone, Copy)]
pub struct Format {
    pub name: &'static str,
    pub parse: fn(&[u8]) -> Result<Map, MapError>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outlines_must_enclose_a_convex_shape() {
        let paint = Paint {
            texture: 0,
            u: Vec4::X,
            v: Vec4::Y,
        };
        let pyramid = |points: [Vec3; 5], faces: &[&[usize]]| {
            let outline = |face: &&[usize]| (face.iter().map(|&i| points[i]).collect(), paint);
            Brush::from_outlines(faces.iter().map(outline).collect())
        };
        let [o, x, y, z] = [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z];
        let points = [o, x, x + y, y, z];
        let faces: [&[usize]; 5] = [
            &[3, 2, 1, 0],
            &[0, 1, 4],
            &[1, 2, 4],
            &[2, 3, 4],
            &[3, 0, 4],
        ];
        let brush = pyramid(points, &faces).unwrap();
        assert_eq!(brush.faces()[0].plane.normal, -z);
        assert!(brush.contains(Vec3::new(0.4, 0.4, 0.3)));
        assert_eq!(brush.bounds(), (o, Vec3::ONE));

        let error = |points, faces: &[&[usize]]| pyramid(points, faces).unwrap_err();
        assert_eq!(
            error(points, &faces[..4]),
            "the faces do not enclose a solid shape"
        );
        let turned_over: Vec<Vec<usize>> = faces.map(|f| f.iter().rev().copied().collect()).into();
        let turned_over: Vec<&[usize]> = turned_over.iter().map(Vec::as_slice).collect();
        assert_eq!(error(points, &turned_over), "the shape is not convex");
        assert_eq!(error([o, x, x + y + z, y, z], &faces), "a face is not flat");
        let same = "two corners are at the same place";
        assert_eq!(error([o, x, x, y, z], &faces), same);
        assert_eq!(error([o, x, x + y, y, Vec3::NAN], &faces), same);
        assert_eq!(
            error([o, x, x * 2.0, x * 3.0, z], &faces),
            "a face has no area"
        );
        let flat = [o, x, x + y, y, Vec3::new(0.5, 0.5, 5e-5)];
        assert_eq!(error(flat, &faces), "too thin");
        assert_eq!(error(points, &[&[]]), "a face has no corners");
        assert_eq!(
            error(points.map(|p| p * 1e4), &faces),
            "too far from the middle of the map"
        );
    }

    #[test]
    fn a_way_hits_the_first_face_that_it_gets_to() {
        let paint = Paint {
            texture: 0,
            u: Vec4::X,
            v: Vec4::Y,
        };
        let sides = [Vec3::X, Vec3::Y, Vec3::Z].map(|normal| {
            [normal, -normal].map(|normal| {
                let distance = 1.0;
                (Plane { normal, distance }, paint)
            })
        });
        let brush = Brush::new(sides.as_flattened()).unwrap();
        let above = Vec3::new(0.5, 0.0, 5.0);
        let down = Vec3::NEG_Z * 8.0;
        assert_eq!(brush.hit(above, down), Some((0.5, Vec3::Z)));
        assert_eq!(brush.hit(above, down / 4.0), None);
        assert_eq!(brush.hit(above, -down), None);
        assert_eq!(brush.hit(above + Vec3::X, down), None);
        assert_eq!(brush.hit(Vec3::ZERO, down), None);
    }

    #[test]
    fn water_goes_on_where_another_begins() {
        let water = |min: [f32; 3], max: [f32; 3]| Volume {
            line: None,
            min: min.into(),
            max: max.into(),
            kind: VolumeKind::Water {
                paint: Paint {
                    texture: 0,
                    u: Vec4::X,
                    v: Vec4::Y,
                },
                liquid: Liquid::Water,
                drag: 1.0,
                current: Vec3::ZERO,
            },
            mover: None,
            switch: None,
        };
        let ladder = Volume {
            line: None,
            min: Vec3::splat(-9.0),
            max: Vec3::splat(9.0),
            kind: VolumeKind::Ladder { facing: Vec3::X },
            mover: None,
            switch: None,
        };
        let volumes = [
            ladder,
            water([0.0, 0.0, 1.0], [2.0, 2.0, 3.0]),
            water([0.0, 0.0, 0.0], [4.0, 2.0, 1.0]),
        ];
        let at = |x, z| {
            let found = under_water(&volumes, Vec3::new(x, 1.0, z));
            found.map(|found| (found.depth, found.volume))
        };
        assert_eq!(at(1.0, 0.5), Some((2.5, 1)));
        assert_eq!(at(1.0, 1.0), Some((2.0, 1)));
        assert_eq!(at(3.0, 0.5), Some((0.5, 2)));
        // On the surface, above it, below the bottom and beside it.
        for (x, z) in [(1.0, 3.0), (3.0, 1.0), (1.0, 3.1), (1.0, -0.1), (5.0, 0.5)] {
            assert_eq!(at(x, z), None, "{x} {z}");
        }
        let shape = volumes[1].water().unwrap();
        assert_eq!(shape.bounds(), (volumes[1].min, volumes[1].max));
        assert_eq!(shape.faces().len(), 6);
        assert!(ladder.water().is_none());
    }
}
