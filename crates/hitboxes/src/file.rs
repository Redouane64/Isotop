// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The text file that changes the hitboxes of a model.

use std::collections::BTreeMap;
use std::fmt;

use assets::Skeleton;
use glam::Vec3;
use project::{Error, SettingsFile, number_within};
use rigid_api::Limits;
use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};

use crate::ragdoll::{SWING, TWIST};
use crate::{BodyPart, Hitbox};

/// How far from its bone a corner may be, in the units of the bone.
pub const MAX_POSITION: f32 = 1000.0;

#[derive(Deserialize)]
#[serde(transparent)]
struct HitboxFile(BTreeMap<String, Change>);

impl SettingsFile for HitboxFile {
    const FILE: &str = "hitboxes";
}

#[derive(Deserialize)]
#[serde(try_from = "Entry")]
enum Change {
    /// The bone gets no box.
    Skip,
    Set {
        part: Option<BodyPart>,
        corners: Option<(Vec3, Vec3)>,
        joint: Option<JointRule>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, expecting = "a table")]
struct Entry {
    #[serde(default)]
    skip: bool,
    part: Option<BodyPart>,
    min: Option<[Metres; 3]>,
    max: Option<[Metres; 3]>,
    joint: Option<JointRule>,
}

struct Metres(f32);

impl<'de> Deserialize<'de> for Metres {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let most = f64::from(MAX_POSITION);
        number_within(deserializer, -most..=most).map(|n| Self(n as f32))
    }
}

impl TryFrom<Entry> for Change {
    type Error = &'static str;

    fn try_from(entry: Entry) -> Result<Self, &'static str> {
        let corner = |corner: [Metres; 3]| Vec3::from(corner.map(|n| n.0));
        let corners = match (entry.min.map(corner), entry.max.map(corner)) {
            (Some(min), Some(max)) if min.cmplt(max).all() => Some((min, max)),
            (Some(_), Some(_)) => return Err("each number of min must be less than that of max"),
            (None, None) => None,
            _ => return Err("min and max only work together"),
        };
        match (entry.skip, entry.part, corners, entry.joint) {
            (true, None, None, None) => Ok(Self::Skip),
            (true, ..) => Err("a bone with skip = true has nothing else to set"),
            (false, None, None, None) => Err("set part, min and max, joint, or skip"),
            (false, part, corners, joint) => Ok(Self::Set {
                part,
                corners,
                joint,
            }),
        }
    }
}

/// What a text file says about the joint between a bone and those above it.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(try_from = "JointEntry")]
pub struct JointRule {
    pub limits: Limits,
    /// What a hinge turns around, as a direction in the model at rest.
    pub around: Option<Vec3>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, expecting = "a table")]
struct JointEntry {
    swing: Option<Bend>,
    twist: Option<Bend>,
    bend: Option<[Turn; 2]>,
    around: Option<Axis>,
}

/// In degrees.
struct Bend(f32);

impl<'de> Deserialize<'de> for Bend {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        number_within(deserializer, 0.0..=180.0).map(|n| Self(n as f32))
    }
}

/// The same to both sides.
struct Turn(f32);

impl<'de> Deserialize<'de> for Turn {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        number_within(deserializer, -180.0..=180.0).map(|n| Self(n as f32))
    }
}

/// A direction in the model, 1 long.
struct Axis(Vec3);

impl<'de> Deserialize<'de> for Axis {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Direction;
        impl<'de> Visitor<'de> for Direction {
            type Value = Axis;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str(
                    "\"x\", \"y\", \"z\", \"-x\", \"-y\", \"-z\" or three numbers, not all 0",
                )
            }

            fn visit_str<E: de::Error>(self, text: &str) -> Result<Axis, E> {
                let (sign, name) = text.strip_prefix('-').map_or((1.0, text), |n| (-1.0, n));
                let axis = match name {
                    "x" => Vec3::X,
                    "y" => Vec3::Y,
                    "z" => Vec3::Z,
                    _ => return Err(E::invalid_value(de::Unexpected::Other("this text"), &self)),
                };
                Ok(Axis(axis * sign))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut all: A) -> Result<Axis, A::Error> {
                let mut axis = [0.0; 3];
                for (i, number) in axis.iter_mut().enumerate() {
                    let next: Option<Metres> = all.next_element()?;
                    *number = next.ok_or_else(|| de::Error::invalid_length(i, &self))?.0;
                }
                if all.next_element::<Metres>()?.is_some() {
                    return Err(de::Error::invalid_length(4, &self));
                }
                let axis = Vec3::from(axis).try_normalize();
                axis.map(Axis).ok_or_else(|| {
                    de::Error::invalid_value(de::Unexpected::Other("no direction"), &self)
                })
            }
        }
        deserializer.deserialize_any(Direction)
    }
}

impl TryFrom<JointEntry> for JointRule {
    type Error = &'static str;

    fn try_from(entry: JointEntry) -> Result<Self, &'static str> {
        let JointEntry {
            swing,
            twist,
            bend,
            around,
        } = entry;
        let is_ball = swing.is_some() || twist.is_some();
        let (limits, around) = match (bend, around) {
            (None, None) if !is_ball => return Err("set swing and twist, or bend and around"),
            (None, None) => {
                let swing = swing.map_or(SWING, |n| n.0.to_radians());
                let twist = twist.map_or(TWIST, |n| n.0.to_radians());
                (Limits::Ball { swing, twist }, None)
            }
            _ if is_ball => {
                return Err("a joint has either swing and twist, or bend and around");
            }
            (Some([least, most]), Some(_)) if least.0 > most.0 => {
                return Err("the first number of bend must not be more than the second");
            }
            (Some([least, most]), Some(around)) => {
                let (least, most) = (least.0.to_radians(), most.0.to_radians());
                (Limits::Hinge { least, most }, Some(around.0))
            }
            _ => return Err("bend and around only work together"),
        };
        Ok(Self { limits, around })
    }
}

/// Hitboxes, and what was said about the joints of bones.
pub type Changed = (Vec<Hitbox>, BTreeMap<u8, JointRule>);

/// `skeleton` is that of the model with these hitboxes and joints.
pub fn changed(
    hitboxes: &[Hitbox],
    joints: &BTreeMap<u8, JointRule>,
    skeleton: Option<&Skeleton>,
    file: &[u8],
) -> Result<Changed, Error> {
    let HitboxFile(changes) = project::parse(file)?;
    let bones = skeleton.map_or(&[][..], |skeleton| &skeleton.bones);
    let (mut hitboxes, mut joints) = (hitboxes.to_vec(), joints.clone());
    for (name, change) in changes {
        let shown = shown(&name);
        let bone = bones.iter().position(|bone| bone.name == name);
        let Some(bone) = bone.map(|index| index as u8) else {
            let message = format!("the model has no bone \"{shown}\"");
            let fix = "use a name from the command screenshot-model with hitboxes";
            return Err(fail(message, fix));
        };
        if let Change::Set {
            joint: Some(joint), ..
        } = &change
        {
            joints.insert(bone, *joint);
        }
        let found = hitboxes.iter_mut().find(|hitbox| hitbox.bone == bone);
        match (change, found) {
            (Change::Skip, _) => {
                hitboxes.retain(|hitbox| hitbox.bone != bone);
                joints.remove(&bone);
            }
            (Change::Set { part, corners, .. }, Some(hitbox)) => {
                hitbox.part = part.unwrap_or(hitbox.part);
                (hitbox.min, hitbox.max) = corners.unwrap_or((hitbox.min, hitbox.max));
            }
            (
                Change::Set {
                    part: Some(part),
                    corners: Some((min, max)),
                    ..
                },
                None,
            ) => hitboxes.push(Hitbox {
                bone,
                part,
                min,
                max,
            }),
            (Change::Set { .. }, None) => {
                let message = format!("the bone \"{shown}\" has no hitbox to change");
                return Err(fail(message, "set part, min and max to give it one"));
            }
        }
    }
    Ok((hitboxes, joints))
}

/// For a joint of the bone that all others hang on.
pub fn no_joint(bone: &str) -> Error {
    let message = format!(
        "the bone \"{}\" hangs on no other, so it has no joint",
        shown(bone)
    );
    fail(message, "set joint for the bones that hang on it")
}

fn fail(message: String, fix: &str) -> Error {
    Error {
        file: HitboxFile::FILE.into(),
        line: None,
        message,
        fix: Some(fix.into()),
    }
}

/// A name can contain anything, at any length.
fn shown(name: &str) -> String {
    name.escape_debug().take(100).collect()
}
