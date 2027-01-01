// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The contract between the game and whatever lets things fall, turn and hang together
//! freely, such as ragdolls. It is separate from `physics_api`, which moves players: a
//! game without such things leaves it out, and nothing here ever moves a player.
//!
//! Only the server calculates it, and tells the clients where everything is.

use glam::{Mat4, Quat, Vec3};
use map_api::Map;
use physics_api::Pose;

/// Parts in one [`Assembly`].
pub const MAX_PARTS: usize = 32;
/// Assemblies at the same time.
pub const MAX_ASSEMBLIES: usize = 256;
/// Parts of all of them together.
pub const MAX_ALL_PARTS: usize = 2048;
/// In metres a second and in radians a second. Whatever is faster becomes this fast.
pub const MAX_SPEED: f32 = 40.0;
pub const MAX_SPIN: f32 = 40.0;
/// What rests moves by less than this from then on, in metres: not at all to the eye.
pub const STILL: f32 = 0.001;

/// How deep a mover is in what it squeezes against something else, in metres. Less is only how
/// contacts give way.
pub const SQUEEZED: f32 = 0.03;

/// Where something is, and how it is turned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub position: Vec3,
    /// 1 long.
    pub turn: Quat,
}

impl Default for Place {
    fn default() -> Self {
        Self::HOME
    }
}

impl Place {
    pub const HOME: Self = Self {
        position: Vec3::ZERO,
        turn: Quat::IDENTITY,
    };

    pub fn at(position: Vec3) -> Self {
        Self {
            position,
            ..Self::HOME
        }
    }

    /// Where a point of it is.
    pub fn apply(self, point: Vec3) -> Vec3 {
        self.position + self.turn * point
    }

    /// Where something is whose place is told from here.
    pub fn then(self, inner: Self) -> Self {
        Self {
            position: self.apply(inner.position),
            turn: (self.turn * inner.turn).normalize(),
        }
    }

    /// From the world to here.
    pub fn inverse(self) -> Self {
        let turn = self.turn.inverse();
        Self {
            position: turn * -self.position,
            turn,
        }
    }

    pub fn matrix(self) -> Mat4 {
        Mat4::from_rotation_translation(self.turn, self.position)
    }

    pub fn is_finite(self) -> bool {
        self.position.is_finite() && self.turn.is_finite()
    }
}

/// A solid shape, told from the place of its part.
#[derive(Clone, Debug, PartialEq)]
pub enum Solid {
    /// `half` is half its size on each axis.
    Box { half: Vec3, place: Place },
    /// The smallest convex shape around these points.
    Hull(Vec<Vec3>),
}

/// One stiff piece.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// At least one.
    pub solids: Vec<Solid>,
    /// In kilograms, more than 0. Spread evenly over the solids.
    pub mass: f32,
    pub moving: Moving,
}

/// How a part is now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moving {
    /// Of the origin of the part, which need not be its middle.
    pub place: Place,
    /// Of its center of mass, in metres a second.
    pub velocity: Vec3,
    /// Around its center of mass: the direction is the axis, and the length is in radians a
    /// second, to the left if the axis points at whoever looks.
    pub spin: Vec3,
}

/// Holds a point of one part at a point of another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joint {
    /// Different ones, by their positions in [`Assembly::parts`].
    pub parts: [usize; 2],
    /// The joint seen from each part. The two are the same place in the world as long as it
    /// holds, and turned in the same way in its middle position.
    pub frames: [Place; 2],
    pub limits: Limits,
}

/// How far a joint lets the second part turn, seen from the first. Angles are in radians. A
/// part that starts outside is led back gently.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Limits {
    /// In all directions, like a shoulder. The X axes of both frames are at most `swing`
    /// apart, and it turns around X by at most `twist` to each side.
    Ball { swing: f32, twist: f32 },
    /// Only around the X axis of the frames, like a knee, from `least` to `most`.
    Hinge { least: f32, most: f32 },
}

/// Parts that belong together. Those with a joint between them pass through each other, and
/// so do all parts of one assembly that overlap when it is added.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Assembly {
    /// From 1 to [`MAX_PARTS`].
    pub parts: Vec<Part>,
    pub joints: Vec<Joint>,
    /// The mover that it is, if the map made it. It then never bumps into that mover.
    pub mover: Option<usize>,
}

impl Assembly {
    /// Whether all numbers and positions are in their limits.
    pub fn is_possible(&self) -> bool {
        let is_turn =
            |place: Place| place.is_finite() && (place.turn.length_squared() - 1.0).abs() < 1e-3;
        let is_solid = |solid: &Solid| match solid {
            Solid::Box { half, place } => {
                half.is_finite() && half.min_element() > 0.0 && is_turn(*place)
            }
            Solid::Hull(points) => points.len() >= 4 && points.iter().all(|p| p.is_finite()),
        };
        let is_part = |part: &Part| {
            !part.solids.is_empty()
                && part.solids.iter().all(is_solid)
                && part.mass.is_finite()
                && part.mass > 0.0
                && is_turn(part.moving.place)
                && part.moving.velocity.is_finite()
                && part.moving.spin.is_finite()
        };
        let is_joint = |joint: &Joint| {
            let [a, b] = joint.parts;
            let is_limit = match joint.limits {
                Limits::Ball { swing, twist } => swing >= 0.0 && twist >= 0.0,
                Limits::Hinge { least, most } => least <= most,
            };
            a != b
                && a.max(b) < self.parts.len()
                && joint.frames.into_iter().all(is_turn)
                && is_limit
        };
        (1..=MAX_PARTS).contains(&self.parts.len())
            && self.parts.iter().all(is_part)
            && self.joints.len() <= 2 * MAX_PARTS
            && self.joints.iter().all(is_joint)
    }
}

/// Never given to another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AssemblyId(pub u32);

/// What the place around a part does to it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Around {
    /// What it gains every second, in metres a second: gravity, wind, and the lift of water.
    pub gain: Vec3,
    /// The share of its speed, relative to `current`, and of its spin that it loses every
    /// second while it has nearly all of it. 0 in air.
    pub drag: f32,
    pub current: Vec3,
}

/// Everything that moves freely in one map.
///
/// The same calls in the same order give exactly the same result on the same computer, so
/// that recordings of games stay true.
pub trait Rigid {
    /// `None` if it [can't be](Assembly::is_possible), or there are too many.
    fn add(&mut self, assembly: &Assembly) -> Option<AssemblyId>;

    /// Unknown ones are ignored, here and below.
    fn remove(&mut self, id: AssemblyId);

    /// How its parts are, in their order. Empty for an unknown one.
    fn parts(&self, id: AssemblyId) -> Vec<Moving>;

    /// Puts all parts somewhere else, as many as it has, and wakes it up.
    fn set_parts(&mut self, id: AssemblyId, parts: &[Moving]);

    /// Adds to the velocity of one part, as a blow at this point of the world does: the point
    /// gets this much faster, and what is hit beside its middle also turns. Without a part,
    /// all get the same velocity.
    fn push(&mut self, id: AssemblyId, part: Option<(usize, Vec3)>, velocity: Vec3);

    /// Whether it has come to rest. It then stays exactly as it is, until something moves it.
    fn is_resting(&self, id: AssemblyId) -> bool;

    /// The mover that went deepest into an assembly in the last step, if it is in it by more
    /// than [`SQUEEZED`]: nothing has room there, and that mover should stop.
    fn squeezed_by(&self, id: AssemblyId) -> Option<usize>;

    /// Where a mover of the map, a position in `Map::movers`, gets to during the next step.
    /// It pushes what is in its way and carries what lies on it, and nothing stops it.
    /// [`Pose::GONE`] takes it away. One that jumps farther than 1 metre appears there without
    /// pushing. Movers start where the map puts them, and stay where they were put.
    fn move_mover(&mut self, mover: usize, to: Pose);

    /// Lets an assembly pass through these movers from now on, besides its own, and no longer
    /// through those of before. For movers that follow where it goes, such as what lies on it.
    fn pass(&mut self, id: AssemblyId, movers: &[usize]);

    /// Goes on by `seconds`, which is the same each time. `around` says what acts on a part
    /// of an assembly, whose center of mass is at a point. It is not asked about parts that
    /// rest.
    fn step(&mut self, seconds: f32, around: &dyn Fn(AssemblyId, Vec3) -> Around);
}

/// What a module with such a simulation provides.
#[derive(Clone, Copy)]
pub struct Backend {
    pub name: &'static str,
    /// From what is solid in a map. Nothing else of it counts.
    pub create: fn(&Map) -> Box<dyn Rigid>,
}
