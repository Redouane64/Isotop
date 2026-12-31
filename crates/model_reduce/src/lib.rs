// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes models lighter. `docs/models.md` describes what is kept.

use std::collections::HashMap;

use assets::{Mesh, Mistake, Model, Offset, Point, Skin};
use meshoptimizer::{SIMPLIFY_PERMISSIVE, SIMPLIFY_PRUNE, simplify_with_attributes};

/// How much a change of these counts, compared with one of the shape by the size
/// of the whole model. Found by trying them on the default player and a limb: a higher one
/// keeps that part better and the others worse.
const NORMALS: f32 = 0.2;
const UVS: f32 = 1.0;
const BONES: f32 = 2.0;
/// A normal, a place on the texture, and what stands for the bones.
const NUMBERS: usize = 3 + 2 + BONE_NUMBERS;
const BONE_NUMBERS: usize = 15;

/// How far the shape may move, compared with its size, before the model counts
/// as impossible to reduce.
const MAX_ERROR: f32 = 0.1;

/// The squares of how many triangles meet at each place, together. One round
/// part may have about 7,000 sides.
const MAX_CROWDS: u64 = 50_000_000;

/// Leaves out points until at most `triangles` are left. Those that stay keep
/// their places, normals, places on the texture, weights and shape keys exactly.
pub fn reduce(model: &Model, triangles: usize) -> Result<Model, Mistake> {
    let count = model.triangles();
    if count <= triangles {
        return Ok(model.clone());
    }
    check_crowds(model)?;
    let whole = Whole::new(model);
    let mut left = whole.simplified(triangles, SIMPLIFY_PRUNE)?;
    if left.len() > triangles {
        // The edges of the texture and of sharp corners were in the way.
        left = whole.simplified(triangles, SIMPLIFY_PRUNE | SIMPLIFY_PERMISSIVE)?;
    }
    if left.is_empty() || left.len() > triangles {
        return Err(Mistake::with_fix(
            format!(
                "has {count} triangles, and can't be reduced to {triangles} without losing its \
                 shape"
            ),
            "remove small and loose parts in Blender, or split it into several models",
        ));
    }
    Model::new(
        whole.meshes(&left),
        model.textures.clone(),
        model.skeleton.clone(),
    )
}

/// Refuses what would take minutes or hours: that grows with the square of how
/// many triangles meet at one place. An ordinary model has about 6 at each.
fn check_crowds(model: &Model) -> Result<(), Mistake> {
    let mut places: HashMap<[u32; 3], u64> = HashMap::new();
    for mesh in &model.meshes {
        for &corner in mesh.triangles.as_flattened() {
            let position = mesh.points[corner as usize].position;
            // 0 and -0 are the same place.
            *places
                .entry(position.map(|n| (n + 0.0).to_bits()))
                .or_default() += 1;
        }
    }
    if places.values().map(|count| count * count).sum::<u64>() <= MAX_CROWDS {
        return Ok(());
    }
    let most = places.values().max().copied().unwrap_or_default();
    Err(Mistake::with_fix(
        format!("has too many triangles that meet at the same points, up to {most} at one"),
        "remove double faces in Blender, or give round parts fewer sides",
    ))
}

/// Whether every triangle looks flat. Blender shows new models that way.
fn is_flat(mesh: &Mesh) -> bool {
    let normal = |i: u32| mesh.points[i as usize].normal;
    let mut triangles = mesh.triangles.iter();
    triangles.all(|&[a, b, c]| normal(a) == normal(b) && normal(b) == normal(c))
}

/// All meshes together, so that no gaps open between them.
struct Whole<'a> {
    model: &'a Model,
    /// Whether each mesh looks flat.
    flat: Vec<bool>,
    /// For each mesh and point, where the shapes move it.
    moves: Vec<Vec<Vec<(usize, Offset)>>>,
    /// The mesh and the point in it. Points that are the same are here once.
    points: Vec<(usize, usize)>,
    corners: Vec<u32>,
}

impl<'a> Whole<'a> {
    /// Points of a flat mesh also count as the same with different normals.
    fn new(model: &'a Model) -> Self {
        let flat: Vec<bool> = model.meshes.iter().map(is_flat).collect();
        let moves = model.meshes.iter().map(|mesh| {
            let mut moves = vec![Vec::new(); mesh.points.len()];
            for (shape, offsets) in mesh.shapes.iter().enumerate() {
                for &offset in offsets {
                    moves[offset.point as usize].push((shape, offset));
                }
            }
            moves
        });
        let moves: Vec<Vec<Vec<(usize, Offset)>>> = moves.collect();
        let (mut points, mut corners) = (Vec::new(), Vec::new());
        for (index, mesh) in model.meshes.iter().enumerate() {
            let mut known = HashMap::new();
            corners.extend(mesh.triangles.as_flattened().iter().map(|&corner| {
                let at = corner as usize;
                let point = &mesh.points[at];
                let normal = if flat[index] { [0.0; 3] } else { point.normal };
                let skin = mesh.skins.get(at).map(|skin| (skin.bones, skin.weights));
                let bits = |n: f32| n.to_bits();
                let moves = moves[index][at].iter().map(|(shape, offset)| {
                    let normal = if flat[index] { [0.0; 3] } else { offset.normal };
                    (*shape, offset.position.map(bits), normal.map(bits))
                });
                let moves: Vec<_> = moves.collect();
                let same = (
                    point.position.map(bits),
                    normal.map(bits),
                    point.uv.map(bits),
                    skin,
                    moves,
                );
                *known.entry(same).or_insert_with(|| {
                    points.push((index, at));
                    points.len() as u32 - 1
                })
            }));
        }
        Self {
            model,
            flat,
            moves,
            points,
            corners,
        }
    }

    fn point(&self, index: u32) -> (usize, &'a Point, Option<&'a Skin>) {
        let (mesh, at) = self.points[index as usize];
        let from = &self.model.meshes[mesh];
        (mesh, &from.points[at], from.skins.get(at))
    }

    /// The corners of the triangles that are left. There can be too many.
    fn simplified(&self, triangles: usize, options: u32) -> Result<Vec<[u32; 3]>, Mistake> {
        let points = || (0..self.points.len() as u32).map(|index| self.point(index));
        // A texture that repeats often must not outweigh everything else.
        let largest = points().flat_map(|(_, point, _)| point.uv);
        let largest = largest.fold(1.0, |max: f32, n| max.max(n.abs()));
        let positions: Vec<f32> = points().flat_map(|(_, point, _)| point.position).collect();
        let numbers = points().flat_map(|(_, point, skin)| {
            let [x, y, z] = point.normal;
            let [u, v] = point.uv.map(|n| n / largest);
            let bones = skin.map_or([0.0; BONE_NUMBERS], bone_numbers);
            [x, y, z, u, v].into_iter().chain(bones)
        });
        let numbers: Vec<f32> = numbers.collect();
        let mut weights = [BONES; NUMBERS];
        weights[..3].fill(NORMALS);
        weights[3..5].fill(UVS);
        let mut left = vec![0; self.corners.len()];
        let count = simplify_with_attributes(
            &mut left,
            &self.corners,
            self.corners.len(),
            &positions,
            self.points.len(),
            size_of::<[f32; 3]>(),
            &numbers,
            size_of::<[f32; NUMBERS]>(),
            &weights,
            NUMBERS,
            None,
            triangles * 3,
            MAX_ERROR,
            options,
            None,
        );
        left.truncate(count.map_err(|error| format!("can't be reduced: {error}"))?);
        Ok(left.as_chunks().0.to_vec())
    }

    fn meshes(&self, triangles: &[[u32; 3]]) -> Vec<Mesh> {
        let empty = |mesh: &Mesh| Mesh {
            material: mesh.material.clone(),
            points: Vec::new(),
            skins: Vec::new(),
            shapes: vec![Vec::new(); mesh.shapes.len()],
            triangles: Vec::new(),
            ..*mesh
        };
        let mut meshes: Vec<Mesh> = self.model.meshes.iter().map(empty).collect();
        let mut known = HashMap::new();
        for corners in triangles {
            let (index, ..) = self.point(corners[0]);
            let flat = self.flat[index];
            let mesh = &mut meshes[index];
            let new = corners.map(|corner| {
                let mut add = || {
                    let (_, point, skin) = self.point(corner);
                    mesh.points.push(*point);
                    mesh.skins.extend(skin);
                    let new = mesh.points.len() as u32 - 1;
                    let (index, at) = self.points[corner as usize];
                    for &(shape, offset) in &self.moves[index][at] {
                        mesh.shapes[shape].push(Offset {
                            point: new,
                            ..offset
                        });
                    }
                    new
                };
                match flat {
                    true => add(),
                    false => *known.entry((index, corner)).or_insert_with(add),
                }
            });
            mesh.triangles.push(new);
            if flat {
                mesh.flatten();
            }
        }
        meshes.retain(|mesh| !mesh.triangles.is_empty());
        meshes
    }
}

/// Numbers that differ as much as the weights of two points do. One number for
/// each bone would be too many. Here each bone has its own mix of -1 and 1.
fn bone_numbers(skin: &Skin) -> [f32; BONE_NUMBERS] {
    let mut numbers = [0.0; BONE_NUMBERS];
    for (bone, weight) in skin.bones.into_iter().zip(skin.weights) {
        // A BCH code: the mixes of any two bones differ in at least 5 places.
        let bits = (0..7).filter(|bit| bone >> bit & 1 == 1);
        let mix = bits.fold(0, |mix, bit| mix ^ (0b1_1101_0001 << bit));
        let share = f32::from(weight) / f32::from(Skin::WHOLE) / (BONE_NUMBERS as f32).sqrt();
        for (i, number) in numbers.iter_mut().enumerate() {
            *number += if mix >> i & 1 == 1 { share } else { -share };
        }
    }
    numbers
}
