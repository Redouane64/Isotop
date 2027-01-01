// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes a ragdoll of hitboxes: stiff parts, and joints between them.

use std::collections::BTreeMap;

use assets::Skeleton;
use game_shared::{Limp, split};
use glam::{Mat3, Mat4, Quat, Vec3, vec3};
use rigid_api::{Assembly, Joint, Limits, MAX_PARTS, Moving, Part, Place, Solid};

use crate::Hitbox;
use crate::file::JointRule;

/// How far a joint lets a part turn if the file says nothing, in radians.
pub const SWING: f32 = 40.0 * std::f32::consts::PI / 180.0;
pub const TWIST: f32 = 20.0 * std::f32::consts::PI / 180.0;
/// Hitboxes are generous. This is how wide parts are, compared with them. They are as long.
const WIDTH: f32 = 0.8;
/// Of half a box, so that flat ones can lie on something, in metres.
const THINNEST: f32 = 0.01;
/// No corner or joint of a part is farther from its bone, in metres.
const FARTHEST: f32 = 100.0;
/// In kilograms in a cubic metre. Less than in water, because the boxes hold more than the
/// body. The default player weighs 75 kg with it.
const DENSITY: f32 = 332.0;
/// How many times as heavy as another a part can be if they share a joint. Those with more
/// pull their joints apart.
const MOST_RATIO: f32 = 8.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Ragdoll {
    parts: Vec<Piece>,
    /// One fewer than parts. From the first part on, each leads to one more.
    joints: Vec<Joint>,
    /// The bone of the part that all others hang on, one below the other.
    pub top: u8,
}

#[derive(Clone, Debug, PartialEq)]
struct Piece {
    bone: u8,
    solids: Vec<Solid>,
    mass: f32,
    /// Of its solids, seen from the bone.
    middle: Vec3,
}

impl Ragdoll {
    pub fn new(
        hitboxes: &[Hitbox],
        rules: &BTreeMap<u8, JointRule>,
        skeleton: Option<&Skeleton>,
    ) -> Option<Self> {
        let rest = skeleton.map_or_else(
            || vec![Mat4::IDENTITY],
            |skeleton| skeleton.pose(None, 0.0).places(skeleton),
        );
        let rest: Vec<(Place, Mat3)> = rest.into_iter().map(split).collect();
        let mut parts: Vec<Piece> = Vec::new();
        for hitbox in hitboxes {
            let (_, scale) = rest.get(usize::from(hitbox.bone))?;
            let (solid, volume) = solid(hitbox, *scale);
            match parts.iter_mut().find(|part| part.bone == hitbox.bone) {
                Some(part) => {
                    part.solids.push(solid);
                    part.mass += volume * DENSITY;
                }
                None => parts.push(Piece {
                    bone: hitbox.bone,
                    solids: vec![solid],
                    mass: volume * DENSITY,
                    middle: Vec3::ZERO,
                }),
            }
        }
        for part in &mut parts {
            let (min, max) = bounds(&part.solids);
            // Also false for numbers that are none.
            if !(min.abs().max(max.abs()).cmple(Vec3::splat(FARTHEST)).all()) {
                return None;
            }
            part.middle = (min + max) / 2.0;
        }
        // The smallest ones matter least.
        while parts.len() > MAX_PARTS {
            let masses = parts.iter().map(|part| part.mass).enumerate();
            let (least, _) = masses.min_by(|a, b| a.1.total_cmp(&b.1))?;
            parts.remove(least);
        }
        let (joints, top) = match skeleton {
            Some(skeleton) => joints(&parts, rules, skeleton, &rest),
            None => (Vec::new(), 0),
        };
        let top = parts.get(top)?.bone;
        let frames = joints.iter().flat_map(|joint| joint.frames);
        for frame in frames {
            if !frame.position.abs().cmple(Vec3::splat(FARTHEST)).all() {
                return None;
            }
        }
        // A mass that grows can make others grow, which are at most as far away as all parts.
        for _ in 0..parts.len() {
            for joint in &joints {
                let heaviest = joint.parts.map(|i| parts[i].mass).into_iter();
                let least = heaviest.fold(0.0, f32::max) / MOST_RATIO;
                for part in joint.parts {
                    parts[part].mass = parts[part].mass.max(least);
                }
            }
        }
        let found = Self { parts, joints, top };
        let places = |bone: u8| rest[usize::from(bone)].0.matrix();
        found
            .assembly(places, Vec3::ZERO)
            .is_some()
            .then_some(found)
    }

    pub fn len(&self) -> usize {
        self.parts.len()
    }

    /// `place` says where a bone is in the world.
    pub fn assembly(&self, place: impl Fn(u8) -> Mat4, velocity: Vec3) -> Option<Assembly> {
        let parts = self.parts.iter().map(|part| Part {
            solids: part.solids.clone(),
            mass: part.mass,
            moving: Moving {
                place: split(place(part.bone)).0,
                velocity,
                spin: Vec3::ZERO,
            },
        });
        let assembly = Assembly {
            parts: parts.collect(),
            joints: self.joints.clone(),
            mover: None,
        };
        assembly.is_possible().then_some(assembly)
    }

    pub fn limp(&self, parts: &[Place]) -> Option<Limp> {
        if parts.len() != self.parts.len() || !parts.iter().all(|place| place.is_finite()) {
            return None;
        }
        let bones = self.parts.iter().map(|part| part.bone);
        Some(Limp {
            position: parts.first()?.apply(self.parts.first()?.middle),
            bones: bones.zip(parts.iter().copied()).collect(),
        })
    }

    pub fn limp_from_turns(&self, first: Vec3, turns: &[Quat]) -> Option<Limp> {
        if turns.len() != self.parts.len() {
            return None;
        }
        let places = turns.iter().map(|turn| Place {
            position: first,
            turn: *turn,
        });
        let mut places: Vec<Place> = places.collect();
        for Joint { parts, frames, .. } in &self.joints {
            let ([known, next], [here, there]) = (*parts, *frames);
            let at = places[known].apply(here.position);
            places[next].position = at - places[next].turn * there.position;
        }
        self.limp(&places)
    }
}

/// With the scale of its bone, and how many cubic metres it has.
fn solid(hitbox: &Hitbox, scale: Mat3) -> (Solid, f32) {
    let (middle, half) = (
        (hitbox.min + hitbox.max) / 2.0,
        (hitbox.max - hitbox.min) / 2.0,
    );
    // A bone runs along the axis on which its box begins at it and goes on.
    let along = (middle.abs() / half).max_position();
    let mut width = Vec3::splat(WIDTH);
    width[along] = 1.0;
    let half = half * width;
    let sizes = vec3(scale.x_axis.x, scale.y_axis.y, scale.z_axis.z);
    let is_straight = (scale - Mat3::from_diagonal(sizes)).to_cols_array();
    let is_straight = (is_straight.iter()).all(|n| n.abs() <= 1e-3 * sizes.abs().max_element());
    if is_straight {
        let half = (half * sizes.abs()).max(Vec3::splat(THINNEST));
        let place = Place::at(middle * sizes);
        return (Solid::Box { half, place }, 8.0 * half.element_product());
    }
    let corners = (0..8).map(|i| {
        let side = |axis: usize| if i >> axis & 1 == 0 { -1.0 } else { 1.0 };
        scale * (middle + half * vec3(side(0), side(1), side(2)))
    });
    let volume = 8.0 * half.element_product() * scale.determinant().abs();
    (Solid::Hull(corners.collect()), volume)
}

fn bounds(solids: &[Solid]) -> (Vec3, Vec3) {
    let none = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    solids.iter().fold(none, |(min, max), solid| match solid {
        Solid::Box { half, place } => (
            min.min(place.position - *half),
            max.max(place.position + *half),
        ),
        Solid::Hull(points) => points
            .iter()
            .fold((min, max), |(min, max), at| (min.min(*at), max.max(*at))),
    })
}

/// Parts hang on the nearest bone above them that is a part, and on the first part if there
/// is none. Also finds the part that hangs on nothing.
fn joints(
    parts: &[Piece],
    rules: &BTreeMap<u8, JointRule>,
    skeleton: &Skeleton,
    rest: &[(Place, Mat3)],
) -> (Vec<Joint>, usize) {
    // For each part, the one that it hangs on, and the bone at whose origin.
    let above = parts.iter().map(|part| {
        let mut bone = part.bone;
        loop {
            let parent = skeleton.bones[usize::from(bone)].parent?;
            if let Some(part) = parts.iter().position(|part| part.bone == parent) {
                return Some((part, bone));
            }
            bone = parent;
        }
    });
    let mut above: Vec<Option<(usize, u8)>> = above.collect();
    // The top of those that hang together with the first hangs on nothing.
    let mut top = 0;
    while let Some(Some((part, _))) = above.get(top) {
        top = *part;
    }
    for (index, above) in above.iter_mut().enumerate() {
        if index != top && above.is_none() {
            // At the bone itself: those above it can start anywhere, such as at the feet.
            *above = Some((0, parts[index].bone));
        }
    }
    let joint = |[from, to]: [usize; 2], lower: usize, bone: u8| {
        let at = rest[usize::from(bone)].0.position;
        let (part, place) = (&parts[lower], rest[usize::from(parts[lower].bone)].0);
        let rule = rules.get(&part.bone);
        let limits = rule.map_or(
            Limits::Ball {
                swing: SWING,
                twist: TWIST,
            },
            |rule| rule.limits,
        );
        let down = (place.apply(part.middle) - at).try_normalize();
        let x = rule.and_then(|rule| rule.around).or(down);
        let x = x.unwrap_or(Vec3::Z);
        let y = x.any_orthonormal_vector();
        let frame = Place {
            position: at,
            turn: Quat::from_mat3(&Mat3::from_cols(x, y, x.cross(y))).normalize(),
        };
        let seen = |part: usize| {
            let place = rest[usize::from(parts[part].bone)].0;
            place.inverse().then(frame)
        };
        // Limits are of the second part, seen from the first.
        let is_up = lower == from;
        Joint {
            parts: [from, to],
            frames: [seen(from), seen(to)],
            limits: match limits {
                Limits::Hinge { least, most } if is_up => Limits::Hinge {
                    least: -most,
                    most: -least,
                },
                limits => limits,
            },
        }
    };
    let mut joints: Vec<Joint> = Vec::with_capacity(parts.len());
    let mut reached = vec![0];
    for next in 0..parts.len() {
        let Some(&from) = reached.get(next) else {
            break;
        };
        for to in 0..parts.len() {
            if reached.contains(&to) {
                continue;
            }
            match (above[to], above[from]) {
                (Some((part, bone)), _) if part == from => {
                    joints.push(joint([from, to], to, bone));
                }
                (_, Some((part, bone))) if part == to => {
                    joints.push(joint([from, to], from, bone));
                }
                _ => continue,
            }
            reached.push(to);
        }
    }
    (joints, top)
}
