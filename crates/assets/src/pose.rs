// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where the bones of a model are at one moment.

use glam::Mat4;

use crate::skeleton::turn;
use crate::{Skeleton, Transform};

/// The place of each bone of a skeleton, seen from its parent. Poses of the same
/// skeleton can be mixed.
#[derive(Clone, Debug, PartialEq)]
pub struct Pose(pub(crate) Vec<Transform>);

impl Pose {
    /// Goes this share of the way to another pose of the same skeleton: 0 changes
    /// nothing, and 1 is the other one. Bones turn the short way round.
    pub fn mix(&mut self, other: &Self, share: f32) {
        for (bone, other) in self.0.iter_mut().zip(&other.0) {
            *bone = Transform {
                position: bone.position.lerp(other.position, share),
                rotation: turn(bone.rotation, other.rotation, share),
                scale: bone.scale.lerp(other.scale, share),
            };
        }
    }

    /// Takes these bones, by position, from another pose of the same skeleton.
    pub fn keep(&mut self, other: &Self, takes: impl Fn(usize) -> bool) {
        for (index, (bone, other)) in self.0.iter_mut().zip(&other.0).enumerate() {
            if takes(index) {
                *bone = *other;
            }
        }
    }

    /// For each bone, where it is in the model.
    pub fn places(&self, skeleton: &Skeleton) -> Vec<Mat4> {
        let mut places: Vec<Mat4> = Vec::with_capacity(self.0.len());
        for (bone, transform) in skeleton.bones.iter().zip(&self.0) {
            let parent = bone.parent.map(|parent| places[usize::from(parent)]);
            places.push(parent.unwrap_or(Mat4::IDENTITY) * transform.matrix());
        }
        places
    }

    /// Where an attachment point is in the model. `None` if there is none with
    /// this name.
    pub fn attachment(&self, skeleton: &Skeleton, name: &str) -> Option<Mat4> {
        let mut all = skeleton.attachments.iter();
        let found = all.find(|attachment| attachment.name == name)?;
        let bone = *self.places(skeleton).get(usize::from(found.bone))?;
        Some(bone * found.place.matrix())
    }

    /// How high the lowest bone is.
    pub(crate) fn lowest(&self, skeleton: &Skeleton) -> f32 {
        let heights = self
            .places(skeleton)
            .into_iter()
            .map(|place| place.w_axis.z);
        heights.reduce(f32::min).unwrap_or(0.0)
    }

    /// Moves everything up.
    pub(crate) fn lift(&mut self, skeleton: &Skeleton, metres: f32) {
        for (bone, transform) in skeleton.bones.iter().zip(&mut self.0) {
            if bone.parent.is_none() {
                transform.position.z += metres;
            }
        }
    }

    /// For each bone, what moves the points that follow it.
    pub fn matrices(&self, skeleton: &Skeleton) -> Vec<Mat4> {
        let mut matrices = self.places(skeleton);
        for (matrix, bone) in matrices.iter_mut().zip(&skeleton.bones) {
            *matrix *= bone.to_bone;
        }
        matrices
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Quat, Vec3};

    #[test]
    fn a_mix_is_between_both_and_turns_the_short_way() {
        let pose = |degrees: f32, x: f32| {
            Pose(vec![Transform {
                position: Vec3::X * x,
                rotation: Quat::from_rotation_z(degrees.to_radians()),
                scale: Vec3::splat(x),
            }])
        };
        // From 170 to 190 degrees, which is also -170.
        for to in [190.0, -170.0] {
            let mut mixed = pose(170.0, 1.0);
            mixed.mix(&pose(to, 3.0), 0.25);
            let (Transform { rotation, .. }, expected) = (mixed.0[0], pose(175.0, 1.5).0[0]);
            assert!(rotation.angle_between(expected.rotation) < 1e-3, "{to}");
            assert_eq!(mixed.0[0].position, expected.position);
            assert_eq!(mixed.0[0].scale, expected.scale);
        }
    }
}
