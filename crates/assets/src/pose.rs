// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where the bones of a model are at one moment, and which shapes and
//! looks show.

use glam::Mat4;

use crate::skeleton::turn;
use crate::{Animation, Look, LookValues, Skeleton, Transform};

/// The place of each bone of a skeleton, seen from its parent, and how much of each
/// shape shows, and the looks. Poses of the same skeleton can be mixed.
#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    pub(crate) bones: Vec<Transform>,
    pub(crate) shapes: Vec<f32>,
    pub(crate) looks: Vec<Look>,
    /// See [`Self::placed`].
    pub(crate) placed: Option<Vec<Mat4>>,
}

impl Pose {
    /// With each bone exactly at its place in the model, in the order of the skeleton,
    /// whatever those above it do. `bones` then no longer says where they are.
    pub fn placed(self, places: Vec<Mat4>) -> Self {
        debug_assert_eq!(places.len(), self.bones.len());
        Self {
            placed: Some(places),
            ..self
        }
    }

    /// Goes this share of the way to another pose of the same skeleton: 0 changes
    /// nothing, and 1 is the other one. Bones turn the short way round.
    /// Neither can be one of [`Self::placed`].
    pub fn mix(&mut self, other: &Self, share: f32) {
        debug_assert!(self.placed.is_none() && other.placed.is_none());
        for (bone, other) in self.bones.iter_mut().zip(&other.bones) {
            *bone = Transform {
                position: bone.position.lerp(other.position, share),
                rotation: turn(bone.rotation, other.rotation, share),
                scale: bone.scale.lerp(other.scale, share),
            };
        }
        for (weight, other) in self.shapes.iter_mut().zip(&other.shapes) {
            *weight += (other - *weight) * share;
        }
        for (look, other) in self.looks.iter_mut().zip(&other.looks) {
            look.mix(other, share);
        }
    }

    /// For what `animation` lays over `other`: takes from that pose these bones, by
    /// position, and every shape and part of a look that the animation doesn't change. So a smile stays
    /// while someone waves, whichever bones wave.
    pub fn keep(&mut self, other: &Self, animation: &Animation, takes: impl Fn(usize) -> bool) {
        let bones = self.bones.iter_mut().zip(&other.bones);
        for (index, (bone, other)) in bones.enumerate() {
            if takes(index) {
                *bone = *other;
            }
        }
        let own = std::mem::replace(&mut self.shapes, other.shapes.clone());
        for track in &animation.shapes {
            let shape = track.shape as usize;
            self.shapes[shape] = own[shape];
        }
        let own = std::mem::replace(&mut self.looks, other.looks.clone());
        for track in &animation.looks {
            let (look, own) = (usize::from(track.look), &own[usize::from(track.look)]);
            match track.values {
                LookValues::Color(_) => self.looks[look].color = own.color,
                LookValues::Glow(_) => self.looks[look].glow = own.glow,
            }
        }
    }

    /// Of each bone, seen from its parent.
    pub fn bones(&self) -> &[Transform] {
        &self.bones
    }

    pub fn bones_mut(&mut self) -> &mut [Transform] {
        &mut self.bones
    }

    /// How much of each of `Skeleton::shapes` shows, for `Mesh::shaped`.
    pub fn shapes(&self) -> &[f32] {
        &self.shapes
    }

    /// Each of `Skeleton::looks`, for `Mesh::shown_look`.
    pub fn looks(&self) -> &[Look] {
        &self.looks
    }

    /// For each bone, where it is in the model.
    pub fn places(&self, skeleton: &Skeleton) -> Vec<Mat4> {
        if let Some(places) = &self.placed {
            return places.clone();
        }
        let mut places: Vec<Mat4> = Vec::with_capacity(self.bones.len());
        for (bone, transform) in skeleton.bones.iter().zip(&self.bones) {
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
        for (bone, transform) in skeleton.bones.iter().zip(&mut self.bones) {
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
            let bone = Transform {
                position: Vec3::X * x,
                rotation: Quat::from_rotation_z(degrees.to_radians()),
                scale: Vec3::splat(x),
            };
            Pose {
                bones: vec![bone],
                shapes: Vec::new(),
                looks: Vec::new(),
                placed: None,
            }
        };
        // From 170 to 190 degrees, which is also -170.
        for to in [190.0, -170.0] {
            let mut mixed = pose(170.0, 1.0);
            mixed.mix(&pose(to, 3.0), 0.25);
            let (Transform { rotation, .. }, expected) =
                (mixed.bones[0], pose(175.0, 1.5).bones[0]);
            assert!(rotation.angle_between(expected.rotation) < 1e-3, "{to}");
            assert_eq!(mixed.bones[0].position, expected.position);
            assert_eq!(mixed.bones[0].scale, expected.scale);
        }
    }
}
