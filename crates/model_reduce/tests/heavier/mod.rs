// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes heavy models from light ones.

use assets::{Mesh, Model, Point, Skin, Texture};
use glam::{Mat3, Vec2, Vec3};
use std::collections::BTreeMap;

/// Splits every triangle into `parts` times `parts`, and gives the surface small
/// waves, so that the new triangles show something. Its textures become as large
/// as they can be.
pub fn heavier(model: &Model, parts: u32) -> Model {
    let textures = model.textures.iter().map(larger).collect();
    let meshes = model.meshes.iter().map(|mesh| split(mesh, parts)).collect();
    Model::new_source(meshes, textures, model.skeleton.clone()).unwrap()
}

fn larger(texture: &Texture) -> Texture {
    let times = Texture::MAX_SIZE / texture.width.max(texture.height);
    let (width, height) = (texture.width * times, texture.height * times);
    let pixels = (0..width * height).flat_map(|i| {
        let (x, y) = (i % width / times, i / width / times);
        let at = (y * texture.width + x) as usize * 4;
        texture.rgba[at..at + 4].to_vec()
    });
    Texture::new(width, height, pixels.collect()).unwrap()
}

fn split(mesh: &Mesh, parts: u32) -> Mesh {
    let mut new = Mesh {
        points: Vec::new(),
        skins: Vec::new(),
        colors: Vec::new(),
        shapes: Vec::new(),
        triangles: Vec::new(),
        material: mesh.material.clone(),
        ..*mesh
    };
    for corners in &mesh.triangles {
        let mut corners = corners.map(|corner| corner as usize);
        // Neighbours calculate the points between them in the same way.
        let position = |i: usize| mesh.points[i].position;
        while position(corners[0]) > position(corners[1])
            || position(corners[0]) > position(corners[2])
        {
            corners.rotate_left(1);
        }
        let first = new.points.len() as u32;
        // Rows of 1, 2, 3 and more points.
        let at = |row: u32, column: u32| first + row * (row + 1) / 2 + column;
        for row in 0..=parts {
            for column in 0..=row {
                let shares = [parts - row, row - column, column];
                new.points.push(between(mesh, corners, shares, parts));
                if !mesh.skins.is_empty() {
                    let skins = corners.map(|corner| mesh.skins[corner]);
                    new.skins.push(mixed(&skins, shares));
                }
                if !mesh.colors.is_empty() {
                    let colors = corners.map(|corner| mesh.colors[corner]);
                    new.colors.push(average(colors, shares));
                }
                if row < parts {
                    let below = at(row + 1, column);
                    new.triangles.push([at(row, column), below, below + 1]);
                    if column < row {
                        let next = at(row, column + 1);
                        new.triangles.push([at(row, column), below + 1, next]);
                    }
                }
            }
        }
    }
    new
}

fn between(mesh: &Mesh, corners: [usize; 3], shares: [u32; 3], parts: u32) -> Point {
    let points = corners.map(|corner| &mesh.points[corner]);
    // Exactly the same, whatever the order of the corners is.
    let mut order = [0, 1, 2];
    order.sort_by(|&a, &b| points[a].position.partial_cmp(&points[b].position).unwrap());
    let share = |i: usize| shares[i] as f32 / parts as f32;
    let sum = |value: fn(&Point) -> Vec3| order.map(|i| value(points[i]) * share(i)).iter().sum();
    let position: Vec3 = sum(|point| point.position.into());
    let normal: Vec3 = sum(|point| point.normal.into());
    let uv: Vec2 = order
        .map(|i| Vec2::from(points[i].uv) * share(i))
        .iter()
        .sum();

    // Half a millimetre high, and four centimetres long.
    const HEIGHT: f32 = 0.0005;
    const TURNS: f32 = std::f32::consts::TAU / 0.04;
    let Vec3 { x, y, z } = position;
    let waves = Vec3::new((y * TURNS).sin(), (z * TURNS).sin(), (x * TURNS).sin());
    let slopes = Vec3::new((y * TURNS).cos(), (z * TURNS).cos(), (x * TURNS).cos());
    let slopes = slopes * TURNS * HEIGHT;
    let change = Mat3::from_cols(
        Vec3::new(1.0, 0.0, slopes.z),
        Vec3::new(slopes.x, 1.0, 0.0),
        Vec3::new(0.0, slopes.y, 1.0),
    );
    Point {
        position: (position + waves * HEIGHT).into(),
        normal: (change.inverse().transpose() * normal).normalize().into(),
        uv: uv.into(),
    }
}

fn average(colors: [[u8; 4]; 3], shares: [u32; 3]) -> [u8; 4] {
    let whole: u32 = shares.iter().sum();
    std::array::from_fn(|i| {
        let sum: u32 = (0..3).map(|of| u32::from(colors[of][i]) * shares[of]).sum();
        ((sum + whole / 2) / whole) as u8
    })
}

fn mixed(skins: &[Skin; 3], shares: [u32; 3]) -> Skin {
    let mut weights: BTreeMap<u8, f64> = BTreeMap::new();
    for (skin, share) in skins.iter().zip(shares) {
        for (bone, weight) in skin.bones.iter().zip(skin.weights) {
            *weights.entry(*bone).or_default() += f64::from(weight) * f64::from(share);
        }
    }
    let mut weights: Vec<_> = weights.into_iter().collect();
    weights.sort_by(|a, b| b.1.total_cmp(&a.1));
    weights.truncate(4);
    let whole: f64 = weights.iter().map(|(_, weight)| weight).sum();
    let mut skin = Skin::one(0);
    for (i, (bone, weight)) in weights.into_iter().enumerate() {
        skin.bones[i] = bone;
        skin.weights[i] = (weight / whole * f64::from(Skin::WHOLE)) as u16;
    }
    skin.weights[0] = Skin::WHOLE - skin.weights[1..].iter().sum::<u16>();
    skin
}
