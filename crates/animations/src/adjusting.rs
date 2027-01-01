// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What changes a pose after the animations: each is a step of its own, such as turning
//! the head to where someone looks. Modules add kinds of them, and the text file about the
//! animations says which ones a model has, and in which order.

use crate::file::MoveName;
use crate::{Acting, AnimationSet, MOVES};
use assets::{Playing, Pose, Skeleton};
use glam::{Mat4, Quat, Vec3};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

/// Changes a pose. The same input has to give the same result, and it remembers nothing,
/// because servers ask for poses at any time in the past.
pub trait Adjust: fmt::Debug + Send + Sync {
    /// Changes a part of the pose by `share`, from 0 to 1. Anything can be in the model, and
    /// a result with infinite numbers is thrown away.
    fn apply(&self, posing: &mut Posing, about: &About, share: f32);

    /// It gives way to an action that moves one of these bones, by their positions in the
    /// skeleton.
    fn rests_on(&self) -> &[usize];
}

type Read = fn(Map<String, Value>, &Skeleton) -> Result<Arc<dyn Adjust>, String>;

/// One kind of them, which a module adds to [`Adjustments`].
#[derive(Clone, Copy)]
pub struct Adjustment {
    /// As `kind` in the text file.
    pub name: &'static str,
    /// The ways to move that it changes unless the text file says something else.
    pub moves: &'static [&'static str],
    /// Reads the other values of its entry in the text file, for a model with this skeleton.
    /// The message says what is wrong with them.
    pub read: Read,
}

/// Every kind that the modules of a program have. They add theirs to the list in
/// [`Importers::slot`](assets::Importers::slot), so that it is there wherever a model is read.
#[derive(Default)]
pub struct Adjustments(Vec<Adjustment>);

impl Adjustments {
    pub const NONE: Self = Self(Vec::new());

    /// Fails if there is one with the same name.
    pub fn add(&mut self, new: Adjustment) -> Result<(), String> {
        match self.0.iter().any(|old| old.name == new.name) {
            true => Err(format!("two modules add the adjustment `{}`", new.name)),
            false => {
                self.0.push(new);
                Ok(())
            }
        }
    }
}

/// An entry of the text file.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Entry {
    kind: String,
    moves: Option<BTreeSet<MoveName>>,
    #[serde(flatten)]
    values: Map<String, Value>,
}

/// An entry, as it is for one skeleton.
#[derive(Clone, Debug)]
pub struct Fitted {
    entry: Entry,
    /// For each of [`MOVES`], whether it changes that.
    moves: [bool; MOVES.len()],
    adjust: Arc<dyn Adjust>,
}

impl PartialEq for Fitted {
    fn eq(&self, other: &Self) -> bool {
        self.entry == other.entry && self.moves == other.moves
    }
}

/// What a pose depends on besides the animations.
#[derive(Clone, Copy, Default)]
pub struct Situation<'a> {
    /// Where someone looks, in radians to the left and up from the front of the model.
    pub look: [f32; 2],
    /// What is below them, seen from the model. `None` if nobody knows.
    pub ground: Option<&'a dyn Ground>,
}

/// The same, for an [`Adjust`].
pub struct About<'a> {
    pub look: [f32; 2],
    pub ground: Option<&'a dyn Ground>,
    acting: Vec<f32>,
}

impl About<'_> {
    /// How much actions decide where a bone is, from 0 to 1.
    pub fn acting(&self, bone: usize) -> f32 {
        self.acting.get(bone).copied().unwrap_or(0.0)
    }
}

pub trait Ground {
    /// The first surface straight below a point, at most this many metres down.
    fn below(&self, from: Vec3, down: f32) -> Option<Surface>;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    pub place: Vec3,
    /// Out of it, with a length of 1.
    pub normal: Vec3,
}

/// A pose while it changes, with the place of each bone in the model.
pub struct Posing<'a> {
    skeleton: &'a Skeleton,
    pose: &'a mut Pose,
    places: Vec<Mat4>,
}

impl<'a> Posing<'a> {
    pub fn new(skeleton: &'a Skeleton, pose: &'a mut Pose) -> Self {
        let places = pose.places(skeleton);
        Self {
            skeleton,
            pose,
            places,
        }
    }

    /// Where a bone is in the model.
    pub fn place(&self, bone: usize) -> Mat4 {
        self.places[bone]
    }

    /// Where a bone starts.
    pub fn point(&self, bone: usize) -> Vec3 {
        self.places[bone].w_axis.truncate()
    }

    /// Turns a bone around its start, and with it all that hangs on it. `by` is seen from
    /// the model.
    pub fn turn(&mut self, bone: usize, by: Quat) {
        let parent = self.parent(bone).map_or(Quat::IDENTITY, |parent| {
            parent.to_scale_rotation_translation().1
        });
        let own = &mut self.pose.bones_mut()[bone].rotation;
        *own = (parent.inverse() * by * parent * *own).normalize();
        self.update(bone);
    }

    /// Moves a bone, and with it all that hangs on it.
    pub fn shift(&mut self, bone: usize, by: Vec3) {
        let parent = self.parent(bone).unwrap_or(Mat4::IDENTITY);
        let by = parent.inverse().transform_vector3(by);
        self.pose.bones_mut()[bone].position += by;
        self.update(bone);
    }

    fn parent(&self, bone: usize) -> Option<Mat4> {
        let parent = self.skeleton.bones[bone].parent?;
        Some(self.places[usize::from(parent)])
    }

    /// Each bone comes after its parent.
    fn update(&mut self, from: usize) {
        for bone in from..self.places.len() {
            let parent = self.parent(bone).unwrap_or(Mat4::IDENTITY);
            self.places[bone] = parent * self.pose.bones()[bone].matrix();
        }
    }

    fn is_finite(&self) -> bool {
        self.places.iter().all(Mat4::is_finite)
    }
}

/// The share of each, after each covered those before it.
fn cover(layers: impl Iterator<Item = (bool, f32)>) -> f32 {
    layers.fold(0.0, |whole, (counts, share)| {
        whole * (1.0 - share) + if counts { share } else { 0.0 }
    })
}

impl AnimationSet {
    /// Finds what the text file says of the steps after the animations, for this skeleton.
    /// Returns the mistakes: an entry with one changes nothing.
    pub fn fit_adjustments(&mut self, skeleton: &Skeleton, known: &Adjustments) -> Vec<String> {
        let mut mistakes = Vec::new();
        self.adjustments.clear();
        for (i, entry) in self.adjust.iter().enumerate() {
            let Some(kind) = known.0.iter().find(|kind| kind.name == entry.kind) else {
                let names: Vec<_> = known.0.iter().map(|kind| kind.name).collect();
                let kind: String = entry.kind.escape_debug().take(100).collect();
                mistakes.push(format!("there is no adjustment \"{kind}\", only {names:?}"));
                continue;
            };
            let moves = std::array::from_fn(|i| match &entry.moves {
                Some(moves) => moves.contains(&MoveName(i)),
                None => kind.moves.contains(&MOVES[i]),
            });
            match (kind.read)(entry.values.clone(), skeleton) {
                Ok(adjust) => self.adjustments.push(Fitted {
                    entry: entry.clone(),
                    moves,
                    adjust,
                }),
                Err(error) => {
                    let error: String = error.escape_debug().take(300).collect();
                    mistakes.push(format!("`adjust` {} ({}): {error}", i + 1, kind.name));
                }
            }
        }
        mistakes
    }

    /// The same as [`Self::pose`], and then what changes it after that, in the order of the
    /// text file.
    pub fn adjusted_pose(
        &self,
        skeleton: &Skeleton,
        playing: &[Playing],
        acting: &[Acting],
        situation: Situation,
    ) -> Pose {
        let mut pose = self.pose(skeleton, playing, acting);
        if self.adjustments.is_empty() {
            return pose;
        }
        let by_actions = |bone: usize| {
            let moves = |act: &Acting| {
                let action = self.action(act.action);
                action.is_some_and(|action| action.moves.get(bone).copied().unwrap_or(false))
            };
            cover(acting.iter().map(|act| (moves(act), act.share)))
        };
        let about = About {
            look: situation.look,
            ground: situation.ground,
            acting: (0..skeleton.bones.len()).map(by_actions).collect(),
        };
        for Fitted { moves, adjust, .. } in &self.adjustments {
            let counts = |name: &str| {
                let index = MOVES.iter().position(|other| *other == name);
                index.is_some_and(|index| moves[index])
            };
            // The first one has nothing below it, whatever its share.
            let layers = playing.iter().enumerate();
            let layers = layers.map(|(i, playing)| {
                let share = if i == 0 { 1.0 } else { playing.share };
                (counts(playing.clip.name), share)
            });
            let rests_on = adjust.rests_on().iter().map(|bone| about.acting(*bone));
            let share = cover(layers) * (1.0 - rests_on.fold(0.0, f32::max));
            if share <= 0.0 {
                continue;
            }
            let before = pose.clone();
            let mut posing = Posing::new(skeleton, &mut pose);
            if !posing.is_finite() {
                break;
            }
            adjust.apply(&mut posing, &about, share);
            if !posing.is_finite() {
                pose = before;
            }
        }
        pose
    }
}
