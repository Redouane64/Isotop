// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The text file that changes the hitboxes of a model.

use std::collections::BTreeMap;

use assets::Skeleton;
use glam::Vec3;
use project::{Error, SettingsFile, number_within};
use serde::{Deserialize, Deserializer};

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
        match (entry.skip, entry.part, corners) {
            (true, None, None) => Ok(Self::Skip),
            (true, ..) => Err("a bone with skip = true has nothing else to set"),
            (false, None, None) => Err("set part, min and max, or skip"),
            (false, part, corners) => Ok(Self::Set { part, corners }),
        }
    }
}

/// `skeleton` is that of the model with these hitboxes.
pub fn changed(
    hitboxes: &[Hitbox],
    skeleton: Option<&Skeleton>,
    file: &[u8],
) -> Result<Vec<Hitbox>, Error> {
    let HitboxFile(changes) = project::parse(file)?;
    let bones = skeleton.map_or(&[][..], |skeleton| &skeleton.bones);
    let mut hitboxes = hitboxes.to_vec();
    for (name, change) in changes {
        // It can contain anything, at any length.
        let shown: String = name.escape_debug().take(100).collect();
        let fail = |message: String, fix: &str| Error {
            file: HitboxFile::FILE.into(),
            line: None,
            message,
            fix: Some(fix.into()),
        };
        let bone = bones.iter().position(|bone| bone.name == name);
        let Some(bone) = bone.map(|index| index as u8) else {
            let message = format!("the model has no bone \"{shown}\"");
            let fix = "use a name from the command screenshot-model with hitboxes";
            return Err(fail(message, fix));
        };
        let found = hitboxes.iter_mut().find(|hitbox| hitbox.bone == bone);
        match (change, found) {
            (Change::Skip, _) => hitboxes.retain(|hitbox| hitbox.bone != bone),
            (Change::Set { part, corners }, Some(hitbox)) => {
                hitbox.part = part.unwrap_or(hitbox.part);
                (hitbox.min, hitbox.max) = corners.unwrap_or((hitbox.min, hitbox.max));
            }
            (
                Change::Set {
                    part: Some(part),
                    corners: Some((min, max)),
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
    Ok(hitboxes)
}
