// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Finds the hitboxes of a model from the points that follow its bones.

use assets::{Model, Skeleton};
use glam::{Mat4, Vec3};

use crate::{BodyPart, Hitbox};

/// Bones with a smaller part of the model get no box of their own. Their points
/// belong to the box of the bone that they hang on.
const SMALLEST: f32 = 0.08;

/// Words in the names of bones. The first that fits counts, so what other words
/// contain comes last.
const WORDS: [(&str, BodyPart); 27] = [
    ("forearm", BodyPart::Arms),
    ("head", BodyPart::Head),
    ("neck", BodyPart::Head),
    ("jaw", BodyPart::Head),
    ("hand", BodyPart::Arms),
    ("elbow", BodyPart::Arms),
    ("wrist", BodyPart::Arms),
    ("finger", BodyPart::Arms),
    ("thumb", BodyPart::Arms),
    ("leg", BodyPart::Legs),
    ("thigh", BodyPart::Legs),
    ("knee", BodyPart::Legs),
    ("shin", BodyPart::Legs),
    ("calf", BodyPart::Legs),
    ("foot", BodyPart::Legs),
    ("ankle", BodyPart::Legs),
    ("toe", BodyPart::Legs),
    ("chest", BodyPart::Chest),
    ("shoulder", BodyPart::Chest),
    ("clavicle", BodyPart::Chest),
    ("breast", BodyPart::Chest),
    ("pelvis", BodyPart::Stomach),
    ("hip", BodyPart::Stomach),
    ("spine", BodyPart::Stomach),
    ("abdomen", BodyPart::Stomach),
    ("stomach", BodyPart::Stomach),
    ("arm", BodyPart::Arms),
];

/// Bones whose names say nothing belong to the part of the one they hang on.
fn parts(skeleton: &Skeleton) -> Vec<BodyPart> {
    let mut parts: Vec<BodyPart> = Vec::with_capacity(skeleton.bones.len());
    for bone in &skeleton.bones {
        let name = bone.name.to_lowercase();
        let found = WORDS.iter().find(|(word, _)| name.contains(word));
        let parent = bone.parent.map(|parent| parts[usize::from(parent)]);
        let part = found.map(|(_, part)| *part).or(parent);
        parts.push(part.unwrap_or(BodyPart::Chest));
    }
    parts
}

pub fn hitboxes(model: &Model) -> Vec<Hitbox> {
    let shapes = model.skeleton.as_ref().map(Skeleton::resting_shapes);
    let shapes = shapes.unwrap_or_default();
    // As it looks at rest, with the shapes that show then.
    let places = model.meshes.iter().map(|mesh| {
        let points = mesh.shaped(&shapes).into_iter();
        points.map(|point| Vec3::from(point.position)).collect()
    });
    let places: Vec<Vec<Vec3>> = places.collect();
    let all = places.concat();
    let Some(skeleton) = &model.skeleton else {
        return vec![around(0, BodyPart::Chest, &all, &Mat4::IDENTITY)];
    };
    let mut of_bone: Vec<Vec<Vec3>> = vec![Vec::new(); skeleton.bones.len()];
    for (mesh, places) in model.meshes.iter().zip(&places) {
        for triangle in &mesh.triangles {
            // One between two bones belongs to both, so that no gap is left.
            let corners = triangle.map(|i| places[i as usize]);
            // The bone that a point follows most comes first.
            let mut bones = triangle.map(|i| usize::from(mesh.skins[i as usize].bones[0]));
            bones.sort_unstable();
            for bones in bones.chunk_by(|a, b| a == b) {
                of_bone[bones[0]].extend(corners);
            }
        }
    }
    let smallest = longest_side(&all) * SMALLEST;
    // Each comes after its parent, so points can go up more than one bone.
    for (index, bone) in skeleton.bones.iter().enumerate().rev() {
        if let Some(parent) = bone.parent
            && longest_side(&of_bone[index]) < smallest
        {
            let points = std::mem::take(&mut of_bone[index]);
            of_bone[usize::from(parent)].extend(points);
        }
    }
    let parts = parts(skeleton);
    let bones = skeleton.bones.iter().zip(&of_bone).enumerate();
    bones
        .filter(|(_, (_, points))| !points.is_empty())
        .map(|(index, (bone, points))| around(index as u8, parts[index], points, &bone.to_bone))
        .collect()
}

fn corners(points: impl Iterator<Item = Vec3>) -> (Vec3, Vec3) {
    points.fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(min, max), at| {
        (min.min(at), max.max(at))
    })
}

/// 0 without points.
fn longest_side(points: &[Vec3]) -> f32 {
    let (min, max) = corners(points.iter().copied());
    (max - min).max_element().max(0.0)
}

fn around(bone: u8, part: BodyPart, points: &[Vec3], to_bone: &Mat4) -> Hitbox {
    let (min, max) = corners(points.iter().map(|at| to_bone.transform_point3(*at)));
    Hitbox {
        bone,
        part,
        min,
        max,
    }
}
