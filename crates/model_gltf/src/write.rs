// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Models as glTF Binary files, for programs such as Blender and for `import`.

use std::collections::HashMap;

use assets::{
    Animation, Look, LookValues, Mesh, Model, Offset, Skeleton, Skin, Texture, Transform,
    Transparency, Values,
};
use glam::Vec3;
use serde_json::{Value, json};

use crate::FROM_GLTF;
use crate::file::{F32, Mark, U8, U16, U32};
use crate::looks::{COLOR_PATH, GLOW_PATH, POINTER, STRENGTH, linear};
use crate::skeleton::{Facts, Moment};

/// The whole file. What `import` left out of the original is not in it. `mark` says
/// what made it, for [`crate::mark`].
pub fn write(model: &Model, mark: Option<&Mark>) -> Vec<u8> {
    let mut data = Data::default();
    // Everything is inside one object, which turns it to the axes of glTF.
    let bones = model.skeleton.as_ref().map_or(&[][..], |s| &s.bones);
    let node_of = |bone: usize| MESH_NODE + 1 + bone;
    let attachments = model.skeleton.as_ref();
    let attachments = attachments.map_or(&[][..], |s| &s.attachments);
    let children = |parent: Option<u8>| {
        let bones = bones.iter().map(|bone| bone.parent);
        let all = bones.chain(attachments.iter().map(|a| Some(a.bone)));
        let own = all.enumerate().filter(move |(_, on)| *on == parent);
        own.map(|(index, _)| node_of(index)).collect::<Vec<_>>()
    };
    let to_gltf = FROM_GLTF.inverse().to_cols_array();
    let inside = [vec![MESH_NODE], children(None)].concat();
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
    let mut mesh = json!({ "primitives": primitives });
    let shapes = model.skeleton.as_ref().map_or(&[][..], |s| &s.shapes);
    if !shapes.is_empty() {
        let names: Vec<_> = shapes.iter().map(|shape| &shape.name).collect();
        mesh["extras"] = json!({ "targetNames": names });
        mesh["weights"] = shapes.iter().map(|shape| shape.rest).collect();
    }
    let strengths: Vec<_> = model.meshes.iter().map(|m| strength(m, model)).collect();
    let materials = model.meshes.iter().zip(&strengths);
    let materials: Vec<_> = materials.map(|(m, s)| material(m, *s, model)).collect();
    let images: Vec<_> = model.textures.iter().map(|t| data.image(t)).collect();
    let textures: Vec<_> = (0..images.len()).map(|i| json!({ "source": i })).collect();
    let mut document = json!({
        "asset": { "version": "2.0", "generator": "Isotope" },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "meshes": [mesh],
        "materials": materials,
        "textures": textures,
        "images": images,
    });
    if let Some(mark) = mark {
        document["asset"]["extras"] = json!({ "isotope": mark });
    }
    if let Some(skeleton) = &model.skeleton {
        nodes[MESH_NODE]["skin"] = 0.into();
        let joints: Vec<_> = (0..bones.len()).map(node_of).collect();
        let matrices = bones.iter().map(|bone| bone.to_bone.to_cols_array());
        let matrices = data.list("MAT4", F32, bytes(matrices));
        document["skins"] = json!([{ "joints": joints, "inverseBindMatrices": matrices }]);
        if !skeleton.animations.is_empty() {
            document["animations"] = data.animations(model, &strengths, skeleton, node_of);
        }
    }
    let animations = model.skeleton.iter().flat_map(|s| &s.animations);
    let mut looks = animations.flat_map(|animation| &animation.looks);
    let extensions = [
        (POINTER, looks.next().is_some()),
        (STRENGTH, strengths.iter().any(|strength| *strength > 1.0)),
    ];
    let used = extensions.iter().filter(|(_, is_used)| *is_used);
    let used: Vec<_> = used.map(|(name, _)| *name).collect();
    if !used.is_empty() {
        document["extensionsUsed"] = json!(used);
    }
    document["nodes"] = nodes.into();
    document["accessors"] = data.accessors.into();
    document["bufferViews"] = data.views.into();
    document["buffers"] = json!([{ "byteLength": data.bytes.len() }]);
    glb(document.to_string().into_bytes(), &data.bytes)
}

/// The object that has all points.
const MESH_NODE: usize = 1;

/// How much of every shape of the model shows, at times that all have in common,
/// and whether it changes in steps. glTF has no other way to say it.
fn weights(animation: &Animation, skeleton: &Skeleton) -> (bool, Vec<f32>, Vec<f32>) {
    let mut times = animation.shape_times();
    let step = animation.shapes.iter().all(|track| track.step);
    if !step {
        // Beside others that change slowly, a step is as short as possible.
        let steps = animation.shapes.iter().filter(|track| track.step);
        let steps = steps.flat_map(|track| &track.times[1..]);
        times.extend(steps.map(|time| time.next_down()));
        times.sort_unstable_by(f32::total_cmp);
        times.dedup();
    }
    let weights = times.iter().flat_map(|&time| {
        let mut weights: Vec<_> = skeleton.shapes.iter().map(|shape| shape.rest).collect();
        for track in &animation.shapes {
            weights[track.shape as usize] = track.at(time);
        }
        weights
    });
    let weights = weights.collect();
    (step, times, weights)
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

/// What the glow of a mesh is divided by, because glTF has only numbers up to 1 for it.
/// The division loses nothing, because this is a power of 2.
fn strength(mesh: &Mesh, model: &Model) -> f32 {
    let skeleton = model
        .skeleton
        .as_ref()
        .filter(|_| mesh.moving_look.is_some());
    let tracks = skeleton.iter().flat_map(|s| &s.animations);
    let tracks = tracks.flat_map(|animation| &animation.looks);
    let tracks = tracks.filter(|track| Some(track.look) == mesh.moving_look);
    let glows = tracks.flat_map(|track| match &track.values {
        LookValues::Glow(values) => values.as_flattened(),
        LookValues::Color(_) => &[],
    });
    let rest = resting_look(mesh, model).glow;
    let brightest = glows.chain(&rest).fold(0.0, |max: f32, n| max.max(*n));
    let powers = (0..).map(|power| 2f32.powi(power));
    let mut powers = powers.skip_while(|power| *power < brightest);
    powers.next().expect("glow has a limit")
}

fn resting_look(mesh: &Mesh, model: &Model) -> Look {
    let looks = model.skeleton.as_ref().map(Skeleton::resting_looks);
    mesh.shown_look(&looks.unwrap_or_default())
}

fn material(mesh: &Mesh, strength: f32, model: &Model) -> Value {
    let look = resting_look(mesh, model);
    let mut material = json!({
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
    });
    if look.color != Look::PLAIN.color {
        material["pbrMetallicRoughness"]["baseColorFactor"] = json!(look.color);
    }
    if look.glow != Look::PLAIN.glow {
        material["emissiveFactor"] = json!(look.glow.map(|n| n / strength));
    }
    if let Some(texture) = mesh.glow_texture {
        material["emissiveTexture"] = json!({ "index": texture });
    }
    if mesh.both_sides {
        material["doubleSided"] = true.into();
    }
    if strength > 1.0 {
        material["extensions"] = json!({ STRENGTH: { "emissiveStrength": strength } });
    }
    material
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
        if !mesh.colors.is_empty() {
            // Dark ones are too close together for whole numbers of 16 bits.
            let colors = bytes(mesh.colors.iter().map(|color| linear(*color)));
            attributes["COLOR_0"] = self.list("VEC4", F32, colors).into();
        }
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
        let mut primitive = json!({
            "attributes": attributes,
            "indices": self.list("SCALAR", U32, corners),
            "material": material,
        });
        if !mesh.shapes.is_empty() {
            primitive["targets"] = self.targets(mesh);
        }
        primitive
    }

    /// One for each shape of the model, because all parts need the same ones.
    fn targets(&mut self, mesh: &Mesh) -> Value {
        // In a single view, so that the description stays short.
        let mut data = Vec::new();
        let view = self.views.len();
        // For all shapes that don't touch this mesh.
        let mut nothing = None;
        let targets = mesh.shapes.iter().map(|offsets| {
            if let (true, Some(nothing)) = (offsets.is_empty(), nothing) {
                return json!({ "POSITION": nothing });
            }
            let count = mesh.points.len();
            let position = self.offsets(offsets, count, |offset| offset.position, view, &mut data);
            // The points that it leaves out stay where they are.
            let still = (offsets.len() < count).then_some(Vec3::ZERO);
            let all = offsets.iter().map(|offset| offset.position.into());
            let all = all.chain(still);
            let min = all.clone().fold(Vec3::INFINITY, Vec3::min);
            let max = all.fold(Vec3::NEG_INFINITY, Vec3::max);
            self.accessors[position]["min"] = json!(min.to_array());
            self.accessors[position]["max"] = json!(max.to_array());
            let mut target = json!({ "POSITION": position });
            if offsets.is_empty() {
                nothing = Some(position);
            }
            if offsets.iter().any(|offset| offset.normal != [0.0; 3]) {
                let normal = self.offsets(offsets, count, |offset| offset.normal, view, &mut data);
                target["NORMAL"] = normal.into();
            }
            target
        });
        let targets = targets.collect();
        self.view(&data);
        targets
    }

    /// A list for `points` points inside a view, whose bytes are in `data`.
    fn offsets(
        &mut self,
        offsets: &[Offset],
        points: usize,
        value: fn(&Offset) -> [f32; 3],
        view: usize,
        data: &mut Vec<u8>,
    ) -> usize {
        let values = offsets.iter().map(value);
        let mut accessor = json!({
            "componentType": F32,
            "count": points,
            "type": "VEC3",
        });
        // Each one of a short list also needs its number.
        if offsets.len() * 16 >= points * 12 {
            let mut all = vec![[0.0; 3]; points];
            for offset in offsets {
                all[offset.point as usize] = value(offset);
            }
            accessor["bufferView"] = view.into();
            accessor["byteOffset"] = data.len().into();
            data.extend(bytes(all.into_iter()));
        } else if !offsets.is_empty() {
            let indices = data.len();
            data.extend(offsets.iter().flat_map(|offset| offset.point.to_le_bytes()));
            accessor["sparse"] = json!({
                "count": offsets.len(),
                "indices": { "bufferView": view, "byteOffset": indices, "componentType": U32 },
                "values": { "bufferView": view, "byteOffset": data.len() },
            });
            data.extend(bytes(values));
        }
        self.accessors.push(accessor);
        self.accessors.len() - 1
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

    /// In a single view, so that the description stays short. `strengths` are those of
    /// the meshes.
    fn animations(
        &mut self,
        model: &Model,
        strengths: &[f32],
        skeleton: &Skeleton,
        node_of: impl Fn(usize) -> usize,
    ) -> Value {
        let mut data = Vec::new();
        let view = self.views.len();
        // Most bones have values at the same times.
        let mut known: HashMap<Vec<u8>, usize> = HashMap::new();
        let mut add_times = |lists: &mut Self, data: &mut Vec<u8>, times: &[f32]| {
            let written = bytes(times.iter().map(|time| [*time]));
            *known.entry(written).or_insert_with_key(|written| {
                let input = lists.part(view, data.len(), "SCALAR", F32, written.len());
                data.extend(written);
                lists.accessors[input]["min"] = json!([times.first()]);
                lists.accessors[input]["max"] = json!([times.last()]);
                input
            })
        };
        let mut animations = Vec::new();
        for animation in &skeleton.animations {
            let (mut channels, mut samplers) = (Vec::new(), Vec::new());
            for track in &animation.tracks {
                let input = add_times(self, &mut data, &track.times);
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
            if !animation.shapes.is_empty() {
                let (step, times, weights) = weights(animation, skeleton);
                let input = add_times(self, &mut data, &times);
                let weights = bytes(weights.into_iter().map(|weight| [weight]));
                let output = self.part(view, data.len(), "SCALAR", F32, weights.len());
                data.extend(weights);
                channels.push(json!({
                    "sampler": samplers.len(),
                    "target": { "node": MESH_NODE, "path": "weights" },
                }));
                let interpolation = if step { "STEP" } else { "LINEAR" };
                samplers.push(json!({
                    "input": input, "output": output, "interpolation": interpolation,
                }));
            }
            for track in &animation.looks {
                let input = add_times(self, &mut data, &track.times);
                let interpolation = if track.step { "STEP" } else { "LINEAR" };
                // Each mesh has a material of its own.
                let meshes = model.meshes.iter().enumerate();
                for (at, _) in meshes.filter(|(_, mesh)| mesh.moving_look == Some(track.look)) {
                    let (path, shape, values) = match &track.values {
                        LookValues::Color(all) => (COLOR_PATH, "VEC4", bytes(all.iter().copied())),
                        LookValues::Glow(all) => {
                            let all = all.iter().map(|glow| glow.map(|n| n / strengths[at]));
                            (GLOW_PATH, "VEC3", bytes(all))
                        }
                    };
                    let output = self.part(view, data.len(), shape, F32, values.len());
                    data.extend(values);
                    let pointer = json!({ "pointer": format!("/materials/{at}/{path}") });
                    channels.push(json!({
                        "sampler": samplers.len(),
                        "target": { "path": "pointer", "extensions": { POINTER: pointer } },
                    }));
                    samplers.push(json!({
                        "input": input, "output": output, "interpolation": interpolation,
                    }));
                }
            }
            let mut written = json!({
                "name": animation.name,
                "channels": channels,
                "samplers": samplers,
            });
            if animation.repeats || !animation.events.is_empty() {
                let events = animation.events.iter().map(|event| Moment {
                    at: event.at,
                    name: event.name.clone(),
                });
                let facts = Facts {
                    repeats: animation.repeats,
                    events: events.collect(),
                };
                written["extras"] = json!({ "isotope": facts });
            }
            animations.push(written);
        }
        self.view(&data);
        animations.into()
    }
}
