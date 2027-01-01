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
use crate::looks::Looks;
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
    /// The names that no further bone may get.
    taken: HashSet<String>,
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
    /// Without bones. Other bones than those of armatures never get `names`.
    pub fn new(names: HashSet<String>) -> Self {
        let mut rig = Self {
            taken: names,
            ..Self::default()
        };
        let still = Skeleton::still().bones;
        rig.taken.extend(still.into_iter().map(|bone| bone.name));
        rig
    }

    /// For an object, because Blender allows one with the name of a bone: `lid`
    /// becomes `lid_2` then.
    pub fn free_name(&mut self, name: &str) -> String {
        let names = (2..).map(|number| format!("{name}_{number}"));
        let mut names = std::iter::once(name.to_owned()).chain(names);
        let free = names.find(|name| !self.taken.contains(name));
        let free = free.expect("there are more numbers than bones");
        self.taken.insert(free.clone());
        free
    }

    /// `between` and `place` are from its parent bone and from the world.
    pub fn add(
        &mut self,
        index: usize,
        node: &Node,
        name: String,
        mut parent: Option<u8>,
        between: Mat4,
        place: Mat4,
    ) -> Result<u8, Mistake> {
        let mut between = split(between)?;
        // What turns inside something stretched becomes slanted, which only two
        // bones together can do.
        let uneven = (between.scale - between.scale.x).abs().max_element();
        if uneven > between.scale.x * ROUNDING {
            let short: String = name.chars().take(50).collect();
            let name = self.free_name(&format!("(around {short})"));
            let from = parent.map_or(Mat4::IDENTITY, |parent| self.places[usize::from(parent)]);
            let place = from * between.matrix();
            parent = Some(self.push(name, parent, between, Transform::NONE, place)?);
            between = Transform::NONE;
        }
        let own = transform(node)?;
        let rest = Transform {
            position: moved(&between, own.position),
            rotation: between.rotation * own.rotation,
            scale: between.scale * own.scale,
        };
        let bone = self.push(name, parent, rest, between, place)?;
        self.nodes.insert(index, bone);
        Ok(bone)
    }

    fn push(
        &mut self,
        name: String,
        parent: Option<u8>,
        rest: Transform,
        between: Transform,
        place: Mat4,
    ) -> Result<u8, Mistake> {
        Skeleton::check_bones(self.bones.len() + 1)?;
        self.bones.push(Bone {
            name,
            parent,
            rest,
            to_bone: place.inverse(),
        });
        self.between.push(between);
        self.places.push(place);
        Ok(self.bones.len() as u8 - 1)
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

    /// `looks` were read after `shapes`. Both keep none of their tracks.
    pub fn animations(
        &self,
        file: &File,
        shapes: Shapes,
        looks: Looks,
    ) -> Result<Vec<Animation>, Mistake> {
        let mut keys = looks.keys;
        let tracks = shapes.tracks.into_iter().zip(looks.tracks);
        let animations = file.document.animations.iter().zip(tracks).enumerate();
        let animations = animations.map(|(index, (animation, (mut shapes, mut looks)))| {
            let channels = animation.channels.iter().filter(|c| !c.is_pointer());
            // `Shapes` and `Looks` have read the others.
            let channels =
                channels.filter(|c| c.target.path != "weights" || c.target.node.is_none());
            let tracks = channels.filter_map(|channel| {
                let track = self.track(file, animation, channel, &mut keys);
                track.transpose()
            });
            let mut tracks = tracks.collect::<Result<Vec<_>, _>>()?;
            let is_empty = tracks.is_empty() && shapes.is_empty() && looks.is_empty();
            if is_empty && !animation.channels.is_empty() {
                return Ok(None); // It only moves what nobody sees, such as a camera.
            }
            // Blender starts at the time of the first frame, which is not 0.
            let bones = tracks.iter_mut().map(|track| &mut track.times);
            let all = bones.chain(shapes.iter_mut().map(|track| &mut track.times));
            let all = all.chain(looks.iter_mut().map(|track| &mut track.times));
            let mut times: Vec<_> = all.collect();
            let start = times.iter().map(|times| times[0]);
            let start = start.fold(f32::INFINITY, f32::min);
            for time in times.iter_mut().flat_map(|times| times.iter_mut()) {
                *time -= start;
            }
            let facts = file::own_extras::<Facts>(animation.extras.as_ref())?;
            let Facts { repeats, events } = facts.unwrap_or_default();
            let events = events.into_iter();
            Ok(Some(Animation {
                name: file::name_or(animation.name.as_deref(), "animation", index),
                repeats,
                events: events
                    .map(|Moment { at, name }| Event { at, name })
                    .collect(),
                tracks,
                shapes,
                looks,
            }))
        });
        animations.filter_map(Result::transpose).collect()
    }

    /// Always with at least one value. `None` if it moves something that is no bone,
    /// because nobody would see that.
    fn track(
        &self,
        file: &File,
        animation: &file::Animation,
        channel: &file::Channel,
        keys: &mut usize,
    ) -> Result<Option<Track>, Mistake> {
        let path = channel.target.path.as_str();
        let node = channel.target.node.ok_or_else(|| {
            Mistake::with_fix(
                "has an animation of something that is not an object",
                "export the model again without that animation",
            )
        })?;
        let Some(&bone) = self.nodes.get(&node) else {
            return Ok(None);
        };
        let (step, sampler) = sampler(animation, channel)?;
        let times = file.elements(sampler.input, "SCALAR", &[F32])?;
        let shape = if path == "rotation" { "VEC4" } else { "VEC3" };
        let values = file.values(sampler.output, shape)?;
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
        Ok(Some(Track {
            bone,
            step,
            times: times.collect::<Result<_, Mistake>>()?,
            values,
        }))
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
            format!("{EXPORT_AGAIN}, with Animation > Sampling Animations turned on in Blender"),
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

/// The same for one that may be too small to see while nothing moves it, such as a
/// bubble that grows. Its points are kept at their full size then. `small` is the size
/// that counts as none.
pub fn visible(node: &Node, small: f32) -> Result<Mat4, Mistake> {
    let mut own = transform(node)?;
    let is_small = own.scale.abs().cmplt(Vec3::splat(small));
    own.scale = Vec3::select(is_small, Vec3::ONE, own.scale);
    Ok(own.matrix())
}

/// Whether a `Transform` can say the same.
pub fn is_straight(matrix: Mat4) -> bool {
    split(matrix).is_ok()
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
