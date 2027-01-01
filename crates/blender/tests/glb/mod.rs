// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Reads glTF Binary files from Blender, and calculates where their points are.
//! Kept apart from `model_gltf`, so that both can't be wrong in the same way.

use std::collections::HashMap;

use glam::{Mat4, Quat, Vec3, Vec4};
use serde_json::Value;

pub struct Glb {
    pub json: Value,
    pub binary: Vec<u8>,
}

/// What an animation changes at one moment: numbers by object and by property.
type Changes = HashMap<(usize, String), Vec<f32>>;

fn index(value: &Value) -> usize {
    value.as_u64().unwrap() as usize
}

impl Glb {
    pub fn read(file: &[u8]) -> Self {
        let number = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!(&file[..4], b"glTF");
        assert_eq!(number(8), file.len());
        let end = 20 + number(12);
        let json: Value = serde_json::from_slice(&file[20..end]).unwrap();
        assert_eq!(number(end) + end + 8, file.len());
        let binary = file[end + 8..].to_vec();
        assert_eq!(index(&json["buffers"][0]["byteLength"]), binary.len());
        Self { json, binary }
    }

    /// The numbers of an accessor, one after the other.
    pub fn numbers(&self, accessor: &Value) -> Vec<f32> {
        let accessor = &self.json["accessors"][index(accessor)];
        assert!(accessor.get("sparse").is_none());
        let view = &self.json["bufferViews"][index(&accessor["bufferView"])];
        let start = |value: &Value| value["byteOffset"].as_u64().unwrap_or(0) as usize;
        let bytes = &self.binary[start(accessor) + start(view)..];
        let width = match accessor["type"].as_str().unwrap() {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT4" => 16,
            other => panic!("{other}"),
        };
        let count = index(&accessor["count"]) * width;
        let read = |at: usize| match index(&accessor["componentType"]) {
            5121 => f32::from(bytes[at]),
            5123 => f32::from(u16::from_le_bytes([bytes[at * 2], bytes[at * 2 + 1]])),
            5125 => u32::from_le_bytes(bytes[at * 4..at * 4 + 4].try_into().unwrap()) as f32,
            5126 => f32::from_le_bytes(bytes[at * 4..at * 4 + 4].try_into().unwrap()),
            other => panic!("{other}"),
        };
        (0..count).map(read).collect()
    }

    fn vectors(&self, accessor: &Value) -> Vec<Vec3> {
        let numbers = self.numbers(accessor);
        numbers
            .as_chunks::<3>()
            .0
            .iter()
            .map(|n| Vec3::from(*n))
            .collect()
    }

    pub fn node(&self, name: &str) -> &Value {
        let nodes = self.json["nodes"].as_array().unwrap();
        let node = nodes.iter().find(|node| node["name"] == name);
        node.unwrap_or_else(|| panic!("there is no {name}"))
    }

    pub fn material(&self, name: &str) -> &Value {
        let materials = self.json["materials"].as_array().unwrap();
        let material = materials.iter().find(|material| material["name"] == name);
        material.unwrap_or_else(|| panic!("there is no {name}"))
    }

    /// The points of every part with a material, as Blender has them before objects move them,
    /// and their colors if they have some. Without a name, of the parts without a material.
    pub fn points_of(&self, material: &str) -> Vec<Vec<(Vec3, Option<[f32; 4]>)>> {
        let meshes = self.json["meshes"].as_array().unwrap();
        let parts = meshes
            .iter()
            .flat_map(|mesh| mesh["primitives"].as_array().unwrap());
        let parts = parts.filter(|part| match part.get("material") {
            Some(own) => self.json["materials"][index(own)]["name"] == material,
            None => material.is_empty(),
        });
        let points = parts.map(|part| {
            let attributes = part["attributes"].as_object().unwrap();
            let others = attributes.keys().filter(|name| name.starts_with("COLOR_"));
            assert!(others.into_iter().all(|name| name == "COLOR_0"));
            let points = self.vectors(&attributes["POSITION"]);
            let colors = attributes.get("COLOR_0").map(|accessor| {
                let largest = match index(&self.json["accessors"][index(accessor)]["componentType"])
                {
                    5121 => 255.0,
                    5123 => 65535.0,
                    _ => 1.0,
                };
                let width = self.json["accessors"][index(accessor)]["type"].clone();
                let width = if width == "VEC3" { 3 } else { 4 };
                let numbers = self.numbers(accessor);
                let colors = numbers.chunks(width).map(|color| {
                    let mut all = [1.0; 4];
                    for (to, from) in all.iter_mut().zip(color) {
                        *to = from / largest;
                    }
                    all
                });
                colors.collect::<Vec<_>>()
            });
            let point = |(number, p): (usize, &Vec3)| {
                let color = colors.as_ref().map(|colors| colors[number]);
                (Vec3::new(p.x, -p.z, p.y), color)
            };
            points.iter().enumerate().map(point).collect()
        });
        points.collect()
    }

    pub fn animation(&self, name: &str) -> &Value {
        let animations = self.json["animations"].as_array().unwrap();
        let found: Vec<_> = animations.iter().filter(|a| a["name"] == name).collect();
        assert_eq!(found.len(), 1, "{name}");
        found[0]
    }

    fn changes(&self, animation: &str, seconds: f32) -> Changes {
        let animation = self.animation(animation);
        let samplers = animation["samplers"].as_array().unwrap();
        let times = samplers.iter().map(|s| self.numbers(&s["input"])[0]);
        let seconds = seconds + times.fold(f32::INFINITY, f32::min);
        let channels = animation["channels"].as_array().unwrap().iter();
        // The others change materials.
        let channels = channels.filter(|channel| channel["target"].get("node").is_some());
        let changes = channels.map(|channel| {
            let sampler = &samplers[index(&channel["sampler"])];
            let (times, values) = (
                self.numbers(&sampler["input"]),
                self.numbers(&sampler["output"]),
            );
            let width = values.len() / times.len();
            let after = times.partition_point(|time| *time < seconds);
            let (b, a) = (after.min(times.len() - 1), after.saturating_sub(1));
            let span = times[b] - times[a];
            let part = if span > 0.0 {
                (seconds - times[a]) / span
            } else {
                0.0
            };
            let part = if sampler["interpolation"] == "STEP" {
                part.floor()
            } else {
                part
            };
            let mixed = (0..width).map(|i| {
                let (from, to) = (values[a * width + i], values[b * width + i]);
                from + (to - from) * part
            });
            let target = &channel["target"];
            let path = target["path"].as_str().unwrap().to_string();
            ((index(&target["node"]), path), mixed.collect())
        });
        changes.collect()
    }

    fn matrix(&self, node: usize, changes: &Changes) -> Mat4 {
        let own = &self.json["nodes"][node];
        let property = |name: &str, default: &[f32]| match changes.get(&(node, name.into())) {
            Some(values) => values.clone(),
            None => match own[name].as_array() {
                Some(values) => values.iter().map(|v| v.as_f64().unwrap() as f32).collect(),
                None => default.to_vec(),
            },
        };
        let matrix = Mat4::from_scale_rotation_translation(
            Vec3::from_slice(&property("scale", &[1.0; 3])),
            Quat::from_slice(&property("rotation", &[0.0, 0.0, 0.0, 1.0])).normalize(),
            Vec3::from_slice(&property("translation", &[0.0; 3])),
        );
        let nodes = self.json["nodes"].as_array().unwrap();
        let parent = nodes.iter().position(|parent| {
            let children = parent["children"].as_array();
            children.is_some_and(|children| children.iter().any(|child| index(child) == node))
        });
        match parent {
            Some(parent) => self.matrix(parent, changes) * matrix,
            None => matrix,
        }
    }

    /// Every triangle in the world, with the axes of Blender: its points and normals.
    pub fn triangles(&self, animation: Option<(&str, f32)>) -> Vec<[(Vec3, Vec3); 3]> {
        let changes = animation.map(|(name, seconds)| self.changes(name, seconds));
        let changes = changes.unwrap_or_default();
        let mut found = Vec::new();
        for (index_of_node, node) in self.json["nodes"].as_array().unwrap().iter().enumerate() {
            let Some(mesh) = node.get("mesh") else {
                continue;
            };
            let matrix = self.matrix(index_of_node, &changes);
            let bones = node.get("skin").map(|skin| {
                let skin = &self.json["skins"][index(skin)];
                let inverse = self.numbers(&skin["inverseBindMatrices"]);
                let joints = skin["joints"].as_array().unwrap().iter();
                let inverse = inverse
                    .as_chunks::<16>()
                    .0
                    .iter()
                    .map(Mat4::from_cols_array);
                let bones = joints
                    .zip(inverse)
                    .map(|(j, m)| self.matrix(index(j), &changes) * m);
                bones.collect::<Vec<_>>()
            });
            for part in self.json["meshes"][index(mesh)]["primitives"]
                .as_array()
                .unwrap()
            {
                let attributes = &part["attributes"];
                let mut points = self.vectors(&attributes["POSITION"]);
                let mut normals = self.vectors(&attributes["NORMAL"]);
                let weights = changes.get(&(index_of_node, "weights".into()));
                for (target, &weight) in part["targets"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .zip(weights.into_iter().flatten())
                {
                    for (all, name) in [(&mut points, "POSITION"), (&mut normals, "NORMAL")] {
                        for (value, moved) in all.iter_mut().zip(self.vectors(&target[name])) {
                            *value += moved * weight;
                        }
                    }
                }
                let matrices: Vec<Mat4> = match &bones {
                    None => vec![matrix; points.len()],
                    Some(bones) => {
                        let joints = self.numbers(&attributes["JOINTS_0"]);
                        let weights = self.numbers(&attributes["WEIGHTS_0"]);
                        let pairs = joints.chunks(4).zip(weights.chunks(4));
                        pairs
                            .map(|(joints, weights)| {
                                let pairs = joints.iter().zip(weights);
                                pairs.fold(Mat4::ZERO, |sum, (&j, &w)| sum + bones[j as usize] * w)
                            })
                            .collect()
                    }
                };
                let axes = Mat4::from_cols(Vec4::X, Vec4::Z, Vec4::NEG_Y, Vec4::W);
                let corner = |at: f32| {
                    let at = at as usize;
                    let matrix = axes * matrices[at];
                    let normal = matrix.transform_vector3(normals[at]).normalize();
                    (matrix.transform_point3(points[at]), normal)
                };
                let corners = self.numbers(&part["indices"]);
                found.extend(corners.as_chunks::<3>().0.iter().map(|c| c.map(corner)));
            }
        }
        found
    }
}
