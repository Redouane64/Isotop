// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Finds a box that a model stays in while it moves. It goes from each bone to its
//! parent: a box around all that follows a bone, wherever that is, is moved in every way
//! that the bone takes. So it holds for every mix of moments, and animations can repeat
//! after different times.

use glam::{Mat3, Mat4, Quat, Vec3, Vec4};

use crate::skeleton::turn;
use crate::{Animation, Mesh, Model, Motion, ShapeTrack, Skeleton, Skin, Values};

/// The most that a bone turns from one look at it to the next, in radians.
const MAX_TURN: f32 = 6.0 * std::f32::consts::PI / 180.0;
/// How often to look at each bone. One that turns more may point anywhere.
const MAX_LOOKS: usize = 10_000;
/// How many points of shapes to add up. Afterwards, all shapes may show at once.
const MAX_SHAPED: usize = 50_000_000;
/// No sizes or places of bones beyond this, and nothing that follows a bone, in metres.
/// Products of these still fit into an `f32`.
const MAX_BONE: f32 = 1e6;
const MAX_REACH: f32 = 1e9;

pub(crate) fn bounds(motion: &Motion, model: &Model) -> Option<[[f32; 3]; 2]> {
    let Some(skeleton) = &model.skeleton else {
        return Some(model.bounds());
    };
    let ways = ways(motion, skeleton);
    check(skeleton, &ways)?;
    let mut all: Vec<Option<Extent>> = vec![None; skeleton.bones.len()];
    let mut left = MAX_SHAPED;
    let shown = shown(motion, skeleton);
    for mesh in &model.meshes {
        let points = shaped(motion, skeleton, &shown, mesh, &mut left);
        for (around, skin) in points.into_iter().zip(&mesh.skins) {
            follow(skeleton, around, skin, &mut all);
        }
    }
    let mut whole: Option<Extent> = None;
    for (index, bone) in skeleton.bones.iter().enumerate().rev() {
        let Some(extent) = all[index].take() else {
            continue;
        };
        if extent.reach.is_nan() || extent.reach > MAX_REACH {
            return None;
        }
        let moved = ways[index].moved(extent);
        let parent = bone.parent.map(|parent| &mut all[usize::from(parent)]);
        join(parent.unwrap_or(&mut whole), moved);
    }
    let Extent { around, reach } = whole?;
    // Numbers are rounded.
    let more = Vec3::splat(0.001 + reach * 1e-4);
    let (min, max) = (around.min - more, around.max + more);
    (min.is_finite() && max.is_finite()).then(|| [min.into(), max.into()])
}

/// A box, which can be a single point.
#[derive(Clone, Copy, Debug)]
struct Around {
    min: Vec3,
    max: Vec3,
}

impl Around {
    fn point(at: Vec3) -> Self {
        Self { min: at, max: at }
    }

    fn all(points: impl IntoIterator<Item = Vec3>) -> Option<Self> {
        let points = points.into_iter().map(Self::point);
        points.reduce(|a, b| a.with(&b))
    }

    fn cube(reach: f32) -> Self {
        Self {
            min: Vec3::splat(-reach),
            max: Vec3::splat(reach),
        }
    }

    fn with(&self, other: &Self) -> Self {
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    fn within(&self, other: &Self) -> Self {
        Self {
            min: self.min.max(other.min),
            max: self.max.min(other.max),
        }
    }

    /// Where a sum is, of something in each of them.
    fn plus(&self, other: &Self) -> Self {
        Self {
            min: self.min + other.min,
            max: self.max + other.max,
        }
    }

    /// The same for a product along each axis.
    fn times(&self, other: &Self) -> Self {
        let ends = [
            self.min * other.min,
            self.min * other.max,
            self.max * other.min,
            self.max * other.max,
        ];
        Self {
            min: ends.into_iter().fold(Vec3::MAX, Vec3::min),
            max: ends.into_iter().fold(Vec3::MIN, Vec3::max),
        }
    }

    fn turned(&self, by: Mat3) -> Self {
        let (middle, half) = (
            by * ((self.min + self.max) / 2.0),
            (self.max - self.min) / 2.0,
        );
        let half = by.x_axis.abs() * half.x + by.y_axis.abs() * half.y + by.z_axis.abs() * half.z;
        Self {
            min: middle - half,
            max: middle + half,
        }
    }

    /// The farthest corner from the origin along each axis.
    fn farthest(&self) -> Vec3 {
        self.min.abs().max(self.max.abs())
    }
}

/// What follows a bone, seen from there, at any time.
#[derive(Clone, Copy, Debug)]
struct Extent {
    around: Around,
    /// How far all of it stays from the bone, however that turns. So a long tail doesn't
    /// get a larger box with each of its bones.
    reach: f32,
}

fn join(to: &mut Option<Extent>, new: Extent) {
    *to = Some(match to {
        Some(old) => Extent {
            around: old.around.with(&new.around),
            reach: old.reach.max(new.reach),
        },
        None => new,
    });
}

/// Every way that a bone takes, seen from its parent.
struct Ways<'a> {
    positions: Around,
    turns: &'a [Quat],
    /// Whether it jumps from one of `turns` to the next.
    jumps: bool,
    scales: Around,
}

impl Ways<'_> {
    /// First makes what follows the bone larger, then turns it, then moves it.
    fn moved(&self, extent: Extent) -> Extent {
        let scaled = extent.around.times(&self.scales);
        let reach = extent.reach * self.scales.farthest().max_element();
        let turned = self.turned(&scaled, reach).within(&Around::cube(reach));
        Extent {
            around: turned.plus(&self.positions),
            reach: reach + self.positions.farthest().length(),
        }
    }

    fn turned(&self, around: &Around, reach: f32) -> Around {
        let look = |turn: Quat| around.turned(Mat3::from_quat(turn.normalize()));
        let mut found = look(self.turns[0]);
        let (mut largest, mut left) = (0.0f32, MAX_LOOKS);
        for pair in self.turns.windows(2) {
            let (from, to) = (pair[0], pair[1]);
            let dot = from.normalize().dot(to.normalize()).abs();
            let angle = if self.jumps {
                0.0
            } else {
                2.0 * dot.min(1.0).acos()
            };
            let looks = (angle / MAX_TURN).ceil().max(1.0);
            let Some(rest) = left.checked_sub(looks as usize) else {
                return Around::cube(reach);
            };
            left = rest;
            largest = largest.max(angle / looks);
            for i in 1..=looks as usize {
                found = found.with(&look(turn(from, to, i as f32 / looks)));
            }
        }
        // Between two looks, a point goes along an arc, and this is how far it leaves the
        // straight line. Twice that, because the steps are not quite even.
        let more = Vec3::splat(2.0 * reach * (1.0 - (largest / 2.0).cos()));
        Around {
            min: found.min - more,
            max: found.max + more,
        }
    }
}

/// Those of each bone. What no animation changes stays at rest.
fn ways<'a>(motion: &Motion, skeleton: &'a Skeleton) -> Vec<Ways<'a>> {
    let bones = skeleton.bones.iter().map(|bone| Ways {
        positions: Around::point(bone.rest.position),
        turns: std::slice::from_ref(&bone.rest.rotation),
        jumps: false,
        scales: Around::point(bone.rest.scale),
    });
    let mut ways: Vec<Ways> = bones.collect();
    for track in motion.animations(skeleton).flat_map(|a| &a.tracks) {
        let way = &mut ways[usize::from(track.bone)];
        // Between two times, a place or a size is on the straight line.
        let all = |values: &[Vec3], rest| Around::all(values.iter().copied()).unwrap_or(rest);
        match &track.values {
            Values::Position(values) => way.positions = all(values, way.positions),
            Values::Scale(values) => way.scales = all(values, way.scales),
            Values::Rotation(values) if !values.is_empty() => {
                (way.turns, way.jumps) = (values, track.step);
            }
            Values::Rotation(_) => {}
        }
    }
    ways
}

/// `None` if the matrix of a bone makes no sense or could have numbers that are too large,
/// also of one that no point follows, because renderers calculate with all of them.
fn check(skeleton: &Skeleton, ways: &[Ways]) -> Option<()> {
    let mut all: Vec<(f32, f32)> = Vec::with_capacity(ways.len());
    for (bone, ways) in skeleton.bones.iter().zip(ways) {
        let parent = bone.parent.map(|parent| all[usize::from(parent)]);
        let (far, size) = parent.unwrap_or((0.0, 1.0));
        let far = far + size * ways.positions.farthest().length();
        let size = size * ways.scales.farthest().max_element();
        let to_bone = bone.to_bone.to_cols_array();
        let is_small = |n: f32| n.abs() <= MAX_BONE;
        // Others bend space, which no program needs here.
        let is_plain = bone.to_bone.row(3) == Vec4::W;
        if !is_plain || !is_small(far) || !is_small(size) || !to_bone.into_iter().all(is_small) {
            return None;
        }
        all.push((far, size));
    }
    Some(())
}

/// Adds a point, which a shape can move within a box, to all bones that it follows. Where
/// it is in the end is between where each of them alone would move it.
fn follow(skeleton: &Skeleton, around: Around, skin: &Skin, all: &mut [Option<Extent>]) {
    for (bone, weight) in skin.bones.into_iter().zip(skin.weights) {
        if weight > 0 {
            let bone = usize::from(bone);
            let to_bone: &Mat4 = &skeleton.bones[bone].to_bone;
            let origin = Around::point(to_bone.w_axis.truncate());
            let around = around.turned(Mat3::from_mat4(*to_bone)).plus(&origin);
            let reach = around.farthest().length();
            join(&mut all[bone], Extent { around, reach });
        }
    }
}

/// For each time of an animation at which a shape has a weight, those that show, and how
/// much. Between two times, all weights change evenly.
type Shown<'a> = (&'a Animation, Vec<Vec<(usize, f32)>>);

fn shown<'a>(motion: &Motion, skeleton: &'a Skeleton) -> Vec<Shown<'a>> {
    let animations = motion.animations(skeleton);
    let animations = animations.filter(|animation| !animation.shapes.is_empty());
    let all = animations.map(|animation| {
        let at = |seconds: f32| {
            let weights = animation.shapes.iter();
            let weights = weights.map(|track| (track.shape as usize, track.at(seconds)));
            weights.filter(|(_, weight)| *weight != 0.0).collect()
        };
        (
            animation,
            animation.shape_times().into_iter().map(at).collect(),
        )
    });
    all.collect()
}

/// Where shapes can move each point of a mesh, before any bone does. `left` is how much
/// time there is for it.
fn shaped(
    motion: &Motion,
    skeleton: &Skeleton,
    shown: &[Shown],
    mesh: &Mesh,
    left: &mut usize,
) -> Vec<Around> {
    let mut weights = skeleton.resting_shapes();
    for track in motion.animations(skeleton).flat_map(|a| &a.shapes) {
        weights[track.shape as usize] = 0.0;
    }
    let points = mesh.shaped(&weights).into_iter();
    let mut points: Vec<_> = points.map(|p| Around::point(p.position.into())).collect();
    for (animation, moments) in shown {
        let moved = |track: &ShapeTrack| !mesh.shapes[track.shape as usize].is_empty();
        if !animation.shapes.iter().any(moved) {
            continue;
        }
        let count = |shape: usize| mesh.shapes[shape].len();
        let cost = moments.iter().map(|weights| {
            let shapes = weights.iter().map(|(shape, _)| count(*shape));
            points.len() + shapes.sum::<usize>()
        });
        // One weight that jumps while another one changes evenly has more extremes than
        // those at the times.
        let first = &animation.shapes[0];
        let is_alike = animation
            .shapes
            .iter()
            .all(|track| track.step == first.step);
        let rest = left.checked_sub(cost.sum()).filter(|_| is_alike);
        let offsets = match rest {
            Some(rest) => {
                *left = rest;
                together(mesh, moments)
            }
            None => apart(mesh, animation),
        };
        for (point, offset) in points.iter_mut().zip(offsets) {
            *point = point.plus(&offset);
        }
    }
    points
}

/// How far an animation moves each point.
fn together(mesh: &Mesh, moments: &[Vec<(usize, f32)>]) -> Vec<Around> {
    let mut all: Vec<Option<Around>> = vec![None; mesh.points.len()];
    let mut offsets = vec![Vec3::ZERO; mesh.points.len()];
    for weights in moments {
        offsets.fill(Vec3::ZERO);
        for &(shape, weight) in weights {
            for offset in &mesh.shapes[shape] {
                offsets[offset.point as usize] += Vec3::from(offset.position) * weight;
            }
        }
        for (all, offset) in all.iter_mut().zip(&offsets) {
            let new = Around::point(*offset);
            *all = Some(all.map_or(new, |all| all.with(&new)));
        }
    }
    let nowhere = Around::point(Vec3::ZERO);
    all.into_iter().map(|all| all.unwrap_or(nowhere)).collect()
}

/// The same, as if each shape had its weights at other times than the others. This is
/// quick, and often far too much.
fn apart(mesh: &Mesh, animation: &Animation) -> Vec<Around> {
    let mut all = vec![Around::point(Vec3::ZERO); mesh.points.len()];
    for track in &animation.shapes {
        let weights = track.weights.iter().map(|weight| Vec3::splat(*weight));
        let Some(weights) = Around::all(weights) else {
            continue;
        };
        for offset in &mesh.shapes[track.shape as usize] {
            let all = &mut all[offset.point as usize];
            *all = all.plus(&Around::point(offset.position.into()).times(&weights));
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Asset, Bone, Offset, Shape, Track, Transform};

    /// A chain of bones, each a metre above the last one, with the placeholder on each.
    fn chain(bones: usize) -> Model {
        let mut model = Model::placeholder();
        model.limit(4);
        let mut skeleton = Skeleton::still();
        skeleton.bones = (0..bones)
            .map(|i| Bone {
                name: i.to_string(),
                parent: i.checked_sub(1).map(|parent| parent as u8),
                rest: Transform {
                    position: if i > 0 { Vec3::Z } else { Vec3::ZERO },
                    ..Transform::NONE
                },
                to_bone: Mat4::from_translation(Vec3::NEG_Z * i as f32),
            })
            .collect();
        let mut mesh = model.meshes.remove(0);
        let cube = std::mem::take(&mut mesh.points);
        let triangles = std::mem::take(&mut mesh.triangles);
        for bone in 0..bones {
            let first = mesh.points.len() as u32;
            let (next, count) = ((bone + 1).min(bones - 1) as u8, cube.len());
            mesh.points.extend(cube.iter().map(|point| {
                let mut point = *point;
                point.position[2] += bone as f32;
                point
            }));
            let skin = Skin {
                bones: [bone as u8, next, 0, 0],
                weights: [40_000, Skin::WHOLE - 40_000, 0, 0],
            };
            mesh.skins.extend(vec![skin; count]);
            let moved = triangles.iter().map(|t| t.map(|corner| corner + first));
            mesh.triangles.extend(moved);
        }
        Model::new(vec![mesh], model.textures, Some(skeleton)).unwrap()
    }

    fn animation(name: &str, tracks: Vec<Track>, shapes: Vec<ShapeTrack>) -> Animation {
        Animation {
            name: name.into(),
            repeats: true,
            events: Vec::new(),
            tracks,
            shapes,
            looks: Vec::new(),
        }
    }

    fn track(bone: u8, times: &[f32], values: Values) -> Track {
        Track {
            bone,
            step: false,
            times: times.into(),
            values,
        }
    }

    /// Looks at many moments. Returns the smallest box around what it sees.
    #[track_caller]
    fn assert_holds(model: &Model) -> (Around, Around) {
        let skeleton = model.skeleton.as_ref().unwrap();
        let motion = Motion::all(skeleton).unwrap();
        let [min, max] = motion.bounds(model).unwrap().map(Vec3::from);
        let mut seen: Option<Around> = None;
        for i in 0..2000 {
            let pose = motion.pose(skeleton, f64::from(i) * 0.0373);
            for mesh in &model.meshes {
                let points = mesh.bent(&pose.matrices(skeleton), pose.shapes());
                let new = Around::all(points.into_iter().map(|p| p.position.into())).unwrap();
                seen = Some(seen.map_or(new, |seen| seen.with(&new)));
            }
        }
        let seen = seen.unwrap();
        assert!(seen.min.cmpge(min).all(), "{} {min}", seen.min);
        assert!(seen.max.cmple(max).all(), "{} {max}", seen.max);
        (Around { min, max }, seen)
    }

    fn with(model: &Model, animations: Vec<Animation>) -> Model {
        let mut skeleton = model.skeleton.clone().unwrap();
        skeleton.animations = animations;
        Model::new(model.meshes.clone(), model.textures.clone(), Some(skeleton)).unwrap()
    }

    #[test]
    fn a_bone_that_turns_far_between_two_keys_stays_in_the_box() {
        let half = Quat::from_rotation_y(3.0);
        let swing = track(0, &[0.0, 5.0], Values::Rotation(vec![Quat::IDENTITY, half]));
        let model = with(&chain(3), vec![animation("swing", vec![swing], Vec::new())]);
        let (found, seen) = assert_holds(&model);
        // At both keys, it is near the line of X = 0.
        assert!(seen.max.x > 2.9 && found.max.x < 3.5, "{found:?} {seen:?}");
    }

    #[test]
    fn animations_of_different_lengths_meet_in_every_way() {
        let turns = |angle: f32| {
            let turn = [0.0, angle, -angle, 0.0].map(Quat::from_rotation_x);
            Values::Rotation(turn.into())
        };
        let first = track(0, &[0.0, 1.0, 2.0, 3.0], turns(1.5));
        let second = track(1, &[0.0, 1.7, 2.9, 3.7], turns(2.0));
        let sizes = Values::Scale(vec![Vec3::ONE, Vec3::new(1.0, -2.0, 0.5)]);
        let places = Values::Position(vec![Vec3::Z, Vec3::new(0.0, 1.0, 2.0)]);
        let third = track(1, &[0.1, 1.3], sizes);
        let last = track(2, &[0.0, 2.3], places);
        let model = with(
            &chain(4),
            vec![
                animation("a", vec![first], Vec::new()),
                animation("b", vec![second], Vec::new()),
                animation("c", vec![third, last], Vec::new()),
            ],
        );
        assert_holds(&model);
    }

    #[test]
    fn a_long_tail_does_not_get_a_box_that_grows_with_each_bone() {
        let turns = |bone| {
            let turns = vec![
                Quat::IDENTITY,
                Quat::from_euler(glam::EulerRot::XYZ, 0.4, 0.5, 0.6),
            ];
            track(
                bone,
                &[0.0, 1.0 + f32::from(bone) / 9.0],
                Values::Rotation(turns),
            )
        };
        let model = with(
            &chain(40),
            vec![animation("wave", (0..40).map(turns).collect(), Vec::new())],
        );
        let (found, _) = assert_holds(&model);
        assert!(found.max.max_element() < 45.0, "{found:?}");
    }

    #[test]
    fn shapes_move_the_box_as_far_as_they_show_at_once() {
        let mut model = chain(1);
        let mesh = &mut model.meshes[0];
        let moved = |way: Vec3| {
            let count = mesh.points.len() as u32;
            let offset = |point| Offset {
                point,
                position: way.into(),
                normal: [0.0; 3],
            };
            (0..count).map(offset).collect::<Vec<_>>()
        };
        mesh.shapes = vec![moved(Vec3::X * 3.0), moved(Vec3::X * 3.0), moved(Vec3::Y)];
        let skeleton = model.skeleton.as_mut().unwrap();
        skeleton.shapes = ["a", "b", "c"]
            .map(|name| Shape {
                name: name.into(),
                rest: 1.0,
            })
            .into();
        let shape = |shape, weights: [f32; 3]| ShapeTrack {
            shape,
            step: false,
            times: vec![0.0, 1.0, 2.0],
            weights: weights.into(),
        };
        // One fades into the other, as the pictures of a cloth do.
        let fade = vec![shape(0, [0.0, 1.0, 0.0]), shape(1, [1.0, 0.0, 1.0])];
        let fading = with(&model, vec![animation("fade", Vec::new(), fade.clone())]);
        let (found, seen) = assert_holds(&fading);
        assert!(found.max.distance(seen.max) < 0.01, "{found:?} {seen:?}");
        assert!(found.min.distance(seen.min) < 0.01, "{found:?} {seen:?}");
        // One that jumps can show together with the most of the other.
        let mut jumping = fade;
        jumping[0].step = true;
        let (found, _) = assert_holds(&with(&model, vec![animation("x", Vec::new(), jumping)]));
        assert!(found.max.x > 5.9, "{found:?}");
    }

    #[test]
    fn numbers_that_are_too_large_give_no_box() {
        let scales = |size: f32| Values::Scale(vec![Vec3::ONE, Vec3::splat(size)]);
        let found = |size: f32, bones: u8| {
            let tracks = (0..bones).map(|bone| track(bone, &[0.0, 1.0], scales(size)));
            let model = with(
                &chain(9),
                vec![animation("grow", tracks.collect(), Vec::new())],
            );
            let skeleton = model.skeleton.as_ref().unwrap();
            Motion::all(skeleton).unwrap().bounds(&model)
        };
        assert!(found(2.0, 9).is_some());
        assert_eq!(found(f32::MAX, 1), None);
        // Each is small enough.
        assert_eq!(found(1e5, 9), None);
    }

    #[test]
    fn a_bone_that_turns_all_the_time_may_point_anywhere() {
        let count = 20_000;
        let times: Vec<f32> = (0..count).map(|i| i as f32 / 100.0).collect();
        let turns = (0..count).map(|i| Quat::from_rotation_y(i as f32 * 2.0));
        let track = track(0, &times, Values::Rotation(turns.collect()));
        let model = with(&chain(2), vec![animation("spin", vec![track], Vec::new())]);
        let (found, _) = assert_holds(&model);
        assert!(
            found.max.y > 1.9 && found.max.max_element() < 2.5,
            "{found:?}"
        );
    }
}
