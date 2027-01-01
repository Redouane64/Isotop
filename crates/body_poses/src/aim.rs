// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Turns the head, and with it the spine, to where someone looks.

use crate::{FRONT, bone, limited, part, read, turn_between, upwards, within};
use animations::{About, Adjust, Adjustment, MOVES, Posing};
use assets::Skeleton;
use glam::{Quat, Vec3};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::f32::consts::PI;
use std::sync::Arc;

pub const AIM: Adjustment = Adjustment {
    name: "aim",
    moves: &MOVES,
    read: |values, skeleton| Ok(Arc::new(Aim::new(values, skeleton)?)),
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields, default)]
struct File {
    front: Option<String>,
    bones: BTreeMap<String, f32>,
    acting: BTreeMap<String, f32>,
    up: f32,
    down: f32,
    side: f32,
}

impl Default for File {
    fn default() -> Self {
        Self {
            front: None,
            bones: BTreeMap::new(),
            acting: BTreeMap::new(),
            up: 60.0,
            down: 60.0,
            side: 70.0,
        }
    }
}

/// How far an animation can turn the head from the front, without less room to look around.
/// In radians.
const BY_ITSELF: f32 = 0.35;

#[derive(Debug)]
struct Aim {
    /// The bone that looks ahead, and what is ahead of it, seen from it.
    front: usize,
    ahead: Vec3,
    /// How much of the way each bone turns, with parents first.
    shares: Vec<(usize, f32)>,
    /// The same for those that do so only as far as an action moves them.
    acting: Vec<(usize, f32)>,
    /// In radians.
    up: f32,
    down: f32,
    side: f32,
    rests_on: [usize; 1],
}

impl Aim {
    fn new(values: Map<String, Value>, skeleton: &Skeleton) -> Result<Self, String> {
        let file: File = read(values)?;
        let name = file.front.ok_or("`front` must name the bone that looks")?;
        let front = bone(skeleton, &name)?;
        let shares = |bones: BTreeMap<String, f32>| {
            let found = bones.into_iter().map(|(name, share)| {
                let share = within(&name, share, 0.0, 1.0)?;
                Ok((bone(skeleton, &name)?, share))
            });
            let mut found = found.collect::<Result<Vec<_>, String>>()?;
            found.sort_unstable_by_key(|(bone, _)| *bone);
            Ok::<_, String>(found)
        };
        let (bones, acting) = (shares(file.bones)?, shares(file.acting)?);
        if bones.is_empty() {
            return Err("`bones` must say which bones turn, and how far".into());
        }
        for (end, _) in bones.iter().chain(&acting).chain(&[(front, 0.0)]) {
            let above: Vec<_> = upwards(skeleton, *end).collect();
            let own = bones.iter().chain(&acting);
            let own = own.filter(|(bone, _)| above.contains(bone));
            if own.map(|(_, share)| share).sum::<f32>() > 1.001 {
                let name = &skeleton.bones[*end].name;
                return Err(format!(
                    "the shares of \"{name}\" and the bones that it hangs on are more than 1 together"
                ));
            }
        }
        let degrees = |name, value| Ok::<_, String>(within(name, value, 0.0, 89.0)?.to_radians());
        let (_, rest, _) =
            (skeleton.bones[front].to_bone.inverse()).to_scale_rotation_translation();
        let top = upwards(skeleton, front).last().unwrap_or(front);
        Ok(Self {
            front,
            ahead: rest.inverse() * FRONT,
            shares: bones,
            acting,
            up: degrees("up", file.up)?,
            down: degrees("down", file.down)?,
            side: within("side", file.side, 0.0, 170.0)?.to_radians(),
            rests_on: [top],
        })
    }

    /// Where to look at most, seen from the model.
    fn way(&self, [left, up]: [f32; 2]) -> Vec3 {
        let left = (left + PI).rem_euclid(2.0 * PI) - PI;
        // Whatever goes around behind the back is followed to the limit. From there, the head
        // slowly turns to the front again, where the other side begins.
        let behind = (left.abs() - self.side).max(0.0) / (PI - self.side);
        let left = left.clamp(-self.side, self.side) * (1.0 - behind);
        let up = up.clamp(-self.down, self.up);
        Vec3::new(left.sin() * up.cos(), -left.cos() * up.cos(), up.sin())
    }
}

impl Adjust for Aim {
    fn apply(&self, posing: &mut Posing, about: &About, share: f32) {
        let (_, now, _) = posing.place(self.front).to_scale_rotation_translation();
        let turn = turn_between(now * self.ahead, self.way(about.look));
        // An animation can look far away from there by itself.
        let most = self.up.max(self.down).max(self.side) + BY_ITSELF;
        let turn = part(limited(turn, most), share);
        let acting = self.acting.iter();
        let acting = acting.map(|(bone, share)| (*bone, share * about.acting(*bone)));
        let mut all: Vec<(usize, f32)> = self.shares.iter().copied().chain(acting).collect();
        all.sort_by_key(|(bone, _)| *bone);
        for (bone, share) in all {
            // All turn around the same axis, so their shares add up on the way to the head.
            let by: Quat = part(turn, share);
            posing.turn(bone, by);
        }
    }

    fn rests_on(&self) -> &[usize] {
        &self.rests_on
    }
}
