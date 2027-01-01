// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Other shapes that the points of a model can take, such as a smile. In Blender,
//! these are shape keys. The recorded frames of a cloth are the same.

use glam::{Mat4, Vec3};

use crate::model::{normals, within};
use crate::rest::Rest;
use crate::skeleton::moment;
use crate::{Mistake, Model, Point, Skeleton};

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// Unique in its skeleton.
    pub name: String,
    /// How much of it shows while no animation moves it: 0 is nothing, and 1 is
    /// all of it.
    pub rest: f32,
}

/// How far a shape moves one point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Offset {
    /// Its position in `Mesh::points`.
    pub point: u32,
    pub position: [f32; 3],
    /// Added to the normal, which gets a length of 1 again afterwards.
    pub normal: [f32; 3],
}

/// How much of a shape shows during an animation.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeTrack {
    /// Which of `Skeleton::shapes` it is.
    pub shape: u32,
    /// Each weight stays until the next one, instead of slowly becoming it.
    pub step: bool,
    /// In seconds from the start of the animation, one for each weight.
    pub times: Vec<f32>,
    pub weights: Vec<f32>,
}

const OFFSET_BYTES: usize = 28;

impl Offset {
    /// What this is after `Point::moved` moved the point. `on` is the point before.
    pub fn moved(&self, on: &Point, by: &Mat4) -> Self {
        let normals = normals(by);
        let length = (normals * Vec3::from(on.normal)).length();
        let normal = normals * Vec3::from(self.normal) / length;
        Self {
            point: self.point,
            position: by.transform_vector3(self.position.into()).into(),
            normal: if length > 0.0 { normal } else { Vec3::ZERO }.into(),
        }
    }

    /// Programs write tiny ones for points that a shape doesn't move.
    pub fn is_visible(&self) -> bool {
        // A thousandth of a millimetre, and a hundredth of a degree. Also those
        // that are not numbers, which are refused later.
        !within(&self.position, 1e-6) || !within(&self.normal, 1e-4)
    }

    pub(crate) fn encode(&self, bytes: &mut Vec<u8>) {
        bytes.extend(self.point.to_le_bytes());
        let numbers = [self.position, self.normal];
        bytes.extend(numbers.as_flattened().iter().flat_map(|n| n.to_le_bytes()));
    }

    pub(crate) fn decode_all(rest: &mut Rest) -> Result<Vec<Self>, String> {
        let count = rest.number()?;
        let offsets = rest.take(count, OFFSET_BYTES)?.as_chunks::<OFFSET_BYTES>();
        let offsets = offsets.0.iter().map(|bytes| {
            let [point, numbers @ ..] = *bytes.as_chunks::<4>().0.as_array::<7>().unwrap();
            let [x, y, z, nx, ny, nz] = numbers.map(f32::from_le_bytes);
            Self {
                point: u32::from_le_bytes(point),
                position: [x, y, z],
                normal: [nx, ny, nz],
            }
        });
        Ok(offsets.collect())
    }

    /// Of one shape in a mesh with this many points.
    pub(crate) fn check_all(offsets: &[Self], points: usize) -> Result<(), Mistake> {
        if !offsets.is_sorted_by(|a, b| a.point < b.point)
            || offsets.last().is_some_and(|o| o.point as usize >= points)
        {
            return Err("has a shape key that does not fit its points".into());
        }
        // From one side of the largest model to the other.
        let max = 2.0 * Model::MAX_POSITION;
        let allowed = |o: &Self| within(&o.position, max) && within(&o.normal, max);
        match offsets.iter().all(allowed) {
            true => Ok(()),
            false => Err(Mistake::with_fix(
                format!("has a shape key that moves points further than {max} metres"),
                "check its scale and its place",
            )),
        }
    }
}

impl ShapeTrack {
    /// The weight after that many seconds.
    pub fn at(&self, seconds: f32) -> f32 {
        let (from, to, share) = moment(&self.times, self.step, seconds);
        let (from, to) = (self.weights[from], self.weights[to]);
        from + (to - from) * share
    }

    pub(crate) fn check(&self, shapes: usize) -> Result<(), Mistake> {
        if self.shape as usize >= shapes {
            return Err("has an animation of a shape key that does not exist".into());
        }
        check_weights(&self.weights)?;
        crate::skeleton::check_times(&self.times, self.weights.len())
    }
}

pub(crate) fn check_weights(weights: &[f32]) -> Result<(), Mistake> {
    let max = Skeleton::MAX_WEIGHT;
    match within(weights, max) {
        true => Ok(()),
        false => Err(Mistake::with_fix(
            format!("has a shape key with a value that is not between -{max} and {max}"),
            "keep its value between 0 and 1",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Animation, Asset, Event, Mesh, Pose, Skin};
    use glam::Quat;

    /// The placeholder on one bone, with a shape that lifts its first point and
    /// one that moves the second to the side.
    fn with_shapes() -> Model {
        let mut model = Model::placeholder();
        model.limit(4);
        let shape = |name: &str, rest| Shape {
            name: name.into(),
            rest,
        };
        let track = |shape, step, weights: [f32; 2]| ShapeTrack {
            shape,
            step,
            times: vec![0.0, 2.0],
            weights: weights.into(),
        };
        let mut skeleton = Skeleton::still();
        skeleton.shapes = vec![shape("up", 0.0), shape("side", 0.5)];
        skeleton.animations = vec![Animation {
            name: "grow".into(),
            repeats: true,
            events: vec![Event {
                at: 0.5,
                name: "pop".into(),
            }],
            tracks: Vec::new(),
            shapes: vec![track(0, false, [0.0, 1.0])],
            looks: Vec::new(),
        }];
        model.skeleton = Some(skeleton);
        let offset = |point, position| Offset {
            point,
            position,
            normal: [0.0; 3],
        };
        let mesh = &mut model.meshes[0];
        mesh.skins = vec![Skin::one(0); mesh.points.len()];
        mesh.shapes = vec![
            vec![offset(0, [0.0, 0.0, 1.0])],
            vec![offset(1, [2.0, 0.0, 0.0])],
        ];
        Model::new(model.meshes, model.textures, model.skeleton).unwrap()
    }

    fn moved(mesh: &Mesh, points: &[Point]) -> [Vec3; 2] {
        let at = |i: usize| Vec3::from(points[i].position) - Vec3::from(mesh.points[i].position);
        [at(0), at(1)]
    }

    #[test]
    fn shapes_move_points_before_bones_do() {
        let model = with_shapes();
        let (mesh, skeleton) = (&model.meshes[0], model.skeleton.as_ref().unwrap());
        let pose = skeleton.pose(None, 0.0);
        assert_eq!(pose.shapes(), [0.0, 0.5]);
        let still = [Vec3::ZERO, Vec3::X];
        assert_eq!(moved(mesh, &mesh.shaped(pose.shapes())), still);
        let animation = &skeleton.animations[0];
        assert_eq!(animation.seconds(), 2.0);
        for (seconds, up) in [(-1.0, 0.0), (0.5, 0.25), (2.0, 1.0), (9.0, 1.0)] {
            let pose = skeleton.pose(Some(animation), seconds);
            let shaped = mesh.shaped(pose.shapes());
            assert_eq!(moved(mesh, &shaped), [Vec3::Z * up, Vec3::X], "{seconds}");
            let turn = Mat4::from_quat(Quat::from_rotation_x(1.0));
            let expected: Vec<_> = shaped.iter().map(|point| point.moved(&turn)).collect();
            assert_eq!(mesh.bent(&[turn], pose.shapes()), expected);
        }
        let mut step = skeleton.clone();
        step.animations[0].shapes[0].step = true;
        assert_eq!(step.pose(step.animations.first(), 1.9).shapes()[0], 0.0);
    }

    #[test]
    fn a_normal_leans_towards_that_of_the_shape() {
        let mut model = with_shapes();
        let mesh = &mut model.meshes[0];
        // The first points look along -X.
        mesh.shapes[0][0].normal = [1.0, 1.0, 0.0];
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let normal = Vec3::from(mesh.shaped(&[0.5])[0].normal);
        assert!(normal.distance(Vec3::new(-half, half, 0.0)) < 1e-6);
        // Without a direction of its own, it stays as it was.
        let before = std::mem::replace(&mut mesh.shapes[0][0].normal, [2.0, 1e-21, 0.0]);
        assert_eq!(mesh.shaped(&[0.5])[0].normal, [-1.0, 0.0, 0.0]);
        mesh.shapes[0][0].normal = before;
        // Whatever moves both first, the result is the same.
        let by = Mat4::from_scale_rotation_translation(
            Vec3::new(-2.0, 1.0, 0.3),
            Quat::from_rotation_y(1.0),
            Vec3::ONE,
        );
        let after = mesh.shaped(&[0.5])[0].moved(&by);
        let offset = mesh.shapes[0][0].moved(&mesh.points[0], &by);
        mesh.points[0] = mesh.points[0].moved(&by);
        mesh.shapes[0][0] = offset;
        let before = mesh.shaped(&[0.5])[0];
        let off = |a: [f32; 3], b: [f32; 3]| Vec3::from(a).distance(b.into());
        assert!(off(after.position, before.position) < 1e-6);
        assert!(off(after.normal, before.normal) < 1e-6);
    }

    #[test]
    fn an_action_keeps_the_shapes_that_it_does_not_move() {
        let skeleton = with_shapes().skeleton.unwrap();
        let body = Pose {
            shapes: vec![0.3, 0.7],
            ..skeleton.pose(None, 0.0)
        };
        let action = &skeleton.animations[0];
        let mut pose = skeleton.pose(Some(action), 2.0);
        pose.keep(&body, action, |_| true);
        assert_eq!(pose.shapes(), [1.0, 0.7]);
        pose.mix(&body, 0.5);
        assert_eq!(pose.shapes(), [0.65, 0.7]);
    }

    #[test]
    fn shared_animations_find_shapes_by_their_names() {
        let lender = with_shapes().skeleton.unwrap();
        let mut own = lender.clone();
        own.animations.clear();
        own.shapes.reverse();
        own.share(&lender).unwrap();
        assert_eq!(own.animations[0].shapes[0].shape, 1);
        assert!(own.animations[0].repeats);
        assert_eq!(own.animations[0].events, lender.animations[0].events);
        own.animations.clear();
        own.shapes.truncate(1);
        own.share(&lender).unwrap();
        assert!(own.animations[0].shapes.is_empty());
    }

    #[test]
    fn an_engine_file_holds_shapes() {
        let model = with_shapes();
        let bytes = model.encode();
        assert_eq!(Model::decode(&bytes).as_ref(), Ok(&model));
        for end in 0..bytes.len() {
            assert!(Model::decode(&bytes[..end]).is_err(), "{end}");
        }
    }

    #[test]
    fn shapes_that_make_no_sense_are_refused() {
        type Damage = fn(&mut Mesh, &mut Skeleton);
        let cases: [(Damage, &str); 19] = [
            (|m, _| m.shapes.truncate(1), "does not fit"),
            (|_, s| s.shapes.truncate(1), "does not fit"),
            (|m, _| m.shapes[0][0].point = 24, "does not fit"),
            (|m, _| m.shapes[0].extend_from_within(..), "does not fit"),
            (|m, _| m.shapes[0][0].position[1] = 2001.0, "further"),
            (|m, _| m.shapes[0][0].normal[1] = f32::NAN, "further"),
            (|_, s| s.shapes[0].name = "side".into(), "two shape keys"),
            (|_, s| s.shapes[0].rest = f32::NAN, "between -10 and 10"),
            (
                |m, s| {
                    s.shapes = vec![s.shapes[0].clone(); 513];
                    m.shapes = vec![Vec::new(); 513];
                },
                "than 512 shape keys",
            ),
            (|_, s| s.animations[0].shapes[0].shape = 2, "does not exist"),
            (
                |_, s| s.animations[0].shapes[0].weights[1] = 11.0,
                "between",
            ),
            (
                |_, s| s.animations[0].shapes[0].weights.push(1.0),
                "a time for",
            ),
            (|_, s| s.animations[0].shapes[0].times[1] = 0.0, "order"),
            (
                |_, s| s.animations[0].shapes.extend_from_within(..),
                "two ways",
            ),
            (|_, s| s.animations[0].events[0].at = -1.0, "a moment"),
            (|_, s| s.animations[0].events[0].at = f32::NAN, "a moment"),
            (|_, s| s.animations[0].events[0].name.clear(), "a name"),
            (
                |_, s| s.animations[0].events = vec![s.animations[0].events[0].clone(); 257],
                "than 256 events",
            ),
            (
                |_, s| {
                    let track = &mut s.animations[0].shapes[0];
                    track.times = (0..250_001).map(|n| n as f32 / 100.0).collect();
                    track.weights = vec![0.0; 250_001];
                },
                "500000 values",
            ),
        ];
        for (damage, expected) in cases {
            let mut model = with_shapes();
            damage(&mut model.meshes[0], model.skeleton.as_mut().unwrap());
            let bytes = model.encode();
            let error = Model::new(model.meshes, model.textures, model.skeleton).unwrap_err();
            assert!(error.message.contains(expected), "{error}");
            assert!(Model::decode(&bytes).is_err());
        }
        assert!(Model::check_offsets(Model::MAX_OFFSETS).is_ok());
        let error = Model::check_offsets(Model::MAX_OFFSETS + 1).unwrap_err();
        assert!(error.fix.unwrap().contains("cloth"));
    }
}
