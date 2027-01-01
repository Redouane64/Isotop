// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lets bodies look where they aim, and puts their feet on uneven ground. The text file about
//! the animations of a model asks for either, as `docs/models.md` describes. Without that,
//! nothing here changes a pose.

mod aim;
mod feet;

use animations::{Adjustment, Adjustments};
use assets::{Importers, Skeleton};
use glam::{Quat, Vec3};
use modules::{Info, Module, RegisterError, Registry};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

pub struct BodyPosesModule;

impl Module for BodyPosesModule {
    fn info(&self) -> Info {
        Info {
            name: "body_poses",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let known = registry.slot::<Importers>().slot::<Adjustments>();
        for adjustment in ADJUSTMENTS {
            known.add(adjustment)?;
        }
        Ok(())
    }
}

pub const ADJUSTMENTS: [Adjustment; 2] = [aim::AIM, feet::FEET];

/// Of a model.
const FRONT: Vec3 = Vec3::NEG_Y;

fn read<T: DeserializeOwned>(values: Map<String, Value>) -> Result<T, String> {
    serde_json::from_value(Value::Object(values)).map_err(|error| error.to_string())
}

fn bone(skeleton: &Skeleton, name: &str) -> Result<usize, String> {
    let found = skeleton.bones.iter().position(|bone| bone.name == name);
    found.ok_or_else(|| format!("the model has no bone \"{name}\""))
}

/// A bone, its parent, and so on.
fn upwards(skeleton: &Skeleton, bone: usize) -> impl Iterator<Item = usize> {
    std::iter::successors(Some(bone), |bone| {
        skeleton.bones[*bone].parent.map(usize::from)
    })
}

fn within(name: &str, value: f32, least: f32, most: f32) -> Result<f32, String> {
    match (least..=most).contains(&value) {
        true => Ok(value),
        false => Err(format!("`{name}` must be from {least} to {most}")),
    }
}

/// A share of a turn.
fn part(turn: Quat, share: f32) -> Quat {
    Quat::IDENTITY.slerp(turn, share)
}

/// The same turn, but not by more than this angle.
fn limited(turn: Quat, most: f32) -> Quat {
    let angle = Quat::IDENTITY.angle_between(turn);
    match angle > most {
        true => part(turn, most / angle),
        false => turn,
    }
}

/// The shortest turn from one direction to another. None if either has no length.
fn turn_between(from: Vec3, to: Vec3) -> Quat {
    match (from.try_normalize(), to.try_normalize()) {
        (Some(from), Some(to)) => Quat::from_rotation_arc(from, to),
        _ => Quat::IDENTITY,
    }
}
