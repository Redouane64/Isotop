// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Puts feet on the ground below them, such as on two steps of a stair, and bends the knees
//! for that.

use crate::{FRONT, bone, limited, part, read, turn_between, upwards, within};
use animations::{About, Adjust, Adjustment, Ground, Posing};
use assets::Skeleton;
use glam::{Mat4, Quat, Vec3};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::sync::Arc;

pub const FEET: Adjustment = Adjustment {
    name: "feet",
    moves: &["idle", "walk", "run", "crouch_idle", "crouch_walk"],
    read: |values, skeleton| Ok(Arc::new(Feet::new(values, skeleton)?)),
};

const MAX_LEGS: usize = 8;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    /// The bones of each: thigh, shin and foot, and the toes if there are some.
    legs: Vec<Vec<String>>,
    #[serde(default = "default_reach")]
    reach: f32,
    #[serde(default = "default_tilt")]
    tilt: f32,
}

/// A player stands on the highest step below the whole box around them. On steep stairs, a
/// foot is two steps below that.
fn default_reach() -> f32 {
    0.7
}

fn default_tilt() -> f32 {
    35.0
}

#[derive(Debug)]
struct Leg {
    thigh: usize,
    shin: usize,
    foot: usize,
    toe: Option<usize>,
    /// How high the foot and the toes are in the model while the sole is on the ground.
    foot_height: f32,
    toe_height: f32,
}

#[derive(Debug)]
struct Feet {
    legs: Vec<Leg>,
    /// What moves down if a leg is too short.
    body: usize,
    reach: f32,
    tilt: f32,
    rests_on: Vec<usize>,
}

impl Feet {
    fn new(values: Map<String, Value>, skeleton: &Skeleton) -> Result<Self, String> {
        let file: File = read(values)?;
        if !(1..=MAX_LEGS).contains(&file.legs.len()) {
            return Err(format!("`legs` must list from 1 to {MAX_LEGS}"));
        }
        let legs = file.legs.iter().map(|names| {
            let bones = names.iter().map(|name| bone(skeleton, name));
            let bones = bones.collect::<Result<Vec<_>, _>>()?;
            let (&[thigh, shin, foot], toe) = match &bones[..] {
                [thigh, shin, foot, toe] => (&[*thigh, *shin, *foot], Some(*toe)),
                [thigh, shin, foot] => (&[*thigh, *shin, *foot], None),
                _ => return Err("a leg is a thigh, a shin, a foot, and maybe toes".into()),
            };
            for pair in bones.windows(2) {
                if !upwards(skeleton, pair[1]).skip(1).any(|up| up == pair[0]) {
                    let [above, below] = [pair[0], pair[1]].map(|b| &skeleton.bones[b].name);
                    return Err(format!("the bone \"{below}\" does not hang on \"{above}\""));
                }
            }
            let height = |bone: usize| skeleton.bones[bone].to_bone.inverse().w_axis.z;
            Ok(Leg {
                thigh,
                shin,
                foot,
                toe,
                foot_height: height(foot),
                toe_height: toe.map_or(0.0, height),
            })
        });
        let legs = legs.collect::<Result<Vec<_>, String>>()?;
        let body = upwards(skeleton, legs[0].thigh).last();
        let body = body.filter(|body| legs.iter().all(|leg| leg.thigh != *body));
        let body = body.ok_or("the legs must hang on another bone")?;
        Ok(Self {
            rests_on: legs.iter().map(|leg| leg.foot).collect(),
            legs,
            body,
            reach: within("reach", file.reach, 0.0, 0.8)?,
            tilt: within("tilt", file.tilt, 0.0, 60.0)?.to_radians(),
        })
    }

    /// `None` if there is no ground that the foot can reach.
    fn step(&self, leg: &Leg, posing: &Posing, ground: &dyn Ground) -> Option<Step> {
        let foot = posing.point(leg.foot);
        let above = foot.z - leg.foot_height;
        let (toe, lifted) = match leg.toe.map(|toe| posing.point(toe)) {
            // While a foot rolls off, its toes still stand.
            Some(toe) => (toe, above.min(toe.z - leg.toe_height)),
            None => (foot, above),
        };
        let lifted = lifted.max(0.0);
        // Under the heel, the sole and the tip, and a little before and after them.
        let along = (toe - foot).with_z(0.0);
        let place = |i: usize| foot + along * (i as f32 - 1.5);
        let up = self.reach.min(STEP);
        let found: [Option<Found>; 5] = std::array::from_fn(|i| {
            let from = place(i).with_z(up);
            let surface = ground.below(from, up + self.reach)?;
            let normal = match surface.normal.z > STEEP {
                true => surface.normal,
                false => Vec3::Z,
            };
            // Below the ankle, if it went on like this.
            let away = (foot - surface.place).with_z(0.0);
            let height = surface.place.z - normal.dot(away) / normal.z;
            let height = height.clamp(-self.reach, up);
            Some(Found { height, normal })
        });
        let highest = found[1..4].iter().flatten();
        let highest = highest.max_by(|a, b| a.height.total_cmp(&b.height));
        let highest = highest?;
        // The ground below a foot in the air changes at once at the edge of a step. The mean
        // of a longer part changes more slowly.
        let weights = [1.0, 2.0, 3.0, 2.0, 1.0];
        let near = found.iter().zip(weights);
        let near = near.filter_map(|(found, weight)| Some((found.as_ref()?.height, weight)));
        let (sum, whole) = near.fold((0.0, 0.0), |(sum, whole), (height, weight)| {
            (sum + height * weight, whole + weight)
        });
        let flies = (lifted / FLIES).min(1.0);
        let height = highest.height + (sum / whole - highest.height) * flies;
        // Seen from the ankle, the sole is further down on a slope.
        let slope = leg.foot_height.max(0.0) * (1.0 / highest.normal.z - 1.0) * (1.0 - flies);
        let tilt = limited(turn_between(Vec3::Z, highest.normal), self.tilt);
        Some(Step {
            up: height + slope,
            tilt: part(tilt, 1.0 - flies),
        })
    }
}

/// Players step no higher than this, in metres. What is higher is in their way, and a foot
/// that swings ahead of them must not jump onto it.
const STEP: f32 = 0.46;
/// A foot that is this far above the ground is on its way, in metres.
const FLIES: f32 = 0.08;
/// The normal of a steeper surface points up less than this. Feet don't lie flat on it.
const STEEP: f32 = 0.5;
/// How straight a leg gets, compared with its length, unless the animation makes it so.
const STRAIGHT: f32 = 0.985;
/// Less changes nothing, in metres.
const LEAST: f32 = 1e-4;

struct Found {
    height: f32,
    normal: Vec3,
}

/// What the ground does to a foot.
#[derive(Clone, Copy)]
struct Step {
    up: f32,
    tilt: Quat,
}

fn rotation(place: Mat4) -> Quat {
    place.to_scale_rotation_translation().1
}

impl Adjust for Feet {
    fn apply(&self, posing: &mut Posing, about: &About, share: f32) {
        let Some(ground) = about.ground else {
            return;
        };
        let steps = self.legs.iter().map(|leg| self.step(leg, posing, ground));
        let steps: Vec<Option<Step>> = steps.collect();
        // A foot over an edge hangs beside the one that stands.
        let heights = steps.iter().flatten().map(|step| step.up);
        let lowest = heights.reduce(f32::min).unwrap_or(0.0);
        let steps = steps.into_iter().map(|step| {
            let Step { up, tilt } = step.unwrap_or(Step {
                up: lowest,
                tilt: Quat::IDENTITY,
            });
            Step {
                up: up * share,
                tilt: part(tilt, share),
            }
        });
        let steps: Vec<Step> = steps.collect();
        if steps
            .iter()
            .all(|s| s.up.abs() < LEAST && s.tilt.is_near_identity())
        {
            return;
        }
        // Where each foot has to be, and how long its leg can get for that.
        let ways = self.legs.iter().zip(&steps).map(|(leg, step)| {
            let [hip, knee, foot] = [leg.thigh, leg.shin, leg.foot].map(|b| posing.point(b));
            let whole = hip.distance(knee) + knee.distance(foot);
            let longest = (whole * STRAIGHT).max(hip.distance(foot));
            (
                hip,
                foot + Vec3::Z * step.up,
                longest,
                rotation(posing.place(leg.foot)),
            )
        });
        let ways: Vec<_> = ways.collect();
        // No further down than the lower foot needs.
        let down = ways.iter().map(|(hip, foot, longest, _)| {
            let aside = (*hip - *foot).with_z(0.0).length_squared();
            let high = (longest * longest - aside).max(0.0).sqrt();
            hip.z - foot.z - high
        });
        let down = down.fold(0.0, f32::max).min(self.reach);
        if down > 0.0 {
            posing.shift(self.body, Vec3::NEG_Z * down);
        }
        for ((leg, step), (_, foot, _, turned)) in self.legs.iter().zip(&steps).zip(ways) {
            bend(posing, leg, foot);
            let now = rotation(posing.place(leg.foot));
            posing.turn(leg.foot, step.tilt * turned * now.inverse());
        }
    }

    fn rests_on(&self) -> &[usize] {
        &self.rests_on
    }
}

/// Turns the thigh and the shin so that the foot gets to a place. The knee goes on pointing
/// the same way.
fn bend(posing: &mut Posing, leg: &Leg, to: Vec3) {
    let [hip, knee, foot] = [leg.thigh, leg.shin, leg.foot].map(|bone| posing.point(bone));
    let (thigh, shin) = (hip.distance(knee), knee.distance(foot));
    let Some(way) = (to - hip).try_normalize() else {
        return;
    };
    // At least as far as the difference, or there is no such triangle.
    let least = (thigh - shin).abs() + LEAST;
    let far = to.distance(hip).min(thigh + shin).max(least);
    // A model from a stranger can be larger than numbers get.
    if !far.is_finite() {
        return;
    }
    let before = (foot - hip).normalize_or_zero();
    let aside = (knee - hip) - before * (knee - hip).dot(before);
    // For a leg that is straight, knees bend to the front.
    let aside = turn_between(before, way) * (aside + FRONT * (1e-3 * thigh));
    let aside = (aside - way * aside.dot(way)).normalize_or_zero();
    let along = (thigh * thigh - shin * shin + far * far) / (2.0 * far);
    let out = (thigh * thigh - along * along).max(0.0).sqrt();
    let knee_to = hip + way * along + aside * out;
    posing.turn(leg.thigh, turn_between(knee - hip, knee_to - hip));
    let (knee, foot) = (posing.point(leg.shin), posing.point(leg.foot));
    posing.turn(leg.shin, turn_between(foot - knee, hip + way * far - knee));
}
