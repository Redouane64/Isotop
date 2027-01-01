// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a map needs to know of a model. The cache keeps it, because loading the whole
//! model takes much longer, above all its pictures.

use assets::{Asset, Assets, Error, Mistake, Model, Skeleton, Transparency};
use glam::Vec3;
use map_api::{ModelShape, Reach};
use std::sync::Arc;

/// Raise the version whenever the same model would give another outline.
const RECIPE: (&str, u32) = ("outline", 2);

/// In metres from the origin, more than any point of a model: at rest, every shape key
/// can move it from one side of the largest model to the other, ten times over. Twice
/// that, because numbers are rounded.
const FARTHEST: f32 =
    2.0 * Model::MAX_POSITION * (1.0 + 2.0 * Skeleton::MAX_SHAPES as f32 * Skeleton::MAX_WEIGHT);

const TRIANGLE_BYTES: usize = 9 * 4;

/// The surface of a model at rest, and what players bump into.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelOutline {
    pub shape: ModelShape,
    pub reach: Reach,
    /// The names of all animations.
    pub animations: Arc<[String]>,
}

impl ModelOutline {
    /// That of a file, such as `models/barrel.glb`.
    pub fn load(file: &str, assets: &Assets) -> Result<Self, Error> {
        assets.derive_from(file, RECIPE, Self::of)
    }

    fn of(mut model: Model) -> Result<Self, Mistake> {
        // Nobody looks at them, and `at_rest` would copy them.
        model.textures.clear();
        let animations = model.skeleton.iter().flat_map(|s| &s.animations);
        let animations = animations.map(|a| a.name.clone()).collect();
        let model = model.at_rest();
        let points = model.meshes.iter().flat_map(|mesh| &mesh.points);
        let reach = Reach::of(points.map(|point| point.position.into()));
        let reach = reach.ok_or("has no points")?;
        let [min, max] = model.bounds().map(Vec3::from);
        let solid = model.meshes.iter();
        let solid = solid.filter(|mesh| mesh.transparency == Transparency::None);
        let opaque = solid.flat_map(|mesh| {
            let corner = |i: u32| Vec3::from(mesh.points[i as usize].position);
            mesh.triangles.iter().map(move |t| t.map(corner))
        });
        let opaque = opaque.collect();
        let shape = ModelShape { min, max, opaque };
        Ok(Self {
            shape,
            reach,
            animations,
        })
    }
}

/// The names of the animations, from a file that can come from a stranger, and the rest
/// of it.
fn names(rest: &[u8]) -> Option<(Arc<[String]>, &[u8])> {
    let (count, mut rest) = rest.split_first_chunk()?;
    let count = u16::from_le_bytes(*count).into();
    if count > Skeleton::MAX_ANIMATIONS {
        return None;
    }
    let mut names = Vec::with_capacity(count);
    for _ in 0..count {
        let (length, after) = rest.split_first()?;
        let (name, after) = after.split_at_checked((*length).into())?;
        names.push(str::from_utf8(name).ok()?.to_owned());
        rest = after;
    }
    Some((names.into(), rest))
}

/// The box, how far the model reaches in each direction, the names of its animations,
/// each after its length, and then the triangles.
impl Asset for ModelOutline {
    const KIND: &'static str = "model outline";
    const FORMAT: u32 = 2;
    /// All triangles of the largest model, and room for what comes before them.
    const MAX_FILE_BYTES: usize =
        Model::MAX_TRIANGLES * TRIANGLE_BYTES + Skeleton::MAX_ANIMATIONS * 256 + 1024;

    fn encode(&self) -> Vec<u8> {
        let ModelShape { min, max, opaque } = &self.shape;
        let mut bytes = Vec::new();
        for corner in [min, max] {
            bytes.extend(corner.to_array().iter().flat_map(|n| n.to_le_bytes()));
        }
        let ranges = self.reach.ranges().iter();
        bytes.extend(ranges.flat_map(|(min, max)| [min.to_le_bytes(), max.to_le_bytes()].concat()));
        bytes.extend((self.animations.len() as u16).to_le_bytes());
        for name in self.animations.iter() {
            bytes.push(name.len() as u8);
            bytes.extend(name.bytes());
        }
        for corner in opaque.as_flattened() {
            bytes.extend(corner.to_array().iter().flat_map(|n| n.to_le_bytes()));
        }
        bytes
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let (corners, rest) = bytes.split_first_chunk::<24>().ok_or("ends too early")?;
        let (ranges, rest) = rest.split_first_chunk::<208>().ok_or("ends too early")?;
        let (animations, rest) = names(rest).ok_or("has wrong names of animations")?;
        let (triangles, wrong) = rest.as_chunks::<TRIANGLE_BYTES>();
        if !wrong.is_empty() || triangles.len() > Model::MAX_TRIANGLES {
            return Err("has the wrong size".into());
        }
        let corner = |bytes: &[u8; 12]| {
            let mut numbers = bytes.as_chunks().0.iter().map(|n| f32::from_le_bytes(*n));
            Vec3::from_array(std::array::from_fn(|_| numbers.next().unwrap()))
        };
        let near = |corner: &Vec3| corner.to_array().iter().all(|n| n.abs() <= FARTHEST);
        let corners = corners.as_chunks().0;
        let [min, max] = [corner(&corners[0]), corner(&corners[1])];
        let opaque = triangles.iter().map(|triangle| {
            let corners = triangle.as_chunks().0;
            [0, 1, 2].map(|i| corner(&corners[i]))
        });
        let opaque: Vec<_> = opaque.collect();
        if ![min, max].iter().chain(opaque.as_flattened()).all(near) {
            return Err("has a corner in an impossible place".into());
        }
        let shape = ModelShape { min, max, opaque };
        let mut numbers = ranges.as_chunks().0.iter().map(|n| f64::from_le_bytes(*n));
        let mut number = || numbers.next().unwrap();
        let ranges = std::array::from_fn(|_| (number(), number()));
        // Or players would bump into something else than what they see.
        let reach = Reach::from_ranges(ranges, &shape).ok_or("does not fit its triangles")?;
        Ok(Self {
            shape,
            reach,
            animations,
        })
    }

    /// Never used, because `load` returns the error instead.
    fn placeholder() -> Self {
        Self::of(Model::placeholder()).expect("a cube has points")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With points in places that are rounded, and one part that light gets through.
    fn outline() -> ModelOutline {
        let mut model = Model::placeholder();
        let mut glass = model.meshes[0].clone();
        glass.transparency = Transparency::Blended;
        for (i, point) in glass.points.iter_mut().enumerate() {
            point.position = point.position.map(|n| n * 1.1 + (i as f32).sqrt());
        }
        model.meshes.push(glass);
        ModelOutline {
            animations: ["Fan Action", "é"].map(String::from).into(),
            ..ModelOutline::of(model).unwrap()
        }
    }

    #[test]
    fn it_is_the_same_after_it_was_kept() {
        let outline = outline();
        let bytes = outline.encode();
        let read = ModelOutline::decode(&bytes).unwrap();
        assert_eq!(read, outline);
        assert_eq!(read.encode(), bytes, "every bit");
    }

    #[test]
    fn the_largest_fits_into_a_file() {
        let mut outline = outline();
        outline.shape.opaque = vec![outline.shape.opaque[0]; Model::MAX_TRIANGLES];
        outline.animations = vec!["a".repeat(255); Skeleton::MAX_ANIMATIONS].into();
        let bytes = outline.encode();
        assert!(bytes.len() + 100 < ModelOutline::MAX_FILE_BYTES);
        assert_eq!(ModelOutline::decode(&bytes), Ok(outline));
        let more = [&bytes[..], &bytes[bytes.len() - TRIANGLE_BYTES..]].concat();
        assert!(ModelOutline::decode(&more).is_err());
    }

    #[test]
    fn a_damaged_one_is_refused() {
        let good = outline();
        let bytes = good.encode();
        for size in [0, 23, 24, 231, bytes.len() - 1] {
            assert!(ModelOutline::decode(&bytes[..size]).is_err(), "{size}");
        }
        let refused = |change: &dyn Fn(&mut ModelShape)| {
            let mut bad = good.clone();
            change(&mut bad.shape);
            assert!(ModelOutline::decode(&bad.encode()).is_err(), "{bad:?}");
        };
        refused(&|shape| shape.opaque[3][1].x = f32::NAN);
        refused(&|shape| shape.opaque[3][1].x = f32::INFINITY);
        refused(&|shape| shape.opaque[3][1].z = shape.max.z + 0.1);
        refused(&|shape| shape.max.y += 0.1);
        refused(&|shape| shape.max.y = f32::NAN);
        refused(&|shape| std::mem::swap(&mut shape.min, &mut shape.max));
        // The names come after the box and the reach.
        let refused = |at: usize, wrong: u8| {
            let mut bad = bytes.clone();
            bad[at] = wrong;
            assert!(ModelOutline::decode(&bad).is_err(), "{wrong} at {at}");
        };
        refused(232, 255);
        refused(233, 255);
        refused(234, 0);
        refused(235, 0xff);
        // Each number of the reach.
        for at in (24..232).step_by(8) {
            for wrong in [f64::NAN, f64::INFINITY, f64::MIN, 1e9, -1e9] {
                let mut bad = bytes.clone();
                bad[at..at + 8].copy_from_slice(&wrong.to_le_bytes());
                assert!(ModelOutline::decode(&bad).is_err(), "{wrong} at {at}");
            }
        }
    }
}
