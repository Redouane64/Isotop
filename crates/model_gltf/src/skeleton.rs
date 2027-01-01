// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Bones, the points that follow them, and animations.

use std::collections::{HashMap, HashSet};

use assets::{
    Animation, Attachment, Bone, Event, Mistake, Skeleton, Skin, Track, Transform, Values,
};
use glam::{Mat4, Quat, Vec3, Vec4};
use serde::{Deserialize, Serialize};

use crate::file::{self, EXPORT_AGAIN, Elements, F32, File, Node, Primitive, U8, U16, get};
use crate::shapes::Shapes;

/// How far numbers may be off that should be the same, compared with their size.
const ROUNDING: f32 = 1e-3;
/// Each names four bones for every point.
const MAX_SETS: usize = 4;

/// What was found of a skeleton while walking through the objects.
#[derive(Default)]
pub struct Rig {
    pub bones: Vec<Bone>,
    pub attachments: Vec<Attachment>,
    /// Which bone an object in the file is.
    nodes: HashMap<usize, u8>,
    /// Between each bone and its parent, or the world. The file keeps bones where
    /// these objects see them.
    between: Vec<Transform>,
    /// Where each bone is in the world.
    places: Vec<Mat4>,
    /// Of the skins read so far: where their points go, and their bones.
    skins: HashMap<usize, (Mat4, Vec<u8>)>,
    /// The bones of those skins.
    bound: HashSet<u8>,
}

/// What the points of an object follow.
pub enum Follow<'a> {
    /// The model has no bones.
    Nothing,
    One(u8),
    /// The numbers in the file refer to these.
    Bones(&'a [u8]),
}

impl Rig {
    /// `between` and `place` are from its parent bone and from the world.
    pub fn add(
        &mut self,
        index: usize,
        node: &Node,
        parent: Option<u8>,
        between: Mat4,
        place: Mat4,
    ) -> Result<u8, Mistake> {
        Skeleton::check_bones(self.bones.len() + 1)?;
        let bone = self.bones.len() as u8;
        let between = split(between)?;
        // Otherwise, bones would become slanted when they turn.
        let even = (between.scale - between.scale.x).abs().max_element();
        if even > between.scale.x * ROUNDING {
            return Err(Mistake::with_fix(
                "has a skeleton that is stretched or mirrored",
                "apply its scale in Blender (Object > Apply > Scale), and export the model again",
            ));
        }
        let own = transform(node)?;
        self.bones.push(Bone {
            name: file::name_or(node.name.as_deref(), "bone", index),
            parent,
            rest: Transform {
                position: moved(&between, own.position),
                rotation: between.rotation * own.rotation,
                scale: between.scale * own.scale,
            },
            to_bone: place.inverse(),
        });
        self.nodes.insert(index, bone);
        self.between.push(between);
        self.places.push(place);
        Ok(bone)
    }

    /// `within` is from the bone that the empty hangs on.
    pub fn attach(
        &mut self,
        index: usize,
        node: &Node,
        bone: u8,
        within: Mat4,
    ) -> Result<(), Mistake> {
        Skeleton::check_attachments(self.attachments.len() + 1)?;
        self.attachments.push(Attachment {
            name: file::name_or(node.name.as_deref(), "point", index),
            bone,
            place: split(within)?,
        });
        Ok(())
    }

    /// Finds out where bones are, seen from the points of a skin.
    pub fn read_skin(&mut self, file: &File, index: usize) -> Result<(), Mistake> {
        if self.skins.contains_key(&index) {
            return Ok(());
        }
        let skin = get(&file.document.skins, index, "a skeleton")?;
        Skeleton::check_bones(skin.joints.len())?;
        let bones = skin
            .joints
            .iter()
            .map(|joint| self.nodes.get(joint).copied());
        let bones: Option<Vec<u8>> = bones.collect();
        let bones = bones.ok_or("has a skeleton with a bone that is not in its scene")?;
        let from_points = skin.inverse_bind_matrices;
        let from_points = from_points.map(|index| file.elements(index, "MAT4", &[F32]));
        let from_points = from_points.transpose()?;
        let from_points = |at| match &from_points {
            Some(matrices) => Ok(Mat4::from_cols_array(&matrices.floats(at)?)),
            None => Ok::<_, Mistake>(Mat4::IDENTITY),
        };
        // The points go where the first bone holds them, so that they are at
        // their places in the world, and meshes with skins of their own fit.
        let place = self.places[usize::from(bones[0])] * from_points(0)?;
        let back = place.inverse();
        for (at, &bone) in bones.iter().enumerate() {
            let to_bone = from_points(at)? * back;
            if !to_bone.is_finite() {
                return Err("has a bone at a place that is not allowed".into());
            }
            let old = &mut self.bones[usize::from(bone)].to_bone;
            if !self.bound.insert(bone) && !same(*old, to_bone) {
                return Err(Mistake::with_fix(
                    "has meshes that were bound to the same bones in different poses",
                    "join them in Blender, and export the model again",
                ));
            }
            *old = to_bone;
        }
        self.skins.insert(index, (place, bones));
        Ok(())
    }

    pub fn skin(&self, index: usize) -> (Mat4, Follow<'_>) {
        let (place, bones) = &self.skins[&index];
        (*place, Follow::Bones(bones))
    }

    /// For an object without a skin that hangs on a bone. `place` is where the
    /// bone holds it in the world.
    pub fn held(&self, bone: u8, place: Mat4) -> (Mat4, Follow<'_>) {
        let index = usize::from(bone);
        let from_points = self.places[index] * self.bones[index].to_bone;
        (from_points.inverse() * place, Follow::One(bone))
    }

    /// Adds a bone for everything that hangs on none.
    pub fn add_still(&mut self) -> Result<u8, Mistake> {
        Skeleton::check_bones(self.bones.len() + 1)?;
        self.bones.extend(Skeleton::still().bones);
        Ok(self.bones.len() as u8 - 1)
    }

    /// `shapes` keeps none of its tracks.
    pub fn animations(&self, file: &File, shapes: Shapes) -> Result<Vec<Animation>, Mistake> {
        let Shapes {
            mut keys, tracks, ..
        } = shapes;
        let animations = file.document.animations.iter().zip(tracks).enumerate();
        let animations = animations.map(|(index, (animation, mut shapes))| {
            let channels = animation.channels.iter();
            // `Shapes` has read the others.
            let channels =
                channels.filter(|c| c.target.path != "weights" || c.target.node.is_none());
            let tracks = channels.map(|channel| self.track(file, animation, channel, &mut keys));
            let mut tracks = tracks.collect::<Result<Vec<_>, _>>()?;
            // Blender starts at the time of the first frame, which is not 0.
            let bones = tracks.iter_mut().map(|track| &mut track.times);
            let all = bones.chain(shapes.iter_mut().map(|track| &mut track.times));
            let mut times: Vec<_> = all.collect();
            let start = times.iter().map(|times| times[0]);
            let start = start.fold(f32::INFINITY, f32::min);
            for time in times.iter_mut().flat_map(|times| times.iter_mut()) {
                *time -= start;
            }
            let facts = file::own_extras::<Facts>(animation.extras.as_ref())?;
            let Facts { repeats, events } = facts.unwrap_or_default();
            let events = events.into_iter();
            Ok(Animation {
                name: file::name_or(animation.name.as_deref(), "animation", index),
                repeats,
                events: events
                    .map(|Moment { at, name }| Event { at, name })
                    .collect(),
                tracks,
                shapes,
                looks: Vec::new(),
            })
        });
        animations.collect()
    }

    /// Always with at least one value.
    fn track(
        &self,
        file: &File,
        animation: &file::Animation,
        channel: &file::Channel,
        keys: &mut usize,
    ) -> Result<Track, Mistake> {
        let path = channel.target.path.as_str();
        let bone = channel.target.node.and_then(|node| self.nodes.get(&node));
        let bone = *bone.ok_or_else(|| {
            Mistake::with_fix(
                "has an animation of something that is not a bone",
                "let a bone move it, or export the model again without that animation",
            )
        })?;
        let (step, sampler) = sampler(animation, channel)?;
        let times = file.elements(sampler.input, "SCALAR", &[F32])?;
        let shape = if path == "rotation" { "VEC4" } else { "VEC3" };
        let values = file.elements(sampler.output, shape, &[F32])?;
        let count = times.count;
        if count == 0 || values.count != count {
            return Err("has an animation without a time for each value".into());
        }
        *keys += count;
        Skeleton::check_keys(*keys)?;

        let between = &self.between[usize::from(bone)];
        let vector = |at| Ok::<_, Mistake>(Vec3::from_array(values.floats(at)?));
        let all = 0..count;
        let values = match path {
            "translation" => {
                let values = all.map(|at| Ok(moved(between, vector(at)?)));
                Values::Position(values.collect::<Result<_, Mistake>>()?)
            }
            "rotation" => {
                let values = all.map(|at| Ok(between.rotation * rotation(values.floats(at)?)?));
                Values::Rotation(values.collect::<Result<_, Mistake>>()?)
            }
            "scale" => {
                let values = all.map(|at| Ok(between.scale * vector(at)?));
                Values::Scale(values.collect::<Result<_, Mistake>>()?)
            }
            _ => return Err("has an animation of an unknown kind".into()),
        };
        let times = (0..count).map(|at| Ok(times.floats::<1>(at)?[0]));
        Ok(Track {
            bone,
            step,
            times: times.collect::<Result<_, Mistake>>()?,
            values,
        })
    }
}

/// What the engine wants to know about an animation, but glTF has no place for.
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Facts {
    pub repeats: bool,
    pub events: Vec<Moment>,
}

#[derive(Deserialize, Serialize)]
pub struct Moment {
    /// In seconds from the start of the animation, whatever time the file gives
    /// its first key.
    pub at: f32,
    pub name: String,
}

/// Where the values of a channel are, and whether they change in steps.
pub fn sampler<'a>(
    animation: &'a file::Animation,
    channel: &file::Channel,
) -> Result<(bool, &'a file::Sampler), Mistake> {
    let what = "a part of an animation";
    let sampler = get(&animation.samplers, channel.sampler, what)?;
    match sampler.interpolation.as_deref() {
        None | Some("LINEAR") => Ok((false, sampler)),
        Some("STEP") => Ok((true, sampler)),
        Some("CUBICSPLINE") => Err(Mistake::with_fix(
            "has an animation with curves (CUBICSPLINE)",
            format!("{EXPORT_AGAIN}, with Animation > Sampling Animations turned on"),
        )),
        Some(_) => Err("has an animation of an unknown kind".into()),
    }
}

/// The bones and weights of points, in groups of four for each.
pub struct Weights<'a>(Vec<(Elements<'a>, Elements<'a>)>);

impl<'a> Weights<'a> {
    pub fn read(file: &File<'a>, primitive: &Primitive) -> Result<Self, Mistake> {
        let attribute = |name: &str, set| primitive.attributes.get(&format!("{name}_{set}"));
        let mut sets = Vec::new();
        while let Some(&bones) = attribute("JOINTS", sets.len()) {
            if sets.len() == MAX_SETS {
                return Err(Mistake::with_fix(
                    format!("has points that follow more than {} bones", MAX_SETS * 4),
                    format!("{EXPORT_AGAIN}, with at most 4 bone influences"),
                ));
            }
            let weights = attribute("WEIGHTS", sets.len());
            let weights = *weights.ok_or("has points without weights for their bones")?;
            let weights = file.elements(weights, "VEC4", &[F32, U8, U16])?;
            sets.push((file.joints(bones)?, weights));
        }
        match sets.is_empty() {
            true => Err("has a skeleton, but points that follow no bone".into()),
            false => Ok(Self(sets)),
        }
    }

    /// The four that a point follows most.
    pub fn skin(&self, point: usize, bones: &[u8]) -> Result<Skin, Mistake> {
        let mut found = Vec::with_capacity(self.0.len() * 4);
        for (joints, weights) in &self.0 {
            let joints = joints.whole::<4>(point)?;
            for (joint, weight) in joints.into_iter().zip(weights.floats::<4>(point)?) {
                if !weight.is_finite() || weight < 0.0 {
                    return Err("has a weight that is not allowed".into());
                }
                // The others can refer to anything.
                if weight > 0.0 {
                    let bone = bones.get(joint as usize);
                    let bone = bone.ok_or("has a point that follows a bone that does not exist")?;
                    found.push((f64::from(weight), *bone));
                }
            }
        }
        found.sort_by(|(a, _), (b, _)| b.total_cmp(a));
        found.truncate(4);
        if found.is_empty() {
            return Err(Mistake::with_fix(
                "has a point that follows no bone",
                "give every point a weight in Blender, and export the model again",
            ));
        }
        let whole: f64 = found.iter().map(|(weight, _)| weight).sum();
        let mut skin = Skin {
            bones: [0; 4],
            weights: [0; 4],
        };
        for (i, (weight, bone)) in found.into_iter().enumerate() {
            skin.bones[i] = bone;
            skin.weights[i] = (weight / whole * f64::from(Skin::WHOLE)) as u16;
        }
        // What rounding down left over.
        skin.weights[0] = Skin::WHOLE - skin.weights[1..].iter().sum::<u16>();
        Ok(skin)
    }
}

/// Where an object is, seen from its parent.
pub fn matrix(node: &Node) -> Result<Mat4, Mistake> {
    match &node.matrix {
        Some(matrix) => Ok(Mat4::from_cols_array(matrix)),
        None => Ok(transform(node)?.matrix()),
    }
}

fn transform(node: &Node) -> Result<Transform, Mistake> {
    if let Some(matrix) = &node.matrix {
        return split(Mat4::from_cols_array(matrix));
    }
    Ok(Transform {
        position: node.translation.map_or(Vec3::ZERO, Vec3::from),
        rotation: rotation(node.rotation.unwrap_or([0.0, 0.0, 0.0, 1.0]))?,
        scale: node.scale.map_or(Vec3::ONE, Vec3::from),
    })
}

fn rotation(numbers: [f32; 4]) -> Result<Quat, Mistake> {
    let rotation = Vec4::from(numbers).try_normalize();
    Ok(Quat::from_vec4(
        rotation.ok_or("has a rotation that is not allowed")?,
    ))
}

fn split(matrix: Mat4) -> Result<Transform, Mistake> {
    let (scale, rotation, position) = matrix.to_scale_rotation_translation();
    let found = Transform {
        position,
        rotation,
        scale,
    };
    match same(matrix, found.matrix()) {
        true => Ok(found),
        false => Err(Mistake::with_fix(
            "has a slanted skeleton",
            "apply its rotation and scale in Blender (Object > Apply), and export the model again",
        )),
    }
}

/// Not if any of the numbers is none.
fn same(a: Mat4, b: Mat4) -> bool {
    let largest = |m: Mat4| {
        m.to_cols_array()
            .into_iter()
            .fold(0.0, |n, m| f32::max(n, m.abs()))
    };
    largest(a - b) <= largest(a) * ROUNDING && a.is_finite() && b.is_finite()
}

fn moved(by: &Transform, position: Vec3) -> Vec3 {
    by.position + by.rotation * (by.scale * position)
}
