// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Models: files from Blender, and what they are converted to.

use crate::{Shape, Target};
use assets::{Asset, Importers, Model, Texture};
use modules::Registry;
use std::time::Duration;

const MIB: usize = 1 << 20;

/// A picture of any size that is read, as for PNG files, and beside it the ones
/// that a model may keep.
const MAX_MEMORY: usize = 2 * 64 * MIB + Texture::MAX_FILE_BYTES + 3 * Model::MAX_FILE_BYTES;

/// Two triangles with every attribute, in a stretched, mirrored and turned object
/// inside another, and one without indices, normals or a material.
const DESCRIPTION: &str = r#"{ "asset" : { "version" : "2.0" } , "scene" : 0 ,
"scenes" : [ { "nodes" : [ 0 , 2 ] } ] ,
"nodes" : [
{ "children" : [ 1 ] , "translation" : [ 1 , 2 , 3 ] , "rotation" : [ 0 , 1 , 0 , 1 ] } ,
{ "mesh" : 0 , "scale" : [ -2 , 1 , 0.5 ] } ,
{ "mesh" : 1 , "matrix" : [ 1 , 0 , 0 , 0 , 0 , 1 , 0 , 0 , 0 , 0 , 1 , 0 , 5 , 0 , 0 , 1 ] } ] ,
"meshes" : [
{ "primitives" : [ { "attributes" : { "POSITION" : 0 , "NORMAL" : 1 , "TEXCOORD_0" : 2 } , "indices" : 3 , "material" : 0 , "mode" : 4 } ,
{ "attributes" : { "POSITION" : 0 , "TEXCOORD_1" : 4 } , "indices" : 3 , "material" : 1 } ] } ,
{ "primitives" : [ { "attributes" : { "POSITION" : 5 } } ] } ] ,
"materials" : [
{ "name" : "Paint.001" , "alphaMode" : "BLEND" , "pbrMetallicRoughness" : { "baseColorFactor" : [ 1 , 0.5 , 0 , 0.5 ] , "baseColorTexture" : { "index" : 0 } } } ,
{ "alphaMode" : "MASK" , "pbrMetallicRoughness" : { "baseColorTexture" : { "index" : 0 , "texCoord" : 1 } } } ] ,
"textures" : [ { "source" : 0 } ] ,
"images" : [ { "bufferView" : 2 , "mimeType" : "image/png" } ] ,
"accessors" : [
{ "bufferView" : 0 , "byteOffset" : 0 , "componentType" : 5126 , "count" : 4 , "type" : "VEC3" } ,
{ "bufferView" : 0 , "byteOffset" : 12 , "componentType" : 5126 , "count" : 4 , "type" : "VEC3" } ,
{ "bufferView" : 0 , "byteOffset" : 24 , "componentType" : 5126 , "count" : 4 , "type" : "VEC2" } ,
{ "bufferView" : 1 , "componentType" : 5123 , "count" : 6 , "type" : "SCALAR" } ,
{ "bufferView" : 0 , "byteOffset" : 24 , "componentType" : 5123 , "normalized" : true , "count" : 4 , "type" : "VEC2" } ,
{ "bufferView" : 0 , "componentType" : 5126 , "count" : 3 , "type" : "VEC3" } ] ,
"bufferViews" : [
{ "buffer" : 0 , "byteOffset" : 0 , "byteLength" : 128 , "byteStride" : 32 } ,
{ "buffer" : 0 , "byteOffset" : 128 , "byteLength" : 12 } ,
{ "buffer" : 0 , "byteOffset" : 140 , "byteLength" : LENGTH } ] ,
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
            let modules: [&dyn modules::Module; 2] =
                [&texture_png::PngModule, &model_gltf::GltfModule];
            let mut registry: Registry = modules::assemble(&modules).unwrap();
            registry.take().unwrap()
        };
    }
    match IMPORTERS.with(|importers| model_gltf::import(file, importers)) {
        Ok(model) => {
            check(&model);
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

/// What renderers and everything else rely on.
fn check(model: &Model) {
    let triangles: usize = model.meshes.iter().map(|m| m.triangles.len()).sum();
    assert!((1..=50_000).contains(&triangles));
    for texture in &model.textures {
        assert!(texture.width <= 2048 && texture.height <= 2048);
    }
    for mesh in &model.meshes {
        assert!((mesh.texture as usize) < model.textures.len());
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
}

pub const GLTF: Target = Target {
    name: "gltf",
    readers: &["model_gltf::import", "model_gltf::file::File::read"],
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
        "\"targets\"",
        "\"sparse\"",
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
        vec![model.encode()]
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
