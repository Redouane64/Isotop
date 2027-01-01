// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The boxes that a line at a player can hit. They follow the bones of the model,
//! and servers and clients find them in the same way. `docs/models.md` describes
//! them.

mod file;
mod fit;
mod ragdoll;

use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use animations::{AnimationSet, Ground, Look, PLAYER_MODEL};
use assets::{Assets, Error, Live, Model, Pose, Skeleton};
use game_shared::{Figure, Limp};
use glam::{Mat4, Quat, Vec3};
use rigid_api::{Assembly, Place};
use serde::{Deserialize, Serialize};

use file::JointRule;
use ragdoll::Ragdoll;

pub use file::MAX_POSITION;

/// Far more than the text file about a model needs.
const MAX_FILE_BYTES: usize = 64 * 1024;

/// What was hit, so that a game can treat the head differently.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyPart {
    Head,
    Chest,
    Stomach,
    Arms,
    Legs,
}

/// A box that follows a bone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hitbox {
    pub bone: u8,
    pub part: BodyPart,
    /// Its corners, seen from the bone.
    pub min: Vec3,
    pub max: Vec3,
}

/// The hitboxes of a model, and what moves them.
#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    /// Without one, all hitboxes stay where they are in the model.
    skeleton: Option<Skeleton>,
    animations: Arc<AnimationSet>,
    hitboxes: Vec<Hitbox>,
    /// What the text file says about the joints above bones.
    joints: BTreeMap<u8, JointRule>,
    /// From all of the above except the animations. None if its numbers are not possible.
    ragdoll: Option<Arc<Ragdoll>>,
    /// Someone who ducks is only this high, compared with standing. A skeleton
    /// has animations for that instead.
    ducked_height: f32,
}

/// The players of a project: what they look like, and what lines at them can hit.
pub struct Player {
    pub look: Look,
    pub body: Arc<Body>,
}

impl Player {
    /// What is wrong with a file is in the log.
    pub fn load(assets: &Assets) -> Self {
        let look = Look::load(assets);
        let body = match &look.model {
            Some(model) => Body {
                animations: Arc::clone(&look.animations),
                ..Body::with_file(model, PLAYER_MODEL, assets)
            },
            None => Body::default(),
        };
        let body = Arc::new(body);
        Self { look, body }
    }

    /// The same, for a game in which the files can change. A server and a client in one
    /// program that use the same [`Assets`] share it.
    pub fn follow(assets: &Assets) -> Live<Self> {
        assets.follow(PLAYER_MODEL, Self::load)
    }
}

/// Where something came to a hitbox.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub part: BodyPart,
    pub place: Vec3,
    /// How much of the way it is there, from 0 to 1.
    pub share: f32,
}

impl Default for Body {
    /// Of the simple figure that stands for players without a model.
    fn default() -> Self {
        let hitbox = |part, low, high, (width, depth): (f32, f32)| Hitbox {
            bone: 0,
            part,
            min: Vec3::new(-width / 2.0, -depth / 2.0, low),
            max: Vec3::new(width / 2.0, depth / 2.0, high),
        };
        let hitboxes = vec![
            hitbox(BodyPart::Legs, 0.0, 0.84, (0.46, 0.3)),
            hitbox(BodyPart::Chest, 0.84, 1.44, (0.62, 0.36)),
            hitbox(BodyPart::Head, 1.44, 1.78, (0.28, 0.32)),
        ];
        let joints = BTreeMap::new();
        Self {
            skeleton: None,
            animations: Arc::default(),
            ragdoll: Ragdoll::new(&hitboxes, &joints, None).map(Arc::new),
            hitboxes,
            joints,
            ducked_height: physics_api::DUCKED_HEIGHT / physics_api::STANDING_HEIGHT,
        }
    }
}

impl Body {
    /// Finds the hitboxes of a model by itself.
    pub fn new(model: &Model) -> Self {
        let (hitboxes, joints) = (fit::hitboxes(model), BTreeMap::new());
        let skeleton = model.skeleton.clone();
        Self {
            animations: Arc::default(),
            ragdoll: Ragdoll::new(&hitboxes, &joints, skeleton.as_ref()).map(Arc::new),
            skeleton,
            hitboxes,
            joints,
            ducked_height: 1.0,
        }
    }

    /// Of the players in a project. What is wrong with a file is in the log.
    pub fn load(assets: &Assets) -> Self {
        Arc::unwrap_or_clone(Player::load(assets).body)
    }

    /// Of a model with this name, as the text file beside it changes them. If that
    /// has a mistake, the log says so, and the hitboxes are as without it.
    pub fn with_file(model: &Model, name: &str, assets: &Assets) -> Self {
        let mut body = Self::new(model);
        let file = file_name(name);
        let result = match assets.read(&file, MAX_FILE_BYTES) {
            Err(Error::Missing) => return body,
            Err(error) => Err(error.to_string()),
            Ok(bytes) => body.change(&bytes).map_err(|error| error.to_string()),
        };
        if let Err(error) = result {
            tracing::warn!(file, error, "the hitboxes stay as they were found");
        }
        body
    }

    /// Changes what a text file names, or nothing if that has a mistake.
    pub fn change(&mut self, file: &[u8]) -> Result<(), project::Error> {
        let skeleton = self.skeleton.as_ref();
        let (hitboxes, joints) = file::changed(&self.hitboxes, &self.joints, skeleton, file)?;
        let ragdoll = Ragdoll::new(&hitboxes, &joints, skeleton).map(Arc::new);
        if let Some(top) = ragdoll.as_ref().map(|ragdoll| ragdoll.top)
            && let Some(skeleton) = skeleton
            && joints.contains_key(&top)
        {
            let name = &skeleton.bones[usize::from(top)].name;
            return Err(file::no_joint(name));
        }
        self.ragdoll = ragdoll;
        (self.hitboxes, self.joints) = (hitboxes, joints);
        Ok(())
    }

    pub fn animations(&self) -> &Arc<AnimationSet> {
        &self.animations
    }

    pub fn hitboxes(&self) -> &[Hitbox] {
        &self.hitboxes
    }

    /// Where the bone of each of `hitboxes` is in the world. `ground` is as for
    /// [`Figure::pose`], here and below.
    pub fn places(&self, figure: &Figure, ground: Option<&dyn Ground>) -> Vec<Mat4> {
        let Some(skeleton) = &self.skeleton else {
            let squash = if figure.ducked && figure.limp.is_none() {
                self.ducked_height
            } else {
                1.0
            };
            let place = figure.place() * Mat4::from_scale(Vec3::new(1.0, 1.0, squash));
            return vec![place; self.hitboxes.len()];
        };
        let pose = figure.pose(&self.animations, skeleton, ground);
        let mut places = self.places_in(Some(&pose));
        let whole = figure.place();
        places.iter_mut().for_each(|place| *place = whole * *place);
        places
    }

    /// For each bone with a parent, where the parent and the bone are in the world.
    /// Nothing without a skeleton.
    pub fn bones(&self, figure: &Figure, ground: Option<&dyn Ground>) -> Vec<[Vec3; 2]> {
        let Some(skeleton) = &self.skeleton else {
            return Vec::new();
        };
        let pose = figure.pose(&self.animations, skeleton, ground);
        let (places, whole) = (pose.places(skeleton), figure.place());
        let place = |bone: usize| whole.transform_point3(places[bone].w_axis.truncate());
        let bones = skeleton.bones.iter().enumerate();
        let bones = bones.filter_map(|(i, bone)| Some([place(bone.parent?.into()), place(i)]));
        bones.collect()
    }

    /// Where they are in the model, for a pose of its skeleton. Without one, they
    /// stay where they are.
    pub fn places_in(&self, pose: Option<&Pose>) -> Vec<Mat4> {
        let moved = self.skeleton.as_ref().zip(pose);
        let bones = moved.map(|(skeleton, pose)| pose.places(skeleton));
        let hitboxes = self.hitboxes.iter().map(|hitbox| match &bones {
            Some(bones) => bones[usize::from(hitbox.bone)],
            None => Mat4::IDENTITY,
        });
        hitboxes.collect()
    }

    /// What falls when this figure becomes a ragdoll: one part for each bone with hitboxes,
    /// exactly where the bone is now, and all with the same velocity. A figure that is one
    /// already starts from how it lies. `None` if the model has no hitboxes, or so large or
    /// small ones that nothing can move them.
    pub fn assembly(
        &self,
        figure: &Figure,
        ground: Option<&dyn Ground>,
        velocity: Vec3,
    ) -> Option<Assembly> {
        let ragdoll = self.ragdoll.as_ref()?;
        let whole = figure.place();
        let bones = match &self.skeleton {
            Some(skeleton) => figure
                .pose(&self.animations, skeleton, ground)
                .places(skeleton),
            None => vec![Mat4::IDENTITY],
        };
        ragdoll.assembly(|bone| whole * bones[usize::from(bone)], velocity)
    }

    /// Of [`Self::assembly`], which is 0 if there is none.
    pub fn part_count(&self) -> usize {
        self.ragdoll.as_ref().map_or(0, |ragdoll| ragdoll.len())
    }

    /// For [`Figure::limp`], from where the parts of [`Self::assembly`] are in the world.
    /// `None` if there are more or fewer of them, or a number is none.
    pub fn limp(&self, parts: &[Place]) -> Option<Limp> {
        self.ragdoll.as_ref()?.limp(parts)
    }

    /// The same, from where the first part is and how each is turned. Their joints say where
    /// the others are.
    pub fn limp_from_turns(&self, first: Vec3, turns: &[Quat]) -> Option<Limp> {
        self.ragdoll.as_ref()?.limp_from_turns(first, turns)
    }

    /// The first hitbox on the straight way from `from` to `to`.
    pub fn trace(
        &self,
        figure: &Figure,
        ground: Option<&dyn Ground>,
        from: Vec3,
        to: Vec3,
    ) -> Option<Hit> {
        self.trace_again(figure, &OnceCell::new(), ground, from, to)
    }

    /// The same, for many ways to the same figure. `places` keeps what
    /// [`Self::places`] found, which costs the most.
    pub fn trace_again(
        &self,
        figure: &Figure,
        places: &OnceCell<Vec<Mat4>>,
        ground: Option<&dyn Ground>,
        from: Vec3,
        to: Vec3,
    ) -> Option<Hit> {
        // Much cheaper than finding out how the bones are.
        let (min, max) = figure.around();
        enters(from, to - from, min, max)?;
        let places = places.get_or_init(|| self.places(figure, ground));
        let hits = self.hitboxes.iter().zip(places);
        let hits = hits.filter_map(|(hitbox, place)| {
            let to_bone = place.inverse();
            let start = to_bone.transform_point3(from);
            let way = to_bone.transform_vector3(to - from);
            let share = enters(start, way, hitbox.min, hitbox.max)?;
            Some(Hit {
                part: hitbox.part,
                place: from + (to - from) * share,
                share,
            })
        });
        hits.min_by(|a, b| a.share.total_cmp(&b.share))
    }
}

/// The share of a way after which it gets into a box, which is 0 if it starts
/// inside. `None` if it stays outside, or if a number is none, which a model with
/// huge numbers can cause.
fn enters(from: Vec3, way: Vec3, min: Vec3, max: Vec3) -> Option<f32> {
    if !from.is_finite() || !way.is_finite() || !min.cmple(max).all() {
        return None;
    }
    let (mut first, mut last) = (0.0f32, 1.0f32);
    for axis in 0..3 {
        if way[axis] == 0.0 {
            if from[axis] < min[axis] || from[axis] > max[axis] {
                return None;
            }
            continue;
        }
        let one = (min[axis] - from[axis]) / way[axis];
        let other = (max[axis] - from[axis]) / way[axis];
        first = first.max(one.min(other));
        last = last.min(one.max(other));
    }
    (first <= last).then_some(first)
}

/// `models/player.hitboxes.toml` for `models/player.glb`.
fn file_name(model: &str) -> String {
    let stem = model.rsplit_once('.').map_or(model, |(stem, _)| stem);
    format!("{stem}.hitboxes.toml")
}
