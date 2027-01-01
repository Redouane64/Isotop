// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Figures whose bones are moved by a ragdoll instead of animations.

use assets::{Pose, Skeleton};
use glam::{Mat3, Mat4, Quat, Vec3};
use rigid_api::Place;

/// How a body lies.
#[derive(Clone, Debug, PartialEq)]
pub struct Limp {
    /// The middle of its first part.
    pub position: Vec3,
    /// Where the bones that the ragdoll moves are in the world, without their scale. All
    /// others stay as they are at rest, seen from the bone that they hang on. A model
    /// without bones has one, which is the whole model.
    pub bones: Vec<(u8, Place)>,
}

impl Limp {
    /// Nothing of a body is farther from `position` than this, however it lies, in metres.
    pub const REACH: f32 = 2.3;

    /// Where the model is: at its first bone, because a body that lies has no feet to
    /// stand on.
    pub(crate) fn place(&self) -> Place {
        let first = self.bones.first().map(|(_, place)| *place);
        first.unwrap_or(Place::at(self.position))
    }

    /// How its bones are, seen from [`Self::place`].
    pub(crate) fn pose(&self, skeleton: &Skeleton) -> Pose {
        let pose = skeleton.pose(None, 0.0);
        let rest = pose.places(skeleton);
        let back = self.place().inverse();
        let first = self.bones.first();
        let first = first.and_then(|(bone, _)| rest.get(usize::from(*bone)));
        // Bones above the first one are where it would have them at rest.
        let top = first.map_or(Mat4::IDENTITY, |first| split(*first).0.inverse().matrix());
        let mut places: Vec<Mat4> = Vec::with_capacity(rest.len());
        for (index, (bone, rest)) in skeleton.bones.iter().zip(&rest).enumerate() {
            let moved = self.bones.iter().find(|(i, _)| usize::from(*i) == index);
            places.push(match moved {
                Some((_, place)) => {
                    let (_, scale) = split(*rest);
                    back.then(*place).matrix() * Mat4::from_mat3(scale)
                }
                None => {
                    let above = bone.parent.map_or(top, |i| places[usize::from(i)]);
                    above * bone.rest.matrix()
                }
            });
        }
        pose.placed(places)
    }
}

/// Where the place of a bone is without its scale, and that scale, so that the first times
/// the second is the place again. The scale also holds a shear, if there is one. A bone
/// that is scaled to nothing counts as not turned.
pub fn split(place: Mat4) -> (Place, Mat3) {
    let inner = Mat3::from_mat4(place);
    let x = inner.x_axis.try_normalize();
    let z = x.and_then(|x| x.cross(inner.y_axis.normalize_or_zero()).try_normalize());
    let turn = x.zip(z).map_or(Quat::IDENTITY, |(x, z)| {
        Quat::from_mat3(&Mat3::from_cols(x, z.cross(x), z)).normalize()
    });
    let place = Place {
        position: place.w_axis.truncate(),
        turn,
    };
    (place, Mat3::from_quat(turn.inverse()) * inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use assets::{Bone, Transform};
    use glam::vec3;

    fn bone(name: &str, parent: Option<u8>, position: Vec3, scale: Vec3) -> Bone {
        Bone {
            name: name.into(),
            parent,
            rest: Transform {
                position,
                rotation: Quat::from_rotation_x(0.4),
                scale,
            },
            to_bone: Mat4::IDENTITY,
        }
    }

    #[test]
    fn bones_are_where_the_ragdoll_has_them_and_keep_their_scale() {
        let skeleton = Skeleton {
            bones: vec![
                bone("root", None, Vec3::X, Vec3::splat(2.0)),
                bone("hip", Some(0), Vec3::Z, vec3(1.0, 3.0, 0.5)),
                bone("belt", Some(1), Vec3::Y, Vec3::ONE),
                bone("leg", Some(1), Vec3::NEG_Z, vec3(1.0, -1.0, 1.0)),
            ],
            ..Skeleton::still()
        };
        let rest = skeleton.pose(None, 0.0).places(&skeleton);
        // All of it is turned and moved as one, except for the leg.
        let whole = Place {
            position: vec3(40.0, -7.0, 3.0),
            turn: Quat::from_rotation_y(2.0),
        };
        let leg = Place {
            position: vec3(41.0, -7.0, 2.0),
            turn: Quat::from_rotation_z(1.0),
        };
        let limp = Limp {
            position: whole.position,
            bones: vec![(1, whole.then(split(rest[1]).0)), (3, leg)],
        };
        let pose = limp.pose(&skeleton).places(&skeleton);
        let seen = |bone: usize| limp.place().matrix() * pose[bone];
        for (bone, rest) in rest[..3].iter().enumerate() {
            let expected = whole.matrix() * *rest;
            assert!(seen(bone).abs_diff_eq(expected, 1e-4), "{bone}");
        }
        let scale = Mat4::from_mat3(split(rest[3]).1);
        assert!(seen(3).abs_diff_eq(leg.matrix() * scale, 1e-4));
        assert!(scale.determinant() < 0.0);
    }

    #[test]
    fn a_bone_scaled_to_nothing_still_has_a_place() {
        let flat = Mat4::from_translation(Vec3::X) * Mat4::from_scale(vec3(1.0, 0.0, 1.0));
        assert_eq!(split(flat).0, Place::at(Vec3::X));
    }
}
