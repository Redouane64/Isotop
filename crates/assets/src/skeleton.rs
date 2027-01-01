// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The bones of a model, how they move, and how its shapes and looks change.

use std::collections::HashSet;

use glam::{Mat4, Quat, Vec3, Vec4};

use crate::rest::Rest;
use crate::shapes::check_weights;
use crate::{Look, LookTrack, LookValues, Mistake, MovingLook, Pose, Shape, ShapeTrack};

/// What moves the points of a model.
#[derive(Clone, Debug, PartialEq)]
pub struct Skeleton {
    /// Each comes after its parent.
    pub bones: Vec<Bone>,
    /// Other shapes that the points can take, which no bone needs to move.
    pub shapes: Vec<Shape>,
    /// Those that animations change. Other materials only have `Mesh::look`.
    pub looks: Vec<MovingLook>,
    pub animations: Vec<Animation>,
    pub attachments: Vec<Attachment>,
}

/// A point that follows a bone, such as where a hand holds something.
#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    /// Unique among those of its skeleton.
    pub name: String,
    pub bone: u8,
    /// Where it is, seen from the bone.
    pub place: Transform,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    /// Unique in its skeleton.
    pub name: String,
    pub parent: Option<u8>,
    /// Where it is, seen from its parent, while no animation moves it.
    pub rest: Transform,
    /// From the place of a point in `Mesh::points` to its place seen from here.
    pub to_bone: Mat4,
}

/// First makes something larger, then turns it, then moves it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

/// Which bones a point follows, with those it follows most first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Skin {
    pub bones: [u8; 4],
    /// How much it follows each: together exactly `Skin::WHOLE`.
    pub weights: [u16; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    /// Unique in its skeleton.
    pub name: String,
    /// Whether it starts again after its end. False unless its author said so.
    pub repeats: bool,
    /// What happens during it, such as a step.
    pub events: Vec<Event>,
    /// At most one for each part of each bone. The rest stays as in `Bone::rest`.
    pub tracks: Vec<Track>,
    /// At most one for each shape. The others stay as in `Shape::rest`.
    pub shapes: Vec<ShapeTrack>,
    /// At most one for each part of each look. The rest stays as in
    /// `MovingLook::rest`.
    pub looks: Vec<LookTrack>,
}

/// A moment of an animation.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// In seconds from the start of the animation.
    pub at: f32,
    /// Can come up again in the same animation.
    pub name: String,
}

/// How one part of a bone's transform changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub bone: u8,
    /// Each value stays until the next one, instead of slowly becoming it.
    pub step: bool,
    /// In seconds from the start of the animation, one for each value.
    pub times: Vec<f32>,
    pub values: Values,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Values {
    Position(Vec<Vec3>),
    Rotation(Vec<Quat>),
    Scale(Vec<Vec3>),
}

/// Something that an animation changes. Two animations with the same one can't play at
/// once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Change {
    /// Of this bone.
    Position(u8),
    Rotation(u8),
    Scale(u8),
    /// How much of this shape shows.
    Shape(u32),
    /// A position in `Skeleton::looks`, as for the next.
    Color(u8),
    Glow(u8),
}

impl Transform {
    pub const NONE: Self = Self {
        position: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    fn is_allowed(&self) -> bool {
        self.position.is_finite() && self.scale.is_finite() && is_rotation(self.rotation)
    }

    pub fn matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.position)
    }
}

impl Skin {
    pub const WHOLE: u16 = u16::MAX;

    /// Of a point that only follows one bone.
    pub fn one(bone: u8) -> Self {
        Self {
            bones: [bone, 0, 0, 0],
            weights: [Self::WHOLE, 0, 0, 0],
        }
    }
}

impl Animation {
    /// How long it takes, in seconds.
    pub fn seconds(&self) -> f32 {
        let bones = self.tracks.iter().map(|track| &track.times);
        let all = bones.chain(self.shapes.iter().map(|track| &track.times));
        let all = all.chain(self.looks.iter().map(|track| &track.times));
        all.filter_map(|times| times.last())
            .copied()
            .fold(0.0, f32::max)
    }

    /// Everything that it changes, each once.
    pub fn changes(&self) -> impl Iterator<Item = Change> {
        let bones = self.tracks.iter().map(|track| match track.values {
            Values::Position(_) => Change::Position(track.bone),
            Values::Rotation(_) => Change::Rotation(track.bone),
            Values::Scale(_) => Change::Scale(track.bone),
        });
        let looks = self.looks.iter().map(|track| match track.values {
            LookValues::Color(_) => Change::Color(track.look),
            LookValues::Glow(_) => Change::Glow(track.look),
        });
        let shapes = self.shapes.iter().map(|track| Change::Shape(track.shape));
        bones.chain(shapes).chain(looks)
    }

    /// Changes a pose of its skeleton to what it is after that many seconds. What it
    /// doesn't change stays.
    pub(crate) fn apply(&self, seconds: f32, pose: &mut Pose) {
        for track in &self.tracks {
            if let Some(bone) = pose.bones.get_mut(usize::from(track.bone)) {
                track.apply(seconds, bone);
            }
        }
        for track in &self.shapes {
            if let Some(weight) = pose.shapes.get_mut(track.shape as usize) {
                *weight = track.at(seconds);
            }
        }
        for track in &self.looks {
            if let Some(look) = pose.looks.get_mut(usize::from(track.look)) {
                track.apply(seconds, look);
            }
        }
    }

    /// Every time at which any shape has a weight, in order.
    pub fn shape_times(&self) -> Vec<f32> {
        let times = self.shapes.iter().flat_map(|track| &track.times);
        let mut times: Vec<f32> = times.copied().collect();
        times.sort_unstable_by(f32::total_cmp);
        times.dedup();
        times
    }
}

impl Skeleton {
    /// A hard limit, which no setting can raise.
    pub const MAX_BONES: usize = 128;
    pub const MAX_ANIMATIONS: usize = 256;
    /// Of all animations together. Six minutes of 60 bones that turn, with 24
    /// values a second. Every time of a shape counts once for each shape of the
    /// model, as glTF files have it.
    pub const MAX_KEYS: usize = 500_000;
    pub const MAX_SECONDS: f32 = 3600.0;
    pub const MAX_ATTACHMENTS: usize = 128;
    /// A cloth has one for each picture of its recording.
    pub const MAX_SHAPES: usize = 512;
    /// How much of a shape can show, also of its opposite. As in Blender.
    pub const MAX_WEIGHT: f32 = 10.0;
    /// In each animation.
    pub const MAX_EVENTS: usize = 256;
    const MAX_NAME_BYTES: usize = u8::MAX as usize;

    /// For a model without bones whose shapes change: a single one that never moves.
    pub fn still() -> Self {
        Self {
            bones: vec![Bone {
                name: "(still)".into(),
                parent: None,
                rest: Transform::NONE,
                to_bone: Mat4::IDENTITY,
            }],
            shapes: Vec::new(),
            looks: Vec::new(),
            animations: Vec::new(),
            attachments: Vec::new(),
        }
    }

    /// With an animation of this skeleton, as it is after that many seconds:
    /// before its start and after its end, it stands still.
    pub fn pose(&self, animation: Option<&Animation>, seconds: f32) -> Pose {
        let mut pose = Pose {
            bones: self.bones.iter().map(|bone| bone.rest).collect(),
            shapes: self.resting_shapes(),
            looks: self.resting_looks(),
            placed: None,
        };
        if let Some(animation) = animation {
            animation.apply(seconds, &mut pose);
        }
        pose
    }

    /// How much of each shape shows while no animation moves it, for `Mesh::shaped`.
    pub fn resting_shapes(&self) -> Vec<f32> {
        self.shapes.iter().map(|shape| shape.rest).collect()
    }

    /// Adds the animations of another skeleton, except those that this one has
    /// itself. Its bones must hang together in the same way, but can have other
    /// lengths, and it may lack some. It may also lack shapes and
    /// looks.
    pub fn share(&mut self, from: &Self) -> Result<(), Mistake> {
        let mut own: Vec<Option<u8>> = Vec::with_capacity(from.bones.len());
        for bone in &from.bones {
            let index = self.bones.iter().position(|b| b.name == bone.name);
            let parent = bone
                .parent
                .map(|parent| &from.bones[usize::from(parent)].name);
            if let Some(index) = index {
                let here = self.bones[index].parent;
                let here = here.map(|parent| &self.bones[usize::from(parent)].name);
                if here != parent {
                    return Err(Mistake::with_fix(
                        format!("has the bone {} in another place", bone.name),
                        "use the same skeleton for both models",
                    ));
                }
            }
            own.push(index.map(|index| index as u8));
        }
        if own.iter().all(Option::is_none) {
            return Err("has no bone with a name that both know".into());
        }
        let is_new = |animation: &&Animation| {
            let mut all = self.animations.iter();
            all.all(|other| other.name != animation.name)
        };
        let mut added = Vec::new();
        for animation in from.animations.iter().filter(is_new) {
            let tracks = animation.tracks.iter().filter_map(|track| {
                let bone = own[usize::from(track.bone)]?;
                let mut track = Track {
                    bone,
                    ..track.clone()
                };
                if let Values::Position(places) = &mut track.values {
                    let (to, from) = (&self.bones[usize::from(bone)], from.bones.iter());
                    let from = from.into_iter().find(|bone| bone.name == to.name)?;
                    let off = to.rest.position - from.rest.position;
                    places.iter_mut().for_each(|place| *place += off);
                }
                Some(track)
            });
            let shapes = animation.shapes.iter().filter_map(|track| {
                let name = &from.shapes[track.shape as usize].name;
                let shape = self.shapes.iter().position(|shape| shape.name == *name)?;
                Some(ShapeTrack {
                    shape: shape as u32,
                    ..track.clone()
                })
            });
            let looks = animation.looks.iter().filter_map(|track| {
                let name = &from.looks[usize::from(track.look)].material;
                let look = self.looks.iter().position(|look| look.material == *name)?;
                Some(LookTrack {
                    look: look as u8,
                    ..track.clone()
                })
            });
            added.push(Animation {
                name: animation.name.clone(),
                repeats: animation.repeats,
                events: animation.events.clone(),
                tracks: tracks.collect(),
                shapes: shapes.collect(),
                looks: looks.collect(),
            });
        }
        let mut new = self.clone();
        new.animations.extend(added);
        new.check()?;
        *self = new;
        Ok(())
    }

    /// `Pose::matrices` of `pose`, for a single animation.
    pub fn matrices(&self, animation: Option<&Animation>, seconds: f32) -> Vec<Mat4> {
        self.pose(animation, seconds).matrices(self)
    }

    /// Importers call this before they make room for more bones.
    pub fn check_bones(count: usize) -> Result<(), Mistake> {
        match count {
            0 => Err("has a skeleton without bones".into()),
            1..=Self::MAX_BONES => Ok(()),
            _ => Err(Mistake::with_fix(
                format!(
                    "has more than {} bones, counting every object that moves",
                    Self::MAX_BONES
                ),
                "use a simpler rig, leave out bones that no point follows, and join objects that move together",
            )),
        }
    }

    /// Importers call this before they make room for more of them.
    pub fn check_attachments(count: usize) -> Result<(), Mistake> {
        match count <= Self::MAX_ATTACHMENTS {
            true => Ok(()),
            false => Err(Mistake::with_fix(
                format!("has more than {} attachment points", Self::MAX_ATTACHMENTS),
                "leave out empties that nothing is attached to",
            )),
        }
    }

    /// Importers call this before they make room for more of them.
    pub fn check_shapes(count: usize) -> Result<(), Mistake> {
        match count <= Self::MAX_SHAPES {
            true => Ok(()),
            false => Err(Mistake::with_fix(
                format!("has more than {} shape keys", Self::MAX_SHAPES),
                "use fewer, or record a cloth for a shorter time or with fewer pictures a second",
            )),
        }
    }

    /// The same for the events of one animation.
    pub fn check_events(count: usize) -> Result<(), Mistake> {
        match count <= Self::MAX_EVENTS {
            true => Ok(()),
            false => Err(Mistake::with_fix(
                format!(
                    "has an animation with more than {} events",
                    Self::MAX_EVENTS
                ),
                "leave out some of its markers",
            )),
        }
    }

    /// Importers call this before they make room for the values.
    pub fn check_keys(count: usize) -> Result<(), Mistake> {
        match count <= Self::MAX_KEYS {
            true => Ok(()),
            false => Err(Mistake::with_fix(
                format!("has animations with more than {} values", Self::MAX_KEYS),
                "make its animations shorter, or split them into several models",
            )),
        }
    }

    pub(crate) fn check(&self) -> Result<(), Mistake> {
        Self::check_bones(self.bones.len())?;
        check_names("bones", self.bones.iter().map(|bone| &bone.name))?;
        for (index, bone) in self.bones.iter().enumerate() {
            if bone.parent.is_some_and(|parent| parent as usize >= index) {
                return Err("has a bone that comes before its parent".into());
            }
            if !bone.rest.is_allowed() || !bone.to_bone.is_finite() {
                return Err("has a bone at a place that is not allowed".into());
            }
        }
        if self.animations.len() > Self::MAX_ANIMATIONS {
            return Err(Mistake::with_fix(
                format!("has more than {} animations", Self::MAX_ANIMATIONS),
                "split them into several models",
            ));
        }
        check_names("animations", self.animations.iter().map(|a| &a.name))?;
        Self::check_shapes(self.shapes.len())?;
        check_names("shape keys", self.shapes.iter().map(|shape| &shape.name))?;
        let rest: Vec<f32> = self.shapes.iter().map(|shape| shape.rest).collect();
        check_weights(&rest)?;
        Self::check_looks(self.looks.len())?;
        check_names("materials", self.looks.iter().map(|look| &look.material))?;
        self.looks.iter().try_for_each(|look| look.rest.check())?;
        let tracks = self.animations.iter().flat_map(|a| &a.tracks);
        let bones: usize = tracks.map(|track| track.times.len()).sum();
        let times = self.animations.iter().map(|a| a.shape_times().len());
        let tracks = self.animations.iter().flat_map(|a| &a.looks);
        let looks: usize = tracks.map(|track| track.times.len()).sum();
        Self::check_keys(bones + times.sum::<usize>() * self.shapes.len() + looks)?;
        for animation in &self.animations {
            let mut seen = HashSet::new();
            for track in &animation.tracks {
                track.check(self.bones.len())?;
                if !seen.insert((track.bone, track.values.kind())) {
                    return Err("has an animation that moves a bone in two ways at once".into());
                }
            }
            let mut seen = HashSet::new();
            for track in &animation.shapes {
                track.check(self.shapes.len())?;
                if !seen.insert(track.shape) {
                    let message = "has an animation that moves a shape key in two ways at once";
                    return Err(message.into());
                }
            }
            let mut seen = HashSet::new();
            for track in &animation.looks {
                track.check(self.looks.len())?;
                if !seen.insert((track.look, track.values.kind())) {
                    let message = "has an animation that changes a material in two ways at once";
                    return Err(message.into());
                }
            }
            Self::check_events(animation.events.len())?;
            for event in &animation.events {
                if !(0.0..=Self::MAX_SECONDS).contains(&event.at) {
                    return Err("has an event at a moment that is not allowed".into());
                }
                check_name("an event", &event.name)?;
            }
        }
        Self::check_attachments(self.attachments.len())?;
        check_names(
            "attachment points",
            self.attachments.iter().map(|a| &a.name),
        )?;
        for Attachment { bone, place, .. } in &self.attachments {
            if usize::from(*bone) >= self.bones.len() {
                return Err("has an attachment point at a bone that does not exist".into());
            }
            if !place.is_allowed() {
                return Err("has an attachment point at a place that is not allowed".into());
            }
        }
        Ok(())
    }

    /// The bones, each with its name, parent, place and matrix, the shapes, the
    /// looks, the animations, each with its name, whether it repeats, the tracks of
    /// bones, of shapes and of looks, and the events, and the attachment points, each with its name,
    /// bone and place.
    pub(crate) fn encode(&self, bytes: &mut Vec<u8>) {
        let name = |bytes: &mut Vec<u8>, name: &str| {
            bytes.push(name.len() as u8);
            bytes.extend(name.bytes());
        };
        let floats = |bytes: &mut Vec<u8>, numbers: &[f32]| {
            bytes.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
        };
        let transform = |bytes: &mut Vec<u8>, transform: &Transform| {
            floats(bytes, &transform.position.to_array());
            floats(bytes, &transform.rotation.to_array());
            floats(bytes, &transform.scale.to_array());
        };
        for bone in &self.bones {
            name(bytes, &bone.name);
            bytes.push(bone.parent.unwrap_or(NO_PARENT));
            transform(bytes, &bone.rest);
            floats(bytes, &bone.to_bone.to_cols_array());
        }
        bytes.extend((self.shapes.len() as u32).to_le_bytes());
        for shape in &self.shapes {
            name(bytes, &shape.name);
            floats(bytes, &[shape.rest]);
        }
        bytes.extend((self.looks.len() as u32).to_le_bytes());
        for look in &self.looks {
            name(bytes, &look.material);
            look.rest.encode(bytes);
        }
        bytes.extend((self.animations.len() as u32).to_le_bytes());
        for animation in &self.animations {
            name(bytes, &animation.name);
            bytes.push(animation.repeats.into());
            bytes.extend((animation.tracks.len() as u32).to_le_bytes());
            for track in &animation.tracks {
                bytes.extend([track.bone, track.step.into(), track.values.kind()]);
                bytes.extend((track.times.len() as u32).to_le_bytes());
                floats(bytes, &track.times);
                match &track.values {
                    Values::Position(values) | Values::Scale(values) => {
                        values.iter().for_each(|v| floats(bytes, &v.to_array()));
                    }
                    Values::Rotation(values) => {
                        values.iter().for_each(|v| floats(bytes, &v.to_array()));
                    }
                }
            }
            bytes.extend((animation.shapes.len() as u32).to_le_bytes());
            for track in &animation.shapes {
                bytes.extend(track.shape.to_le_bytes());
                bytes.push(track.step.into());
                bytes.extend((track.times.len() as u32).to_le_bytes());
                floats(bytes, &track.times);
                floats(bytes, &track.weights);
            }
            bytes.extend((animation.looks.len() as u32).to_le_bytes());
            animation.looks.iter().for_each(|track| track.encode(bytes));
            bytes.extend((animation.events.len() as u32).to_le_bytes());
            for event in &animation.events {
                floats(bytes, &[event.at]);
                name(bytes, &event.name);
            }
        }
        bytes.extend((self.attachments.len() as u32).to_le_bytes());
        for attachment in &self.attachments {
            name(bytes, &attachment.name);
            bytes.push(attachment.bone);
            transform(bytes, &attachment.place);
        }
    }

    pub(crate) fn decode(bones: usize, rest: &mut Rest) -> Result<Self, String> {
        let bones = (0..bones).map(|_| {
            Ok(Bone {
                name: rest.name()?,
                parent: Some(rest.take(1, 1)?[0]).filter(|&parent| parent != NO_PARENT),
                rest: transform(rest)?,
                to_bone: Mat4::from_cols_array(&rest.floats(1)?[0]),
            })
        });
        let bones = bones.collect::<Result<_, String>>()?;
        // Short ones take far more memory than their place in the file.
        let count = rest.number()?;
        Self::check_shapes(count).map_err(|mistake| mistake.message)?;
        let shapes = (0..count).map(|_| {
            Ok(Shape {
                name: rest.name()?,
                rest: number(rest)?,
            })
        });
        let shapes = shapes.collect::<Result<_, String>>()?;
        let count = rest.number()?;
        Self::check_looks(count).map_err(|mistake| mistake.message)?;
        let looks = (0..count).map(|_| {
            Ok(MovingLook {
                material: rest.name()?,
                rest: Look::decode(rest)?,
            })
        });
        let looks = looks.collect::<Result<_, String>>()?;
        let count = rest.number()?;
        if count > Self::MAX_ANIMATIONS {
            return Err("has too many animations".into());
        }
        let mut animations = Vec::new();
        for _ in 0..count {
            let name = rest.name()?;
            let repeats = flag(rest)?;
            let mut tracks = Vec::new();
            let count = rest.number()?;
            if count > Self::MAX_BONES * Values::KINDS {
                return Err("has an animation with too many parts".into());
            }
            for _ in 0..count {
                let bone = rest.take(1, 1)?[0];
                let step = flag(rest)?;
                let kind = rest.take(1, 1)?[0];
                let count = rest.number()?;
                if count == 0 {
                    return Err("has an animation without values".into());
                }
                tracks.push(Track {
                    bone,
                    step,
                    times: numbers(rest, count)?,
                    values: match kind {
                        0 => Values::Position(vectors(rest, count)?),
                        1 => {
                            let values = rest.floats(count)?.into_iter();
                            Values::Rotation(values.map(Quat::from_array).collect())
                        }
                        2 => Values::Scale(vectors(rest, count)?),
                        _ => return Err("has an animation of an unknown kind".into()),
                    },
                });
            }
            let count = rest.number()?;
            Self::check_shapes(count).map_err(|mistake| mistake.message)?;
            let mut shapes = Vec::new();
            for _ in 0..count {
                let shape = rest.number()? as u32;
                let step = flag(rest)?;
                let count = rest.number()?;
                if count == 0 {
                    return Err("has an animation without values".into());
                }
                shapes.push(ShapeTrack {
                    shape,
                    step,
                    times: numbers(rest, count)?,
                    weights: numbers(rest, count)?,
                });
            }
            let count = rest.number()?;
            if count > Self::MAX_LOOKS * LookValues::KINDS {
                return Err("has an animation with too many parts".into());
            }
            let looks = (0..count).map(|_| LookTrack::decode(rest));
            let looks = looks.collect::<Result<_, String>>()?;
            let count = rest.number()?;
            Self::check_events(count).map_err(|mistake| mistake.message)?;
            let events = (0..count).map(|_| {
                Ok(Event {
                    at: number(rest)?,
                    name: rest.name()?,
                })
            });
            let events = events.collect::<Result<_, String>>()?;
            animations.push(Animation {
                name,
                repeats,
                events,
                tracks,
                shapes,
                looks,
            });
        }
        let count = rest.number()?;
        Self::check_attachments(count).map_err(|mistake| mistake.message)?;
        let attachments = (0..count).map(|_| {
            Ok(Attachment {
                name: rest.name()?,
                bone: rest.take(1, 1)?[0],
                place: transform(rest)?,
            })
        });
        Ok(Self {
            bones,
            shapes,
            looks,
            animations,
            attachments: attachments.collect::<Result<_, String>>()?,
        })
    }
}

/// In an engine file. No bone can have a parent with this number.
const NO_PARENT: u8 = u8::MAX;

fn transform(rest: &mut Rest) -> Result<Transform, String> {
    Ok(Transform {
        position: Vec3::from_array(rest.floats(1)?[0]),
        rotation: Quat::from_array(rest.floats(1)?[0]),
        scale: Vec3::from_array(rest.floats(1)?[0]),
    })
}

fn number(rest: &mut Rest) -> Result<f32, String> {
    Ok(rest.floats::<1>(1)?[0][0])
}

pub(crate) fn numbers(rest: &mut Rest, count: usize) -> Result<Vec<f32>, String> {
    Ok(rest.floats(count)?.into_iter().map(|[n]| n).collect())
}

pub(crate) fn flag(rest: &mut Rest) -> Result<bool, String> {
    match rest.take(1, 1)?[0] {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err("has an animation of an unknown kind".into()),
    }
}

fn vectors(rest: &mut Rest, count: usize) -> Result<Vec<Vec3>, String> {
    let values = rest.floats(count)?.into_iter();
    Ok(values.map(Vec3::from_array).collect())
}

fn is_rotation(rotation: Quat) -> bool {
    (0.99..=1.01).contains(&rotation.length_squared())
}

fn check_names<'a>(what: &str, names: impl Iterator<Item = &'a String>) -> Result<(), Mistake> {
    let mut seen = HashSet::new();
    for name in names {
        check_name(what, name)?;
        if !seen.insert(name) {
            return Err(Mistake::with_fix(
                format!("has two {what} with the name {name}"),
                "rename one of them",
            ));
        }
    }
    Ok(())
}

fn check_name(what: &str, name: &str) -> Result<(), Mistake> {
    let length = 1..=Skeleton::MAX_NAME_BYTES;
    match length.contains(&name.len()) && !name.contains(char::is_control) {
        true => Ok(()),
        false => Err(format!("has {what} with a name that is not allowed").into()),
    }
}

/// `count` is how many values the times are for.
pub(crate) fn check_times(times: &[f32], count: usize) -> Result<(), Mistake> {
    if times.is_empty() || times.len() != count {
        return Err("has an animation without a time for each value".into());
    }
    let allowed = 0.0..=Skeleton::MAX_SECONDS;
    if times.iter().any(|time| !allowed.contains(time)) {
        return Err(Mistake::with_fix(
            format!(
                "has an animation longer than {} seconds",
                Skeleton::MAX_SECONDS
            ),
            "make it shorter",
        ));
    }
    match times.is_sorted_by(|a, b| a < b) {
        true => Ok(()),
        false => Err("has an animation whose times are out of order".into()),
    }
}

/// The positions of the times before and after a second, and how far it is on the way
/// from one to the other.
pub(crate) fn moment(times: &[f32], step: bool, seconds: f32) -> (usize, usize, f32) {
    // The first one that is still to come.
    let next = times.partition_point(|&time| time <= seconds);
    let from = next.saturating_sub(1);
    let to = match step {
        true => from,
        false => next.min(times.len() - 1),
    };
    let share = match to > from {
        true => (seconds - times[from]) / (times[to] - times[from]),
        false => 0.0,
    };
    (from, to, share)
}

impl Track {
    fn check(&self, bones: usize) -> Result<(), Mistake> {
        if usize::from(self.bone) >= bones {
            return Err("has an animation of a bone that does not exist".into());
        }
        let (count, allowed) = match &self.values {
            Values::Position(values) | Values::Scale(values) => {
                (values.len(), values.iter().all(|value| value.is_finite()))
            }
            Values::Rotation(values) => (values.len(), values.iter().copied().all(is_rotation)),
        };
        if !allowed {
            return Err("has an animation with a number that is not allowed".into());
        }
        check_times(&self.times, count)
    }

    fn apply(&self, seconds: f32, bone: &mut Transform) {
        let (from, to, share) = moment(&self.times, self.step, seconds);
        match &self.values {
            Values::Position(values) => bone.position = values[from].lerp(values[to], share),
            Values::Rotation(values) => bone.rotation = turn(values[from], values[to], share),
            Values::Scale(values) => bone.scale = values[from].lerp(values[to], share),
        }
    }
}

impl Values {
    const KINDS: usize = 3;

    fn kind(&self) -> u8 {
        match self {
            Self::Position(_) => 0,
            Self::Rotation(_) => 1,
            Self::Scale(_) => 2,
        }
    }
}

/// Turns the short way round, at the same speed all the way. As `Quat::slerp`,
/// but without the functions of the system, so that the poses of servers and
/// players differ by no more than rounding.
pub(crate) fn turn(from: Quat, to: Quat, share: f32) -> Quat {
    let dot = from.dot(to);
    let to = if dot < 0.0 { -to } else { to };
    let angle = libm::acosf(dot.abs().min(1.0));
    let sin = libm::sinf(angle);
    // Along such a short way, a straight line is as good.
    let (a, b) = match sin < 0.001 {
        true => (1.0 - share, share),
        false => (
            libm::sinf((1.0 - share) * angle) / sin,
            libm::sinf(share * angle) / sin,
        ),
    };
    Quat::from_vec4((Vec4::from(from) * a + Vec4::from(to) * b).normalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    fn track(step: bool, times: &[f32], values: Values) -> Track {
        Track {
            bone: 0,
            step,
            times: times.into(),
            values,
        }
    }

    /// An arm along +X with an elbow after 1 m.
    fn arm(tracks: Vec<Track>) -> Skeleton {
        let bone = |name: &str, parent, x| Bone {
            name: name.into(),
            parent,
            rest: Transform {
                position: Vec3::X * x,
                ..Transform::NONE
            },
            to_bone: Mat4::from_translation(-Vec3::X * x),
        };
        Skeleton {
            bones: vec![bone("upper", None, 0.0), bone("lower", Some(0), 1.0)],
            animations: vec![Animation {
                name: "wave".into(),
                repeats: false,
                events: Vec::new(),
                tracks,
                shapes: Vec::new(),
                looks: Vec::new(),
            }],
            shapes: Vec::new(),
            looks: Vec::new(),
            attachments: vec![Attachment {
                name: "hand".into(),
                bone: 1,
                place: Transform {
                    position: Vec3::X,
                    ..Transform::NONE
                },
            }],
        }
    }

    /// Where the hand is, 2 m along the arm.
    #[track_caller]
    fn assert_hand(skeleton: &Skeleton, seconds: f32, expected: [f32; 3]) {
        let matrices = skeleton.matrices(skeleton.animations.first(), seconds);
        let hand = matrices[1].transform_point3(Vec3::X * 2.0);
        assert!(hand.distance(expected.into()) < 1e-5, "{hand} at {seconds}");
        let pose = skeleton.pose(skeleton.animations.first(), seconds);
        let held = pose.attachment(skeleton, "hand").unwrap().w_axis;
        assert!(held.truncate().distance(hand) < 1e-5, "{held} at {seconds}");
        assert_eq!(pose.attachment(skeleton, "foot"), None);
    }

    #[test]
    fn bones_follow_their_parents() {
        let turns = vec![Quat::IDENTITY, Quat::from_rotation_z(FRAC_PI_2)];
        let turn = track(false, &[1.0, 3.0], Values::Rotation(turns));
        let grow = Track {
            bone: 1,
            ..track(false, &[0.0], Values::Scale(vec![Vec3::splat(3.0)]))
        };
        let skeleton = arm(vec![turn, grow]);
        skeleton.check().unwrap();
        assert_eq!(skeleton.animations[0].seconds(), 3.0);
        // The hand is 3 m from the elbow, which turns with the upper arm.
        let half = 4.0 / 2f32.sqrt();
        assert_hand(&skeleton, 2.0, [half, half, 0.0]);
        assert_hand(&skeleton, 3.0, [0.0, 4.0, 0.0]);
        // It stands still before and after.
        for (seconds, expected) in [
            (f32::NEG_INFINITY, [4.0, 0.0, 0.0]),
            (f32::NAN, [4.0, 0.0, 0.0]),
            (0.5, [4.0, 0.0, 0.0]),
            (1e9, [0.0, 4.0, 0.0]),
        ] {
            assert_hand(&skeleton, seconds, expected);
        }
        let still = skeleton.matrices(None, 2.0);
        assert_eq!(still, [Mat4::IDENTITY; 2]);
    }

    #[test]
    fn values_change_slowly_or_at_once() {
        let values = Values::Position(vec![Vec3::ZERO, Vec3::Z, Vec3::Y]);
        let mut skeleton = arm(vec![track(false, &[0.0, 1.0, 3.0], values)]);
        assert_hand(&skeleton, 0.25, [2.0, 0.0, 0.25]);
        assert_hand(&skeleton, 2.0, [2.0, 0.5, 0.5]);
        skeleton.animations[0].tracks[0].step = true;
        assert_hand(&skeleton, 0.25, [2.0, 0.0, 0.0]);
        assert_hand(&skeleton, 1.0, [2.0, 0.0, 1.0]);
        assert_hand(&skeleton, 2.9, [2.0, 0.0, 1.0]);
        assert_hand(&skeleton, 3.0, [2.0, 1.0, 0.0]);
    }

    #[test]
    fn bones_turn_the_short_way() {
        let end = Quat::from_rotation_z(FRAC_PI_2);
        for to in [end, -end] {
            let values = Values::Rotation(vec![Quat::IDENTITY, to]);
            let skeleton = arm(vec![track(false, &[0.0, 3.0], values)]);
            let (y, x) = (FRAC_PI_2 / 3.0).sin_cos();
            assert_hand(&skeleton, 1.0, [2.0 * x, 2.0 * y, 0.0]);
        }
    }

    #[test]
    fn a_skeleton_lends_its_animations_to_one_with_other_lengths() {
        let turns = vec![Quat::IDENTITY, Quat::from_rotation_z(FRAC_PI_2)];
        let turn = Track {
            bone: 1,
            ..track(false, &[0.0, 1.0], Values::Rotation(turns))
        };
        let stretch = Track {
            bone: 1,
            ..track(false, &[0.0], Values::Position(vec![Vec3::X * 1.5]))
        };
        let lender = arm(vec![turn, stretch]);
        let mut long = arm(vec![]);
        long.animations.clear();
        long.bones[1].rest.position = Vec3::X * 2.0;
        long.bones[1].to_bone = Mat4::from_translation(-Vec3::X * 2.0);
        long.share(&lender).unwrap();
        // Its elbow is 0.5 m further out than at rest, as that of the lender.
        let pose = long.pose(long.animations.first(), 1.0);
        let hand = pose.attachment(&long, "hand").unwrap().w_axis.truncate();
        assert!(hand.distance(Vec3::new(2.5, 1.0, 0.0)) < 1e-5, "{hand}");
        // What it has already stays its own.
        let before = long.clone();
        long.share(&arm(vec![])).unwrap();
        assert_eq!(long, before);
        let mut other = lender.clone();
        other.bones[1].parent = None;
        other.animations[0].name = "other".into();
        assert!(long.share(&other).unwrap_err().message.contains("lower"));
        other.bones.iter_mut().for_each(|bone| bone.name += "2");
        assert!(long.share(&other).is_err());
        assert_eq!(long, before);
    }

    /// Each needs its place in memory, even with a single value.
    #[test]
    fn too_many_tracks_are_refused_before_they_are_read() {
        let mut skeleton = arm(vec![]);
        for (count, expected) in [(384, "too early"), (385, "too many parts")] {
            let track = track(false, &[0.0], Values::Scale(vec![Vec3::ONE]));
            skeleton.animations[0].tracks = vec![track; count];
            let mut bytes = Vec::new();
            skeleton.encode(&mut bytes);
            bytes.pop();
            let error = Skeleton::decode(2, &mut Rest(&bytes)).unwrap_err();
            assert!(error.contains(expected), "{count}: {error}");
        }
    }

    #[test]
    fn what_makes_no_sense_is_refused() {
        type Damage = fn(&mut Skeleton);
        let cases: [(Damage, &str); 21] = [
            (|s| s.bones.clear(), "without bones"),
            (
                |s| s.bones = vec![s.bones[0].clone(); 129],
                "than 128 bones",
            ),
            (|s| s.bones[0].parent = Some(0), "before its parent"),
            (|s| s.bones[1].name = "upper".into(), "two bones"),
            (|s| s.bones[1].name.clear(), "a name"),
            (|s| s.bones[1].name = "\n".into(), "a name"),
            (|s| s.bones[1].name = "a".repeat(256), "a name"),
            (|s| s.bones[1].rest.scale.x = f32::NAN, "a bone at"),
            (
                |s| s.bones[1].rest.rotation = Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
                "a bone at",
            ),
            (|s| s.bones[1].to_bone.x_axis.x = f32::INFINITY, "a bone at"),
            (
                |s| s.animations.push(s.animations[0].clone()),
                "two animations",
            ),
            (|s| s.animations[0].tracks[0].bone = 2, "does not exist"),
            (|s| s.animations[0].tracks[0].times[1] = 0.0, "out of order"),
            (|s| s.animations[0].tracks[0].times[1] = 3601.0, "longer"),
            (|s| s.animations[0].tracks[0].times[0] = f32::NAN, "longer"),
            (
                |s| s.animations[0].tracks[0].times.truncate(1),
                "a time for",
            ),
            (
                |s| s.animations[0].tracks.extend_from_within(..),
                "two ways",
            ),
            (
                |s| s.attachments = vec![s.attachments[0].clone(); 129],
                "than 128 attachment",
            ),
            (
                |s| s.attachments.extend_from_within(..),
                "two attachment points",
            ),
            (|s| s.attachments[0].bone = 2, "at a bone that does not"),
            (
                |s| s.attachments[0].place.position.x = f32::NAN,
                "attachment point at a place",
            ),
        ];
        let values = || Values::Position(vec![Vec3::ZERO, Vec3::Z]);
        for (damage, expected) in cases {
            let mut skeleton = arm(vec![track(false, &[0.0, 1.0], values())]);
            skeleton.check().unwrap();
            damage(&mut skeleton);
            let error = skeleton.check().unwrap_err();
            assert!(error.message.contains(expected), "{error}");
        }
        let nan = Values::Scale(vec![Vec3::NAN]);
        assert!(arm(vec![track(false, &[0.0], nan)]).check().is_err());
        let zero = Values::Rotation(vec![Quat::from_xyzw(0.0, 0.0, 0.0, 0.0)]);
        assert!(arm(vec![track(false, &[0.0], zero)]).check().is_err());
        assert!(Skeleton::check_keys(Skeleton::MAX_KEYS).is_ok());
        assert!(Skeleton::check_keys(Skeleton::MAX_KEYS + 1).is_err());
    }
}
