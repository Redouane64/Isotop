// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What plays on a model that nobody controls, such as a flag.

use std::collections::HashSet;

use crate::{Animation, Model, Pose, Skeleton};

/// Animations of one skeleton that play at once. Each starts again at its end, whenever
/// that is, and no two of them change the same thing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Motion {
    /// Positions in `Skeleton::animations`.
    animations: Vec<usize>,
}

impl Motion {
    /// All animations of a skeleton. `None` if it has none, or if two of them change the
    /// same thing: then they are meant to be used one after the other, as walking and
    /// running are.
    pub fn all(skeleton: &Skeleton) -> Option<Self> {
        let mut seen = HashSet::new();
        let mut changes = skeleton.animations.iter().flat_map(Animation::changes);
        let animations = (0..skeleton.animations.len()).collect();
        let has_some = !skeleton.animations.is_empty();
        (has_some && changes.all(|change| seen.insert(change))).then_some(Self { animations })
    }

    /// Only the animation with this name. `None` if there is none.
    pub fn named(skeleton: &Skeleton, name: &str) -> Option<Self> {
        let mut animations = skeleton.animations.iter();
        let found = animations.position(|animation| animation.name == name)?;
        Some(Self {
            animations: vec![found],
        })
    }

    /// The same skeleton must be given to all of these.
    pub(crate) fn animations<'a>(
        &self,
        skeleton: &'a Skeleton,
    ) -> impl Iterator<Item = &'a Animation> {
        let animations = self.animations.iter();
        animations.filter_map(|&index| skeleton.animations.get(index))
    }

    /// Whether the pose changes at all. One that takes no time stays the same.
    pub fn is_moving(&self, skeleton: &Skeleton) -> bool {
        self.animations(skeleton).any(|a| a.seconds() > 0.0)
    }

    /// The pose at a time from any start.
    pub fn pose(&self, skeleton: &Skeleton, seconds: f64) -> Pose {
        let mut pose = skeleton.pose(None, 0.0);
        for animation in self.animations(skeleton) {
            let second = match f64::from(animation.seconds()) {
                // Exact for days.
                length if length > 0.0 => seconds.rem_euclid(length) as f32,
                _ => 0.0,
            };
            animation.apply(second, &mut pose);
        }
        pose
    }

    /// The smallest and the largest corner of a box that the whole model stays in, at any
    /// time. It can be too large, but never too small. `None` if numbers of the file are so
    /// large that the model can't be drawn while it moves.
    pub fn bounds(&self, model: &Model) -> Option<[[f32; 3]; 2]> {
        crate::reach::bounds(self, model)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bone, ShapeTrack, Track, Transform, Values};
    use glam::{Quat, Vec3};

    fn animation(name: &str, seconds: f32, changes: &[(u8, u8)]) -> Animation {
        let times = vec![0.0, seconds];
        let track = |&(bone, kind): &(u8, u8)| Track {
            bone,
            step: false,
            times: times.clone(),
            values: match kind {
                0 => Values::Position(vec![Vec3::ZERO, Vec3::X]),
                1 => Values::Rotation(vec![Quat::IDENTITY; 2]),
                _ => Values::Scale(vec![Vec3::ONE; 2]),
            },
        };
        Animation {
            name: name.into(),
            repeats: false,
            events: Vec::new(),
            tracks: changes.iter().map(track).collect(),
            shapes: Vec::new(),
            looks: Vec::new(),
        }
    }

    fn skeleton(animations: Vec<Animation>) -> Skeleton {
        let mut skeleton = Skeleton::still();
        skeleton.bones.push(Bone {
            name: "second".into(),
            rest: Transform {
                position: Vec3::Y,
                ..Transform::NONE
            },
            ..skeleton.bones[0].clone()
        });
        let shape = |name: &str| crate::Shape {
            name: name.into(),
            rest: 0.0,
        };
        skeleton.shapes = vec![shape("a"), shape("b")];
        skeleton.animations = animations;
        skeleton.check().unwrap();
        skeleton
    }

    fn with_shape(mut animation: Animation, shape: u32) -> Animation {
        animation.shapes.push(ShapeTrack {
            shape,
            step: false,
            times: vec![0.0, 1.0],
            weights: vec![0.0, 1.0],
        });
        animation
    }

    #[test]
    fn all_animations_play_unless_two_change_the_same_thing() {
        let plays = |animations: &[Animation]| Motion::all(&skeleton(animations.into())).is_some();
        let walk = animation("walk", 1.0, &[(0, 1), (1, 1)]);
        assert!(!plays(&[]));
        assert!(plays(std::slice::from_ref(&walk)));
        assert!(!plays(&[walk.clone(), animation("run", 1.0, &[(1, 1)])]));
        // Another bone, or another part of the same one.
        let fans = [
            animation("left", 1.0, &[(0, 1)]),
            animation("right", 2.0, &[(1, 1)]),
            animation("slide", 3.0, &[(0, 0), (1, 0)]),
            animation("grow", 3.0, &[(0, 2)]),
        ];
        assert!(plays(&fans));
        let nothing = animation("nothing", 1.0, &[]);
        let smile = with_shape(animation("smile", 1.0, &[]), 0);
        let mut other = with_shape(walk.clone(), 1);
        assert!(plays(&[smile.clone(), other.clone(), nothing]));
        other.shapes[0].shape = 0;
        assert!(!plays(&[smile, other]));
    }

    #[test]
    fn each_animation_repeats_after_its_own_time() {
        let skeleton = skeleton(vec![
            animation("a", 2.0, &[(0, 0)]),
            animation("b", 3.0, &[(1, 0)]),
        ]);
        let motion = Motion::all(&skeleton).unwrap();
        let x = |motion: &Motion, seconds: f64| {
            let pose = motion.pose(&skeleton, seconds);
            [0, 1].map(|bone| pose.bones[bone].position.x)
        };
        assert_eq!(x(&motion, 0.0), [0.0, 0.0]);
        assert_eq!(x(&motion, 1.5), [0.75, 0.5]);
        assert_eq!(x(&motion, 4.5), [0.25, 0.5]);
        // After a week, too.
        assert_eq!(x(&motion, 604_801.5), [0.75, 0.5]);
        let only = Motion::named(&skeleton, "b").unwrap();
        assert_eq!(x(&only, 4.5), [0.0, 0.5]);
        assert_eq!(only.pose(&skeleton, 4.5).bones[0], Transform::NONE);
        assert_eq!(Motion::named(&skeleton, "c"), None);
    }

    #[test]
    fn an_animation_of_one_moment_is_a_pose_that_stays() {
        let mut pose = animation("pose", 1.0, &[(0, 0)]);
        pose.tracks[0].times = vec![0.0];
        pose.tracks[0].values = Values::Position(vec![Vec3::Z]);
        let skeleton = skeleton(vec![pose]);
        let motion = Motion::all(&skeleton).unwrap();
        assert!(!motion.is_moving(&skeleton));
        assert_eq!(motion.pose(&skeleton, 7.0).bones[0].position, Vec3::Z);
    }
}
