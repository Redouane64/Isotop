// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Models: files from Blender, and what they are converted to.

use crate::{Shape, Target};
use animations::{Act, Acts, Adjustments, AnimationSet, Ground, Situation, Surface};
use assets::{
    Animation, Asset, Attachment, Bone, Event, Importers, Lighter, LighterVersion, Look, LookTrack,
    LookValues, Model, Motion, MovingLook, Offset, ShapeTrack, Skeleton, Skin, Texture, Track,
    Transform, Values,
};
use content::ModelOutline;
use game_client::item_file::ItemPlace;
use game_shared::Figure;
use game_shared::gait::IDLE;
use glam::{Mat3, Mat4, Quat, Vec3};
use hitboxes::{Body, MAX_POSITION};
use map_api::{Brush, ModelShape, PlacedModel, Plays, Solid};
use modules::Registry;
use std::sync::Arc;
use std::time::Duration;

const MIB: usize = 1 << 20;

/// A picture of any size that is read, as for PNG files, and beside it the ones
/// that a model may keep.
const MAX_MEMORY: usize = 2 * 64 * MIB + Texture::MAX_FILE_BYTES + 3 * Model::MAX_FILE_BYTES;

/// Two triangles with every attribute, in a stretched, mirrored and turned object
/// inside another, and one without indices, normals or a material. Then a rig: a
/// triangle that follows two bones in a turned object, with an animation of both, and
/// of the first object, which has no bones, and of the color and glow of materials. Some
/// points have colors, one material glows as a picture says, and one shows its backs.
/// The triangles without normals and those of the rig also have shape keys.
const DESCRIPTION: &str = r#"{ "asset" : { "version" : "2.0" , "extras" : { "isotope" : { "source" : "ab" , "importer" : 1 , "before" : { "triangles" : 9 , "texture_size" : 8 , "bones" : 1 } } } } , "scene" : 0 ,
"scenes" : [ { "nodes" : [ 0 , 2 , 3 , 6 ] } ] ,
"nodes" : [
{ "children" : [ 1 ] , "translation" : [ 1 , 2 , 3 ] , "rotation" : [ 0 , 1 , 0 , 1 ] } ,
{ "mesh" : 0 , "scale" : [ -2 , 1 , 0.5 ] } ,
{ "mesh" : 1 , "matrix" : [ 1 , 0 , 0 , 0 , 0 , 1 , 0 , 0 , 0 , 0 , 1 , 0 , 5 , 0 , 0 , 1 ] } ,
{ "children" : [ 4 ] , "rotation" : [ 1 , 0 , 0 , 1 ] , "scale" : [ 2 , 2 , 2 ] } ,
{ "name" : "low" , "children" : [ 5 ] } ,
{ "name" : "high" , "translation" : [ 0 , 1 , 0 ] , "children" : [ 7 ] } ,
{ "mesh" : 2 , "skin" : 0 } ,
{ "name" : "hand" , "translation" : [ 0 , 1 , 0 ] , "rotation" : [ 1 , 0 , 0 , 1 ] } ] ,
"skins" : [ { "joints" : [ 4 , 5 ] , "inverseBindMatrices" : 6 } ] ,
"animations" : [ { "name" : "walk" , "channels" : [
{ "sampler" : 0 , "target" : { "node" : 5 , "path" : "rotation" } } ,
{ "sampler" : 1 , "target" : { "node" : 4 , "path" : "translation" } } ,
{ "sampler" : 1 , "target" : { "node" : 4 , "path" : "scale" } } ,
{ "sampler" : 0 , "target" : { "node" : 1 , "path" : "rotation" } } ,
{ "sampler" : 2 , "target" : { "node" : 6 , "path" : "weights" } } ,
{ "sampler" : 0 , "target" : { "path" : "pointer" , "extensions" : { "KHR_animation_pointer" : { "pointer" : "/materials/0/pbrMetallicRoughness/baseColorFactor" } } } } ,
{ "sampler" : 1 , "target" : { "path" : "pointer" , "extensions" : { "KHR_animation_pointer" : { "pointer" : "/materials/1/emissiveFactor" } } } } ,
{ "sampler" : 3 , "target" : { "path" : "pointer" , "extensions" : { "KHR_animation_pointer" : { "pointer" : "/materials/1/extensions/KHR_materials_emissive_strength/emissiveStrength" } } } } ] , "samplers" : [
{ "input" : 7 , "output" : 8 , "interpolation" : "LINEAR" } ,
{ "input" : 7 , "output" : 9 , "interpolation" : "STEP" } ,
{ "input" : 7 , "output" : 12 } ,
{ "input" : 7 , "output" : 7 } ] ,
"extras" : { "isotope" : { "repeats" : true , "events" : [ { "at" : 0.5 , "name" : "step" } ] } } } ] ,
"meshes" : [
{ "primitives" : [ { "attributes" : { "POSITION" : 0 , "NORMAL" : 1 , "TEXCOORD_0" : 2 , "COLOR_0" : 0 } , "indices" : 3 , "material" : 0 , "mode" : 4 } ,
{ "attributes" : { "POSITION" : 0 , "TEXCOORD_1" : 4 } , "indices" : 3 , "material" : 1 } ] } ,
{ "primitives" : [ { "attributes" : { "POSITION" : 5 } , "targets" : [ { "POSITION" : 13 } ] } ] , "weights" : [ 0.5 ] } ,
{ "primitives" : [ { "attributes" : { "POSITION" : 5 , "JOINTS_0" : 10 , "WEIGHTS_0" : 11 , "COLOR_0" : 11 } , "targets" : [ { "POSITION" : 13 , "NORMAL" : 14 } , { "NORMAL" : 13 } ] } ] ,
"weights" : [ 0 , 1 ] , "extras" : { "targetNames" : [ "smile" , "frown" ] } } ] ,
"materials" : [
{ "name" : "Paint.001" , "alphaMode" : "BLEND" , "doubleSided" : true , "pbrMetallicRoughness" : { "baseColorFactor" : [ 1 , 0.5 , 0 , 0.5 ] , "baseColorTexture" : { "index" : 0 } } } ,
{ "alphaMode" : "MASK" , "emissiveFactor" : [ 1 , 0.5 , 0 ] , "emissiveTexture" : { "index" : 0 , "texCoord" : 1 } , "extensions" : { "KHR_materials_emissive_strength" : { "emissiveStrength" : 2 } } , "pbrMetallicRoughness" : { "baseColorTexture" : { "index" : 0 , "texCoord" : 1 } } } ] ,
"textures" : [ { "source" : 0 } ] ,
"images" : [ { "bufferView" : 2 , "mimeType" : "image/png" } ] ,
"accessors" : [
{ "bufferView" : 0 , "byteOffset" : 0 , "componentType" : 5126 , "count" : 4 , "type" : "VEC3" } ,
{ "bufferView" : 0 , "byteOffset" : 12 , "componentType" : 5126 , "count" : 4 , "type" : "VEC3" } ,
{ "bufferView" : 0 , "byteOffset" : 24 , "componentType" : 5126 , "count" : 4 , "type" : "VEC2" } ,
{ "bufferView" : 1 , "componentType" : 5123 , "count" : 6 , "type" : "SCALAR" } ,
{ "bufferView" : 0 , "byteOffset" : 24 , "componentType" : 5123 , "normalized" : true , "count" : 4 , "type" : "VEC2" } ,
{ "bufferView" : 0 , "componentType" : 5126 , "count" : 3 , "type" : "VEC3" } ,
{ "bufferView" : 3 , "componentType" : 5126 , "count" : 2 , "type" : "MAT4" } ,
{ "bufferView" : 3 , "byteOffset" : 128 , "componentType" : 5126 , "count" : 2 , "type" : "SCALAR" } ,
{ "bufferView" : 3 , "byteOffset" : 136 , "componentType" : 5126 , "count" : 2 , "type" : "VEC4" } ,
{ "bufferView" : 3 , "byteOffset" : 168 , "componentType" : 5126 , "count" : 2 , "type" : "VEC3" } ,
{ "bufferView" : 3 , "byteOffset" : 192 , "componentType" : 5121 , "count" : 3 , "type" : "VEC4" } ,
{ "bufferView" : 3 , "byteOffset" : 204 , "componentType" : 5121 , "normalized" : true , "count" : 3 , "type" : "VEC4" } ,
{ "bufferView" : 3 , "byteOffset" : 128 , "componentType" : 5126 , "count" : 4 , "type" : "SCALAR" } ,
{ "componentType" : 5126 , "count" : 3 , "type" : "VEC3" , "sparse" : { "count" : 2 , "indices" : { "bufferView" : 1 , "componentType" : 5123 } , "values" : { "bufferView" : 3 , "byteOffset" : 168 } } } ,
{ "bufferView" : 3 , "byteOffset" : 168 , "componentType" : 5126 , "count" : 3 , "type" : "VEC3" } ] ,
"bufferViews" : [
{ "buffer" : 0 , "byteOffset" : 0 , "byteLength" : 128 , "byteStride" : 32 } ,
{ "buffer" : 0 , "byteOffset" : 128 , "byteLength" : 12 } ,
{ "buffer" : 0 , "byteOffset" : 356 , "byteLength" : LENGTH } ,
{ "buffer" : 0 , "byteOffset" : 140 , "byteLength" : 216 } ] ,
"buffers" : [ { "byteLength" : 1000 } ] }"#;

/// What the description refers to.
fn data() -> Vec<u8> {
    let mut data = Vec::new();
    for (x, y) in [(0.0f32, 0.0f32), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
        let point = [x, y, 0.0, 0.0, 0.0, 1.0, x, y];
        data.extend(point.map(f32::to_le_bytes).as_flattened());
    }
    let corners = [0u16, 1, 2, 0, 2, 3];
    data.extend(corners.map(u16::to_le_bytes).as_flattened());
    let unmoved = Mat4::IDENTITY.to_cols_array();
    let lower = Mat4::from_translation(-Vec3::Y).to_cols_array();
    let times = [0.5, 1.5];
    let turns = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0];
    let moves = [1.0, 1.0, 1.0, 2.0, 2.0, 2.0];
    let numbers = [&unmoved[..], &lower, &times, &turns, &moves].concat();
    data.extend(numbers.iter().flat_map(|n: &f32| n.to_le_bytes()));
    data.extend([0, 1, 0, 0].repeat(3));
    data.extend([255, 0, 0, 0, 100, 155, 0, 0, 0, 255, 0, 0]);
    data.extend(picture());
    data
}

fn picture() -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, 2, 2);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[200; 16]).unwrap();
    writer.finish().unwrap();
    file
}

fn description() -> String {
    DESCRIPTION.replace("LENGTH", &picture().len().to_string())
}

fn glb(description: &[u8], data: &[u8]) -> Vec<u8> {
    let length = |bytes: &[u8]| (bytes.len() as u32).to_le_bytes();
    let mut file = [
        &b"glTF"[..],
        &2u32.to_le_bytes(),
        &[0; 4],
        &length(description),
        b"JSON",
    ]
    .concat();
    file.extend(description);
    file.extend([&length(data), &b"BIN\0"[..], data].concat());
    let whole = length(&file);
    file[8..12].copy_from_slice(&whole);
    file
}

fn import(file: &[u8]) -> bool {
    thread_local! {
        static IMPORTERS: Importers = {
            let modules: [&dyn modules::Module; 3] = [
                &texture_jpeg::JpegModule,
                &texture_png::PngModule,
                &model_gltf::GltfModule,
            ];
            let mut registry: Registry = modules::assemble(&modules).unwrap();
            registry.take().unwrap()
        };
    }
    IMPORTERS.with(|importers| reduce(file, importers));
    if let Some(mark) = model_gltf::mark(file) {
        assert!(mark.source.len() <= file.len());
    }
    match IMPORTERS.with(|importers| model_gltf::import(file, importers)) {
        Ok(model) => {
            check(&model);
            check_lighter(&model);
            assert_eq!(Model::decode(&model.encode()), Ok(model));
            true
        }
        Err(mistake) => {
            assert!(!mistake.message.is_empty() && mistake.message.len() < 1000);
            assert!(!mistake.message.contains(char::is_control));
            false
        }
    }
}

/// To a single triangle if that works, and as a new file.
fn reduce(file: &[u8], importers: &Importers) {
    let Ok(model) = model_gltf::import_source(file, importers, 1) else {
        return;
    };
    assert!(model.textures.iter().all(|t| (t.width, t.height) == (1, 1)));
    for triangles in [1, model.triangles() / 2] {
        let Ok(reduced) = model_reduce::reduce(&model, triangles) else {
            continue;
        };
        check(&reduced);
        assert!(reduced.triangles() <= triangles);
        // It can refuse a skeleton that is only just allowed.
        if let Ok(read) = model_gltf::import(&model_gltf::write(&reduced, None), importers) {
            assert_eq!(read.triangles(), reduced.triangles());
        }
    }
}

/// Each version is lighter than the one before, and belongs to the model.
fn check_lighter(model: &Model) {
    let lighter = model_reduce::lighter(model);
    assert_eq!(Lighter::decode(&lighter.encode()).as_ref(), Ok(&lighter));
    let mut before = model.triangles();
    for version in lighter.of(model).into_iter().flatten() {
        assert!((1..before).contains(&version.triangles()));
        before = version.triangles();
        let mut meshes = model.clone();
        meshes.meshes.clone_from(&version.meshes);
        check(&meshes);
    }
}

/// What renderers and everything else rely on.
fn check(model: &Model) {
    let triangles: usize = model.meshes.iter().map(|m| m.triangles.len()).sum();
    assert!((1..=50_000).contains(&triangles));
    for texture in &model.textures {
        assert!(texture.width <= 2048 && texture.height <= 2048);
    }
    for mesh in &model.meshes {
        for texture in [Some(mesh.texture), mesh.glow_texture]
            .into_iter()
            .flatten()
        {
            assert!((texture as usize) < model.textures.len());
        }
        assert!(mesh.colors.is_empty() || mesh.colors.len() == mesh.points.len());
        check_look(mesh.look);
        for &corner in mesh.triangles.as_flattened() {
            assert!((corner as usize) < mesh.points.len());
        }
        for point in &mesh.points {
            assert!(point.position.iter().all(|n| n.abs() <= 1000.0));
            assert!(point.uv.iter().all(|n| n.is_finite()));
            let length: f32 = point.normal.iter().map(|n| n * n).sum();
            assert!((length - 1.0).abs() < 0.02);
        }
    }
    check_hitboxes(model);
    let Some(skeleton) = &model.skeleton else {
        return;
    };
    assert!((1..=128).contains(&skeleton.bones.len()));
    check_motion(model, skeleton);
    let end = |animation: &Animation| (Some(animation.clone()), animation.seconds());
    let mut poses = vec![(None, 0.0)];
    poses.extend(skeleton.animations.iter().take(4).map(end));
    for (animation, end) in poses {
        for seconds in [-1.0, end / 3.0, end, f32::NAN] {
            let pose = skeleton.pose(animation.as_ref(), seconds);
            for attachment in &skeleton.attachments {
                assert!(pose.attachment(skeleton, &attachment.name).is_some());
            }
            let (bones, shapes) = (pose.matrices(skeleton), pose.shapes());
            assert!(shapes.iter().all(|weight| weight.abs() <= 10.0));
            for mesh in &model.meshes {
                check_look(mesh.shown_look(pose.looks()));
                assert_eq!(mesh.bent(&bones, shapes).len(), mesh.points.len());
                for point in mesh.shaped(shapes) {
                    let normal = Vec3::from(point.normal).length();
                    assert!((normal - 1.0).abs() < 0.02);
                }
            }
        }
    }
}

fn check_look(look: Look) {
    assert!(look.color.iter().all(|n| (0.0..=1.0).contains(n)));
    assert!(look.glow.iter().all(|n| (0.0..=100.0).contains(n)));
}

/// The placeholder on two bones, with a shape key and a look that changes, with an
/// animation.
fn moving() -> Model {
    let mut model = Model::placeholder();
    model.limit(4);
    let bone = |name: &str, parent| Bone {
        name: name.into(),
        parent,
        rest: Transform::NONE,
        to_bone: Mat4::IDENTITY,
    };
    let track = |step, values| Track {
        bone: 1,
        step,
        times: vec![0.0, 1.0],
        values,
    };
    let tracks = vec![
        track(true, Values::Position(vec![Vec3::ZERO, Vec3::X])),
        track(false, Values::Rotation(vec![Quat::IDENTITY; 2])),
        track(false, Values::Scale(vec![Vec3::ONE; 2])),
    ];
    let look = |step, values| LookTrack {
        look: 0,
        step,
        times: vec![0.0, 1.0],
        values,
    };
    model.skeleton = Some(Skeleton {
        bones: vec![bone("low", None), bone("high", Some(0))],
        animations: vec![Animation {
            name: "walk".into(),
            repeats: true,
            events: vec![Event {
                at: 0.5,
                name: "step".into(),
            }],
            tracks,
            shapes: vec![ShapeTrack {
                shape: 0,
                step: false,
                times: vec![0.0, 1.0],
                weights: vec![0.0, 1.0],
            }],
            looks: vec![
                look(false, LookValues::Color(vec![[1.0; 4], [0.5; 4]])),
                look(true, LookValues::Glow(vec![[0.0; 3], [2.0; 3]])),
            ],
        }],
        shapes: vec![assets::Shape {
            name: "smile".into(),
            rest: 0.5,
        }],
        looks: vec![MovingLook {
            material: "lamp".into(),
            rest: Look::PLAIN,
        }],
        attachments: vec![Attachment {
            name: "hand".into(),
            bone: 1,
            place: Transform::NONE,
        }],
    });
    for mesh in &mut model.meshes {
        mesh.moving_look = Some(0);
        mesh.skins = vec![Skin::one(1); mesh.points.len()];
        mesh.shapes = vec![vec![Offset {
            point: 3,
            position: [0.0, 0.0, 1.0],
            normal: [1.0, 0.0, 0.0],
        }]];
    }
    model
}

pub const GLTF: Target = Target {
    name: "gltf",
    readers: &[
        "model_gltf::import",
        "model_gltf::import_source",
        "model_gltf::file::File::read",
        "model_gltf::skeleton::Weights::skin",
        "model_gltf::file::mark",
    ],
    shape: Shape::Packet,
    seeds: || vec![glb(description().as_bytes(), &data())],
    max_len: 16 * 1024,
    max_memory: MAX_MEMORY,
    max_time: Duration::from_secs(5),
    run: |input| {
        let mut input = input.to_vec();
        repair_lengths(&mut input);
        import(&input)
    },
};

/// Otherwise nearly every damaged file would be refused as cut short.
fn repair_lengths(file: &mut [u8]) {
    let whole = file.len() as u32;
    let data = file.windows(4).position(|name| name == b"BIN\0");
    let Some(data) = data.filter(|at| *at >= 24) else {
        return;
    };
    file[8..12].copy_from_slice(&whole.to_le_bytes());
    file[12..16].copy_from_slice(&(data as u32 - 24).to_le_bytes());
    file[data - 4..data].copy_from_slice(&(whole - data as u32 - 4).to_le_bytes());
}

/// Only the JSON of such a file, beside data that is right.
pub const GLTF_DESCRIPTION: Target = Target {
    name: "gltf_description",
    readers: &["model_gltf::import"],
    shape: Shape::Text(&[
        "{",
        "}",
        "[",
        "]",
        ",",
        ":",
        "null",
        "true",
        "\"\"",
        "0",
        "1",
        "4294967295",
        "4294967296",
        "18446744073709551615",
        "1e400",
        "-1",
        "3e38",
        "5121",
        "5123",
        "5125",
        "5126",
        "\"skin\"",
        "\"joints\"",
        "\"scale\"",
        "\"weights\"",
        "\"STEP\"",
        "\"CUBICSPLINE\"",
        "\"VEC4\"",
        "\"MAT4\"",
        "\"targets\"",
        "\"sparse\"",
        "\"isotope\"",
        "\"events\"",
        "\"targetNames\"",
        "\"uri\"",
        "\"children\"",
        "\"mesh\"",
        "\"indices\"",
        "\"SCALAR\"",
        "\"VEC2\"",
        "\"VEC3\"",
        "\"image/jpeg\"",
        "\"../../a.bin\"",
        "\"\\u001b\"",
    ]),
    seeds: || vec![description().into()],
    max_len: 256 * 1024,
    max_memory: MAX_MEMORY,
    max_time: Duration::from_secs(5),
    run: |input| import(&glb(input, &data())),
};

/// What a model's engine file holds, without the header.
pub const MODEL: Target = Target {
    name: "model",
    readers: &["assets::model::Model::decode"],
    shape: Shape::Packet,
    seeds: || {
        let mut model = Model::placeholder();
        model.limit(4);
        vec![model.encode(), moving().encode()]
    },
    max_len: 4096,
    max_memory: MIB,
    max_time: Duration::from_secs(3),
    run: |input| {
        let Ok(model) = Model::decode(input) else {
            return false;
        };
        check(&model);
        assert_eq!(model.encode(), input);
        true
    },
};

/// What the cache keeps of the lighter versions of a model, without the header.
pub const LIGHTER: Target = Target {
    name: "lighter_model",
    readers: &["assets::lighter::Lighter::decode"],
    shape: Shape::Packet,
    seeds: || {
        let version = |model: &Model, triangles, change| {
            let mut meshes = model.meshes.clone();
            meshes[0].triangles.truncate(triangles);
            meshes[0].points.truncate(triangles * 2);
            meshes[0].skins.truncate(triangles * 2);
            LighterVersion { meshes, change }
        };
        let of = |model: &Model| {
            let versions = [version(model, 6, 0.01), version(model, 4, 0.02)];
            Lighter::new(versions).encode()
        };
        let moving = of(&moving());
        vec![moving, of(&Model::placeholder()), Lighter::none().encode()]
    },
    max_len: 4096,
    max_memory: MIB,
    max_time: Duration::from_secs(3),
    run: |input| {
        let Ok(lighter) = Lighter::decode(input) else {
            return false;
        };
        for model in [moving(), Model::placeholder()] {
            for version in lighter.of(&model).into_iter().flatten() {
                let mut model = model.clone();
                model.meshes.clone_from(&version.meshes);
                check(&model);
            }
        }
        true
    },
};

/// What the cache keeps of a model for the maps that place it, without the header.
pub const OUTLINE: Target = Target {
    name: "model_outline",
    readers: &["content::outline::ModelOutline::decode"],
    shape: Shape::Packet,
    seeds: || {
        let mut empty = ModelOutline::placeholder();
        let cube = empty.encode();
        empty.shape.opaque.clear();
        vec![cube, empty.encode()]
    },
    max_len: 4096,
    max_memory: MIB,
    max_time: Duration::from_secs(3),
    run: |input| {
        let Ok(outline) = ModelOutline::decode(input) else {
            return false;
        };
        assert_eq!(outline.encode(), input);
        let ModelShape { min, max, opaque } = &outline.shape;
        assert!(min.is_finite() && max.is_finite() && min.cmple(*max).all());
        for corner in opaque.as_flattened() {
            assert!(min.cmple(*corner).all() && corner.cmple(*max).all());
        }
        for (solid, scale) in [(Solid::Hull, 1.0), (Solid::Hull, 0.01), (Solid::Box, 100.0)] {
            let model = PlacedModel {
                line: None,
                name: "a".into(),
                position: Vec3::ONE,
                rotation: Mat3::from_rotation_z(1.0),
                scale,
                solid,
                plays: Plays::All,
                mover: None,
                shape: Some(Arc::new(outline.shape.clone())),
                animations: outline.animations.clone(),
                brushes: Vec::new(),
            };
            let (low, high) = model.bounds();
            assert!(low.is_finite() && high.is_finite());
            for face in outline.reach.place(&model).iter().flat_map(Brush::faces) {
                assert!(face.plane.normal.is_finite() && face.plane.distance.is_finite());
            }
        }
        true
    },
};

/// Nothing of a model that plays may leave its box, or it would disappear from the picture.
fn check_motion(model: &Model, skeleton: &Skeleton) {
    let named = skeleton.animations.iter().take(4);
    let named = named.filter_map(|animation| Motion::named(skeleton, &animation.name));
    for motion in named.chain(Motion::all(skeleton)) {
        let Some([min, max]) = motion.bounds(model) else {
            continue;
        };
        let length = skeleton.animations.iter().map(Animation::seconds);
        let length = f64::from(length.fold(0.0, f32::max));
        for share in [0.0, 0.1, 0.37, 0.5, 0.93, 2.6] {
            let pose = motion.pose(skeleton, share * length);
            let bones = pose.matrices(skeleton);
            assert!(bones.iter().all(|bone| bone.is_finite()));
            for mesh in &model.meshes {
                for point in mesh.bent(&bones, pose.shapes()) {
                    let is_in = |i: usize| (min[i]..=max[i]).contains(&point.position[i]);
                    assert!((0..3).all(is_in), "{point:?} {min:?} {max:?}");
                }
            }
        }
    }
}

fn standing() -> Figure {
    Figure {
        position: Vec3::ZERO,
        yaw: 1.0,
        pitch: 0.0,
        ducked: false,
        animations: vec![IDLE],
        acting: Vec::new(),
        item: None,
        limp: None,
    }
}

/// Servers find the hitboxes of any model that they can read.
fn check_hitboxes(model: &Model) {
    let body = Body::new(model);
    let bones = model.skeleton.as_ref().map_or(1, |s| s.bones.len());
    assert!((1..=bones).contains(&body.hitboxes().len()));
    let figure = standing();
    let (from, to) = (Vec3::new(-9.0, 0.1, 1.0), Vec3::new(9.0, 0.1, 1.0));
    for (from, to) in [(from, to), (Vec3::Z, Vec3::Z), (from * 1e30, to * 1e30)] {
        if let Some(hit) = body.trace(&figure, None, from, to) {
            assert!((0.0..=1.0).contains(&hit.share) && hit.place.is_finite());
        }
    }
    check_ragdoll(&body, &figure);
}

/// Starts a file so that both bones have a box, and the second a joint.
const BOXES: &str = "[low]\npart = \"legs\"\nmin = [ -1 , -1 , 0 ]\nmax = [ 1 , 1 , 2 ]\n";

/// Whatever the hitboxes are, a ragdoll of them is possible, or there is none.
fn check_ragdoll(body: &Body, figure: &Figure) {
    let Some(assembly) = body.assembly(figure, None, Vec3::ZERO) else {
        return;
    };
    assert!(assembly.is_possible());
    assert_eq!(assembly.parts.len(), body.part_count());
    assert_eq!(assembly.joints.len() + 1, assembly.parts.len());
    let places: Vec<_> = assembly.parts.iter().map(|p| p.moving.place).collect();
    let turns: Vec<_> = places.iter().map(|place| place.turn).collect();
    let limp = body.limp_from_turns(places[0].position, &turns);
    for limp in [limp, body.limp(&places)] {
        let figure = Figure {
            limp: Some(Arc::new(limp.expect("as many as it has"))),
            ..figure.clone()
        };
        let places = body.places(&figure, None);
        assert_eq!(places.len(), body.hitboxes().len());
        body.trace(&figure, None, Vec3::splat(-9.0), Vec3::splat(9.0));
    }
}

/// The text file beside a model.
pub const HITBOXES: Target = Target {
    name: "hitboxes",
    readers: &["hitboxes::Body::change", "hitboxes::file::changed"],
    shape: Shape::Text(&[
        "=",
        "[",
        "]",
        ",",
        "[low]",
        "[high]",
        "[\"\\u0000\"]",
        "part",
        "min",
        "max",
        "skip",
        "joint",
        "{",
        "}",
        "swing",
        "twist",
        "bend",
        "around",
        "\"-x\"",
        "180",
        "true",
        "false",
        "\"stomach\"",
        "\"tail\"",
        "nan",
        "inf",
        "1e400",
        "1000.1",
        "-1000",
        "9223372036854775808",
    ]),
    seeds: || {
        let all = "[low]\npart = \"legs\"\nmin = [ -0.1 , 0 , -1e-3 ]\nmax = [ 1 , 2 , 3 ]\n\
                   [high]\nskip = true\n";
        let joints = [
            "joint = { swing = 60, twist = 30 }",
            "joint = { bend = [ 0 , 130 ], around = \"x\" }",
            "joint = { bend = [ -9 , 9 ], around = [ 1 , 0 , -1 ] }",
        ];
        let file = |joint| format!("{}[high]\npart = \"head\"\n{joint}\n", BOXES);
        let mut seeds = vec![all.into(), "[high]\npart = \"head\"\n".into()];
        seeds.extend(joints.map(|joint| file(joint).into()));
        seeds
    },
    max_len: 4096,
    max_memory: MIB,
    max_time: Duration::from_secs(3),
    run: |input| {
        let found = Body::new(&moving());
        let mut body = found.clone();
        if let Err(error) = body.change(input) {
            assert_eq!(body, found);
            assert!(!error.message.is_empty() && error.message.chars().count() <= 700);
            assert!(!error.message.contains(char::is_control));
            return false;
        }
        assert!(body.hitboxes().len() <= 2);
        for hitbox in body.hitboxes() {
            assert!(hitbox.bone < 2 && hitbox.min.cmple(hitbox.max).all());
            let far = hitbox.min.abs().max(hitbox.max.abs());
            assert!(far.max_element() <= MAX_POSITION);
        }
        assert_eq!(body.places_in(None).len(), body.hitboxes().len());
        check_ragdoll(&body, &standing());
        true
    },
};

struct Slope;

impl Ground for Slope {
    fn below(&self, from: Vec3, _: f32) -> Option<Surface> {
        Some(Surface {
            place: from.with_z(from.x * 0.5),
            normal: Vec3::new(-0.5, 0.0, 1.0).normalize(),
        })
    }
}

/// The other text file beside a model.
pub const ANIMATIONS: Target = Target {
    name: "animations",
    readers: &[
        "animations::AnimationSet::change",
        "animations::file::changed",
    ],
    shape: Shape::Text(&[
        "=",
        "[",
        "]",
        "{",
        "}",
        ",",
        "[moves.walk]",
        "[actions.wave]",
        "[[adjust]]",
        "kind",
        "moves",
        "front",
        "acting",
        "legs",
        "reach",
        "tilt",
        "side",
        "\"aim\"",
        "\"feet\"",
        "\"high\"",
        "\"shin\"",
        "share",
        "animation",
        "speed",
        "fade",
        "fade_from",
        "bones",
        "repeats",
        "events",
        "at",
        "sound",
        "\"low\"",
        "\"models/a.glb\"",
        "true",
        "0.5",
        "nan",
        "inf",
        "-1",
        "1e400",
        "9223372036854775808",
    ]),
    seeds: || {
        let all = "share = [ \"models/a.glb\" ]\n[moves.run]\nspeed = 6\nfade = 0.1\n\
                   fade_from = { idle = 0.05 }\nevents = [ { at = 0.3 , sound = \"step\" } ]\n\
                   [actions.wave]\nanimation = \"sway\"\nbones = [ \"high\" ]\nrepeats = true\n\
                   events = [ { at = 0 , sound = \"rattle\" } ]\n";
        let adjusted = "[[adjust]]\nkind = \"aim\"\nfront = \"high\"\nup = 80\n\
                        bones = { low = 0.5 , high = 0.5 }\nacting = { shin = 0.5 }\n\
                        [[adjust]]\nkind = \"feet\"\nmoves = [ \"idle\" ]\nreach = 0.3\n\
                        tilt = 20\nlegs = [ [ \"high\" , \"shin\" , \"foot\" ] ]\n\
                        [actions.sway]\nbones = [ \"shin\" ]\n";
        let old = "[actions.sway]\n";
        vec![all.into(), old.into(), adjusted.into()]
    },
    max_len: 4096,
    max_memory: MIB,
    max_time: Duration::from_secs(3),
    run: |input| {
        let mut set = AnimationSet::default();
        if let Err(error) = set.change(input) {
            assert_eq!(set, AnimationSet::default());
            assert!(!error.message.is_empty() && error.message.chars().count() <= 700);
            assert!(!error.message.contains(char::is_control));
            return false;
        }
        let mut skeleton = moving().skeleton.expect("it moves");
        // So that it has a leg too.
        for name in ["shin", "foot"] {
            skeleton.bones.push(Bone {
                name: name.into(),
                parent: Some(skeleton.bones.len() as u8 - 1),
                rest: Transform {
                    position: Vec3::new(0.0, -0.1, -0.4),
                    ..Transform::NONE
                },
                to_bone: Mat4::from_translation(Vec3::Z),
            });
        }
        let skeleton = &skeleton;
        set.fit(skeleton);
        let mut known = Adjustments::default();
        for adjustment in body_poses::ADJUSTMENTS {
            known.add(adjustment).expect("all have other names");
        }
        set.fit_adjustments(skeleton, &known);
        let mut acts = Acts::default();
        for number in 1..=4 {
            let time = f64::from(number) * 0.1;
            acts.begin(
                Act {
                    action: number,
                    number,
                },
                time,
            );
            let acting = acts.at(&set, time + 0.05);
            let about = Situation {
                look: [f32::from(number) - 2.0, 0.7],
                ground: Some(&Slope),
            };
            let adjusted = set.adjusted_pose(skeleton, &[IDLE], &acting, about);
            for pose in [set.pose(skeleton, &[IDLE], &acting), adjusted] {
                assert!(pose.places(skeleton).iter().all(Mat4::is_finite));
            }
        }
        assert!(acts.events(&set, 0.0, 9.0).len() < 1000);
        true
    },
};

/// The text file about something to hold.
pub const ITEM: Target = Target {
    name: "item",
    readers: &["game_client::item_file::ItemPlace::parse"],
    shape: Shape::Text(&[
        "=",
        "[",
        "]",
        ",",
        "place",
        "turn",
        "0.5",
        "-1",
        "nan",
        "inf",
        "1e400",
        "\"1\"",
        "9223372036854775808",
    ]),
    seeds: || {
        vec![
            "place = [ 0.2 , 0.5 , -0.3 ]\nturn = -20\n".into(),
            "turn = 1.5\n".into(),
        ]
    },
    max_len: 1024,
    max_memory: MIB,
    max_time: Duration::from_secs(3),
    run: |input| match ItemPlace::parse(input) {
        Err(error) => {
            assert!(!error.message.is_empty() && error.message.chars().count() <= 700);
            assert!(!error.message.contains(char::is_control));
            false
        }
        Ok(ItemPlace { place, turn }) => {
            assert!(place.abs().max_element() <= 1.0 && place.y >= 0.1);
            assert!(turn.abs() <= 180.0);
            true
        }
    },
};
