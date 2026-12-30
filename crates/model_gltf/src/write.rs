// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Models as glTF Binary files, for programs such as Blender and for `import`.

use std::collections::HashMap;

use assets::{Mesh, Model, Skeleton, Skin, Texture, Transform, Transparency, Values};
use glam::Vec3;
use serde_json::{Value, json};

use crate::FROM_GLTF;
use crate::file::{F32, U8, U16, U32};

/// The whole file. What `import` left out of the original is not in it.
pub fn write(model: &Model) -> Vec<u8> {
    let mut data = Data::default();
    // Everything is inside one object, which turns it to the axes of glTF.
    let bones = model.skeleton.as_ref().map_or(&[][..], |s| &s.bones);
    let node_of = |bone: usize| bone + 2;
    let attachments = model.skeleton.as_ref();
    let attachments = attachments.map_or(&[][..], |s| &s.attachments);
    let children = |parent: Option<u8>| {
        let bones = bones.iter().map(|bone| bone.parent);
        let all = bones.chain(attachments.iter().map(|a| Some(a.bone)));
        let own = all.enumerate().filter(move |(_, on)| *on == parent);
        own.map(|(index, _)| node_of(index)).collect::<Vec<_>>()
    };
    let to_gltf = FROM_GLTF.inverse().to_cols_array();
    let inside = [vec![1], children(None)].concat();
    let mut nodes = vec![
        json!({ "name": "model", "matrix": to_gltf, "children": inside }),
        json!({ "name": "mesh", "mesh": 0 }),
    ];
    for (index, bone) in bones.iter().enumerate() {
        let mut node = node(&bone.name, &bone.rest);
        let children = children(Some(index as u8));
        if !children.is_empty() {
            node["children"] = json!(children);
        }
        nodes.push(node);
    }
    nodes.extend(attachments.iter().map(|a| node(&a.name, &a.place)));

    let meshes = model.meshes.iter().enumerate();
    let primitives: Vec<_> = meshes.map(|(at, mesh)| data.primitive(at, mesh)).collect();
    let materials: Vec<_> = model.meshes.iter().map(material).collect();
    let images: Vec<_> = model.textures.iter().map(|t| data.image(t)).collect();
    let textures: Vec<_> = (0..images.len()).map(|i| json!({ "source": i })).collect();
    let mut document = json!({
        "asset": { "version": "2.0", "generator": "Isotope" },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "meshes": [{ "primitives": primitives }],
        "materials": materials,
        "textures": textures,
        "images": images,
    });
    if let Some(skeleton) = &model.skeleton {
        nodes[1]["skin"] = 0.into();
        let joints: Vec<_> = (0..bones.len()).map(node_of).collect();
        let matrices = bones.iter().map(|bone| bone.to_bone.to_cols_array());
        let matrices = data.list("MAT4", F32, bytes(matrices));
        document["skins"] = json!([{ "joints": joints, "inverseBindMatrices": matrices }]);
        if !skeleton.animations.is_empty() {
            document["animations"] = data.animations(skeleton, node_of);
        }
    }
    document["nodes"] = nodes.into();
    document["accessors"] = data.accessors.into();
    document["bufferViews"] = data.views.into();
    document["buffers"] = json!([{ "byteLength": data.bytes.len() }]);
    glb(document.to_string().into_bytes(), &data.bytes)
}

fn node(name: &str, place: &Transform) -> Value {
    json!({
        "name": name,
        "translation": place.position.to_array(),
        "rotation": place.rotation.to_array(),
        "scale": place.scale.to_array(),
    })
}

fn glb(mut description: Vec<u8>, data: &[u8]) -> Vec<u8> {
    while !description.len().is_multiple_of(4) {
        description.push(b' ');
    }
    let length = |length: usize| (length as u32).to_le_bytes();
    let whole = 12 + 8 + description.len() + 8 + data.len();
    [
        &b"glTF"[..],
        &2u32.to_le_bytes(),
        &length(whole),
        &length(description.len()),
        b"JSON",
        &description,
        &length(data.len()),
        b"BIN\0",
        data,
    ]
    .concat()
}

fn material(mesh: &Mesh) -> Value {
    json!({
        "name": mesh.material,
        "alphaMode": match mesh.transparency {
            Transparency::None => "OPAQUE",
            Transparency::CutOut => "MASK",
            Transparency::Blended => "BLEND",
        },
        "pbrMetallicRoughness": {
            "baseColorTexture": { "index": mesh.texture },
            "metallicFactor": 0,
        },
    })
}

fn bytes<const N: usize>(numbers: impl Iterator<Item = [f32; N]>) -> Vec<u8> {
    numbers.flatten().flat_map(f32::to_le_bytes).collect()
}

/// The numbers and pictures of the file, and the lists that say where they are.
#[derive(Default)]
struct Data {
    bytes: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Data {
    fn view(&mut self, bytes: &[u8]) -> usize {
        self.views.push(json!({
            "buffer": 0,
            "byteOffset": self.bytes.len(),
            "byteLength": bytes.len(),
        }));
        self.bytes.extend(bytes);
        self.bytes.resize(self.bytes.len().next_multiple_of(4), 0);
        self.views.len() - 1
    }

    /// Returns the number of the list.
    fn list(&mut self, shape: &str, component: u32, bytes: Vec<u8>) -> usize {
        let view = self.view(&bytes);
        self.part(view, 0, shape, component, bytes.len())
    }

    /// A list of `length` bytes inside a view.
    fn part(
        &mut self,
        view: usize,
        start: usize,
        shape: &str,
        component: u32,
        length: usize,
    ) -> usize {
        let parts = match shape {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            _ => 16,
        };
        let size = match component {
            U8 => 1,
            U16 => 2,
            _ => 4,
        };
        let mut accessor = json!({
            "bufferView": view,
            "componentType": component,
            "count": length / (parts * size),
            "type": shape,
        });
        if start > 0 {
            accessor["byteOffset"] = start.into();
        }
        self.accessors.push(accessor);
        self.accessors.len() - 1
    }

    fn primitive(&mut self, material: usize, mesh: &Mesh) -> Value {
        let points = &mesh.points;
        let positions = points.iter().map(|point| point.position);
        let (mut min, mut max) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        for position in positions.clone().map(Vec3::from) {
            (min, max) = (min.min(position), max.max(position));
        }
        let position = self.list("VEC3", F32, bytes(positions));
        self.accessors[position]["min"] = json!(min.to_array());
        self.accessors[position]["max"] = json!(max.to_array());
        let normals = bytes(points.iter().map(|point| point.normal));
        let uvs = bytes(points.iter().map(|point| point.uv));
        let mut attributes = json!({
            "POSITION": position,
            "NORMAL": self.list("VEC3", F32, normals),
            "TEXCOORD_0": self.list("VEC2", F32, uvs),
        });
        if !mesh.skins.is_empty() {
            let bones = mesh.skins.iter().flat_map(|skin| skin.bones).collect();
            let weights = mesh.skins.iter().flat_map(|skin: &Skin| skin.weights);
            let weights = weights.flat_map(u16::to_le_bytes).collect();
            attributes["JOINTS_0"] = self.list("VEC4", U8, bones).into();
            let weights = self.list("VEC4", U16, weights);
            self.accessors[weights]["normalized"] = true.into();
            attributes["WEIGHTS_0"] = weights.into();
        }
        let corners = mesh.triangles.as_flattened().iter();
        let corners = corners.flat_map(|corner| corner.to_le_bytes()).collect();
        json!({
            "attributes": attributes,
            "indices": self.list("SCALAR", U32, corners),
            "material": material,
        })
    }

    fn image(&mut self, texture: &Texture) -> Value {
        let (width, height) = (texture.width, texture.height);
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, width, height);
        encoder.set_color(png::ColorType::Rgba);
        // Smaller ones follow it.
        let picture = &texture.rgba[..width as usize * height as usize * 4];
        encoder
            .write_header()
            .and_then(|mut writer| writer.write_image_data(picture))
            .expect("a texture has as many pixels as its size says");
        json!({ "bufferView": self.view(&file), "mimeType": "image/png" })
    }

    /// In a single view, so that the description stays short.
    fn animations(&mut self, skeleton: &Skeleton, node_of: impl Fn(usize) -> usize) -> Value {
        let mut data = Vec::new();
        let view = self.views.len();
        // Most bones have values at the same times.
        let mut known: HashMap<Vec<u8>, usize> = HashMap::new();
        let mut animations = Vec::new();
        for animation in &skeleton.animations {
            let (mut channels, mut samplers) = (Vec::new(), Vec::new());
            for track in &animation.tracks {
                let times = bytes(track.times.iter().map(|time| [*time]));
                let input = *known.entry(times).or_insert_with_key(|times| {
                    let input = self.part(view, data.len(), "SCALAR", F32, times.len());
                    data.extend(times);
                    self.accessors[input]["min"] = json!([track.times.first()]);
                    self.accessors[input]["max"] = json!([track.times.last()]);
                    input
                });
                let vectors = |all: &[Vec3]| bytes(all.iter().map(Vec3::to_array));
                let (path, shape, values) = match &track.values {
                    Values::Position(all) => ("translation", "VEC3", vectors(all)),
                    Values::Scale(all) => ("scale", "VEC3", vectors(all)),
                    Values::Rotation(all) => {
                        ("rotation", "VEC4", bytes(all.iter().map(|q| q.to_array())))
                    }
                };
                let output = self.part(view, data.len(), shape, F32, values.len());
                data.extend(values);
                channels.push(json!({
                    "sampler": samplers.len(),
                    "target": { "node": node_of(track.bone.into()), "path": path },
                }));
                let mut sampler = json!({ "input": input, "output": output });
                if track.step {
                    sampler["interpolation"] = "STEP".into();
                }
                samplers.push(sampler);
            }
            animations.push(json!({
                "name": animation.name,
                "channels": channels,
                "samplers": samplers,
            }));
        }
        self.view(&data);
        animations.into()
    }
}
