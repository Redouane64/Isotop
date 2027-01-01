// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use assets::{Importers, Mistake, Model, Transparency};
use modules::Module;
use serde_json::{Value, json};

fn glb(description: &Value, data: &[u8]) -> Vec<u8> {
    let description = description.to_string();
    let length = |n: usize| (n as u32).to_le_bytes();
    let mut file = b"glTF\x02\0\0\0".to_vec();
    file.extend(length(28 + description.len() + data.len()));
    file.extend(
        [
            &length(description.len()),
            &b"JSON"[..],
            description.as_bytes(),
        ]
        .concat(),
    );
    file.extend([&length(data.len()), &b"BIN\0"[..], data].concat());
    file
}

fn importers(modules: &[&'static dyn Module]) -> Importers {
    modules::assemble(modules).unwrap().take().unwrap()
}

fn import(file: &[u8]) -> Result<Model, Mistake> {
    model_gltf::import(file, &importers(&[&texture_png::PngModule]))
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, width, height);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header().unwrap();
    let pixels = vec![100; (width * height * 3) as usize];
    writer.write_image_data(&pixels).unwrap();
    writer.finish().unwrap();
    file
}

/// A triangle that faces the front of the model, in a corner of a square metre.
/// Then its normals, texture coordinates and corners, and a picture.
fn triangle(picture: &[u8]) -> (Value, Vec<u8>) {
    let numbers: [f32; 24] = [
        0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, // positions
        0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, // normals
        0.0, 1.0, 1.0, 1.0, 0.0, 0.0, // texture coordinates
    ];
    let mut data = numbers.map(f32::to_le_bytes).as_flattened().to_vec();
    data.extend([0, 1, 2, 0]);
    data.extend(picture);
    let description = json!({
        "asset": { "version": "2.0" },
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "mesh": 0 }],
        "meshes": [{ "primitives": [{
            "attributes": { "POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2 },
            "indices": 3,
            "material": 0,
        }] }],
        "materials": [{
            "name": "Red paint.001",
            "pbrMetallicRoughness": { "baseColorFactor": [1, 0, 0.5, 1] },
        }],
        "textures": [{ "source": 0 }],
        "images": [{ "bufferView": 1, "mimeType": "image/png" }],
        "accessors": [
            { "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" },
            { "bufferView": 0, "byteOffset": 36, "componentType": 5126, "count": 3, "type": "VEC3" },
            { "bufferView": 0, "byteOffset": 72, "componentType": 5126, "count": 3, "type": "VEC2" },
            { "bufferView": 0, "byteOffset": 96, "componentType": 5121, "count": 3, "type": "SCALAR" },
        ],
        "bufferViews": [
            { "buffer": 0, "byteLength": 100 },
            { "buffer": 0, "byteOffset": 100, "byteLength": picture.len() },
        ],
        "buffers": [{ "byteLength": data.len() }],
    });
    (description, data)
}

/// The triangle after a change to its description.
fn changed(pointer: &str, value: Value) -> Result<Model, Mistake> {
    let (mut description, data) = triangle(&png(2, 2));
    let (parent, name) = pointer.rsplit_once('/').unwrap();
    let parent = description.pointer_mut(parent).unwrap();
    match parent {
        Value::Array(list) => list[name.parse::<usize>().unwrap()] = value,
        parent => parent[name] = value,
    }
    import(&glb(&description, &data))
}

fn close(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5)
}

#[track_caller]
fn assert_corners(model: &Model, expected: [[f32; 3]; 3], normal: [f32; 3]) {
    let mesh = &model.meshes[0];
    let corners = mesh.triangles[0].map(|i| mesh.points[i as usize]);
    for (point, expected) in corners.iter().zip(expected) {
        assert!(close(point.position, expected), "{corners:?}");
        assert!(close(point.normal, normal), "{corners:?}");
    }
}

#[test]
fn axes_are_those_of_blender() {
    let (description, data) = triangle(&[]);
    let model = import(&glb(&description, &data)).unwrap();
    // Up in glTF is +Y, and its front +Z is Blender's -Y.
    let corners = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
    assert_corners(&model, corners, [0.0, -1.0, 0.0]);
    let mesh = &model.meshes[0];
    assert_eq!(mesh.points[0].uv, [0.0, 1.0]);
    assert_eq!(mesh.material, "Red_paint_001");
    assert_eq!(mesh.transparency, Transparency::None);
    assert_eq!(model.textures[0].rgba, [255, 0, 186, 255]);
}

#[test]
fn objects_are_where_their_parents_put_them() {
    let (mut description, data) = triangle(&[]);
    // A quarter turn around the vertical axis, and a child 2 m above that is
    // twice as wide.
    let half = std::f32::consts::FRAC_1_SQRT_2;
    description["nodes"] = json!([
        { "children": [1], "translation": [10, 0, 0], "rotation": [0, half, 0, half] },
        { "mesh": 0, "translation": [0, 2, 0], "scale": [2, 1, 1] },
        { "mesh": 0 },
    ]);
    let model = import(&glb(&description, &data)).unwrap();
    let corners = [[10.0, 0.0, 2.0], [10.0, 2.0, 2.0], [10.0, 0.0, 3.0]];
    assert_corners(&model, corners, [1.0, 0.0, 0.0]);
    // The last object is not in the scene.
    assert_eq!(model.meshes[0].triangles.len(), 1);
}

#[test]
fn a_mirrored_object_keeps_its_front_outside() {
    let model = changed("/nodes/0/scale", json!([-1, 1, 1])).unwrap();
    let corners = [[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0]];
    assert_corners(&model, corners, [0.0, -1.0, 0.0]);
}

#[test]
fn normals_stay_upright_on_a_stretched_surface() {
    // A slope of 45 degrees that is then twice as high.
    let (mut description, mut data) = triangle(&[]);
    let slope: [f32; 18] = [
        0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, -1.0, // positions
        -1.0, 1.0, 0.0, -1.0, 1.0, 0.0, -1.0, 1.0, 0.0,
    ];
    data[..72].copy_from_slice(slope.map(f32::to_le_bytes).as_flattened());
    description["nodes"][0]["scale"] = json!([1, 2, 1]);
    let model = import(&glb(&description, &data)).unwrap();
    let normal = [-2.0, 0.0, 1.0].map(|n: f32| n / 5f32.sqrt());
    let corners = [[0.0, 0.0, 0.0], [1.0, 0.0, 2.0], [0.0, 1.0, 0.0]];
    assert_corners(&model, corners, normal);
    // Without normals, the triangle's own are the same.
    let primitive = &mut description["meshes"][0]["primitives"][0];
    primitive["attributes"] = json!({ "POSITION": 0 });
    let model = import(&glb(&description, &data)).unwrap();
    assert_corners(&model, corners, normal);
}

#[test]
fn colors_change_the_picture_of_a_material() {
    let material = json!({
        "alphaMode": "MASK",
        "pbrMetallicRoughness": {
            "baseColorFactor": [1, 0, 0.5, 1],
            "baseColorTexture": { "index": 0 },
        },
    });
    let model = changed("/materials/0", material).unwrap();
    assert_eq!(model.meshes[0].material, "unnamed");
    assert_eq!(model.meshes[0].transparency, Transparency::CutOut);
    let texture = &model.textures[0];
    assert_eq!((texture.width, texture.height), (2, 2));
    assert_eq!(texture.rgba[..4], [100, 0, 73, 255]);
    assert_eq!(texture.rgba[16..], [100, 0, 73, 255]);
}

/// Blender writes this for a Mapping node, also for pictures that are ignored.
#[test]
fn a_material_can_move_its_picture() {
    let (mut description, data) = triangle(&png(2, 2));
    description["extensionsRequired"] = json!(["KHR_texture_transform"]);
    assert!(import(&glb(&description, &data)).is_ok());
    description["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"] = json!({
        "index": 0,
        "texCoord": 7,
        "extensions": { "KHR_texture_transform": {
            "offset": [0.5, 0],
            "rotation": std::f32::consts::FRAC_PI_2,
            "scale": [4, 2],
            "texCoord": 0,
        } },
    });
    let model = import(&glb(&description, &data)).unwrap();
    // First larger, then a quarter turn, then to the right.
    let expected = [[2.5, 0.0], [2.5, -4.0], [0.5, 0.0]];
    for (point, expected) in model.meshes[0].points.iter().zip(expected) {
        let [u, v] = [0, 1].map(|i| (point.uv[i] - expected[i]).abs());
        assert!(u < 1e-5 && v < 1e-5, "{point:?}");
    }
}

#[test]
fn whole_numbers_can_be_places_and_normals() {
    let (mut description, mut data) = triangle(&[]);
    // Each place has two bytes more, as the numbers must start at a multiple of four.
    let places: [[i16; 4]; 3] = [[0, 0, 0, 0], [-300, 0, 0, 0], [0, i16::MAX, 0, 0]];
    let places = places.map(|place| place.map(i16::to_le_bytes).as_flattened().to_vec());
    data[..24].copy_from_slice(&places.concat());
    data[36..48].copy_from_slice(&[0, 0, 127, 0, 0, 0, 127, 0, 0, 0, 127, 0]);
    description["extensionsRequired"] = json!(["KHR_mesh_quantization"]);
    let views = description["bufferViews"].as_array_mut().unwrap();
    views.push(json!({ "buffer": 0, "byteLength": 24, "byteStride": 8 }));
    views.push(json!({ "buffer": 0, "byteOffset": 36, "byteLength": 12, "byteStride": 4 }));
    description["accessors"][0] =
        json!({ "bufferView": 2, "componentType": 5122, "count": 3, "type": "VEC3" });
    description["accessors"][1] = json!({
        "bufferView": 3, "componentType": 5120, "normalized": true, "count": 3, "type": "VEC3",
    });
    let normal = [0.0, -1.0, 0.0];
    // They are metres, unless they stand for shares of the largest number.
    let top = f32::from(i16::MAX);
    description["nodes"][0]["scale"] = json!([0.01, 1.0 / top, 1]);
    let model = import(&glb(&description, &data)).unwrap();
    let corners = [[0.0; 3], [-3.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
    assert_corners(&model, corners, normal);
    description["accessors"][0]["normalized"] = json!(true);
    description["nodes"][0]["scale"] = json!([1, 2, 1]);
    let model = import(&glb(&description, &data)).unwrap();
    let corners = [[0.0; 3], [-300.0 / top, 0.0, 0.0], [0.0, 0.0, 2.0]];
    assert_corners(&model, corners, normal);
}

/// Some numbers can replace others, or those that are not in the file at all.
#[test]
fn a_list_can_say_only_what_is_different() {
    let (mut description, mut data) = triangle(&[]);
    data.extend([1, 2, 0, 0]);
    data.extend(
        [3.0f32, 0.0, 0.0, 0.0, 4.0, 0.0]
            .map(f32::to_le_bytes)
            .as_flattened(),
    );
    description["bufferViews"][1] = json!({ "buffer": 0, "byteOffset": 100, "byteLength": 28 });
    description["buffers"][0]["byteLength"] = json!(data.len());
    description["accessors"][0]["sparse"] = json!({
        "count": 2,
        "indices": { "bufferView": 1, "componentType": 5121 },
        "values": { "bufferView": 1, "byteOffset": 4 },
    });
    let corners = [[0.0; 3], [3.0, 0.0, 0.0], [0.0, 0.0, 4.0]];
    let model = import(&glb(&description, &data)).unwrap();
    assert_corners(&model, corners, [0.0, -1.0, 0.0]);
    let mut wrong = data.clone();
    for order in [[2, 1], [1, 9]] {
        wrong[100..102].copy_from_slice(&order);
        let error = import(&glb(&description, &wrong)).unwrap_err();
        assert!(error.message.contains("out of order"), "{error}");
    }
    let accessor = description["accessors"][0].as_object_mut().unwrap();
    accessor.remove("bufferView");
    let model = import(&glb(&description, &data)).unwrap();
    assert_corners(&model, corners, [0.0, -1.0, 0.0]);
    // Without any place in the file, there can't be four billion of them.
    description["accessors"][0]["count"] = json!(u32::MAX);
    let part = description["meshes"][0]["primitives"][0].as_object_mut();
    part.unwrap().remove("indices");
    assert!(import(&glb(&description, &data)).is_err());
}

#[test]
fn strips_and_fans_become_triangles() {
    let (mut description, _) = triangle(&[]);
    let corners = [[0, 0], [1, 0], [0, 1], [1, 1], [0, 2]];
    let read = |description: &mut Value, mode: u32, order: [usize; 5]| {
        let places = order.map(|i| [corners[i][0] as f32, corners[i][1] as f32, 0.0]);
        let data = places.map(|place| place.map(f32::to_le_bytes));
        let data = data.as_flattened().as_flattened();
        description["bufferViews"] = json!([{ "buffer": 0, "byteLength": 60 }]);
        description["buffers"][0]["byteLength"] = json!(60);
        description["accessors"][0]["count"] = json!(5);
        description["meshes"][0]["primitives"][0] =
            json!({ "attributes": { "POSITION": 0 }, "mode": mode });
        import(&glb(description, data)).unwrap()
    };
    // A ladder of corners, and a shape without dents around its first corner.
    for (mode, order) in [(5, [0, 1, 2, 3, 4]), (6, [0, 1, 3, 4, 2])] {
        let model = read(&mut description, mode, order);
        let mesh = &model.meshes[0];
        assert_eq!(mesh.triangles.len(), 3);
        for point in &mesh.points {
            assert!(close(point.normal, [0.0, -1.0, 0.0]), "{mode}: {point:?}");
        }
    }
}

#[test]
fn what_is_cut_out_begins_where_the_material_says() {
    let material = |alpha: f32, cutoff: f32| {
        let material = json!({
            "alphaMode": "MASK",
            "alphaCutoff": cutoff,
            "pbrMetallicRoughness": { "baseColorFactor": [1, 1, 1, alpha] },
        });
        let model = changed("/materials/0", material).unwrap();
        model.textures[0].rgba[3] >= 128
    };
    for (alpha, cutoff, shows) in [
        (0.3, 0.25, true),
        (0.2, 0.25, false),
        (0.7, 0.75, false),
        (0.8, 0.75, true),
        (0.0, 0.0, true),
        (1.0, 1.0, true),
        (1.0, 1.5, false),
        (0.4, 0.5, false),
    ] {
        assert_eq!(material(alpha, cutoff), shows, "{alpha} {cutoff}");
    }
}

#[test]
fn glass_is_see_through() {
    let glass = |material: Value| {
        let model = changed("/materials/0", material).unwrap();
        let color = <[u8; 4]>::try_from(&model.textures[0].rgba[..4]).unwrap();
        (model.meshes[0].transparency, color)
    };
    let light = json!({ "KHR_materials_transmission": { "transmissionFactor": 1 } });
    let (transparency, color) = glass(json!({ "extensions": light }));
    assert_eq!(transparency, Transparency::Blended);
    assert_eq!(color, [255, 255, 255, 64]);
    // Without transparency, the alpha means nothing.
    let clear = json!({ "baseColorFactor": [1, 1, 1, 0] });
    let (_, color) = glass(json!({ "pbrMetallicRoughness": clear, "extensions": light }));
    assert_eq!(color[3], 64);
    // Nothing goes through what is black.
    let black = json!({ "baseColorFactor": [0, 0, 0, 1] });
    let (_, color) = glass(json!({ "pbrMetallicRoughness": black, "extensions": light }));
    assert_eq!(color, [0, 0, 0, 255]);
    let red = json!({
        "KHR_materials_transmission": { "transmissionFactor": 1 },
        "KHR_materials_volume": { "attenuationColor": [1, 0, 0] },
    });
    assert_eq!(glass(json!({ "extensions": red })).1, [255, 0, 0, 64]);
    // Its author already said how much shows.
    let (_, color) = glass(json!({ "alphaMode": "BLEND", "extensions": light }));
    assert_eq!(color[3], 255);
}

#[test]
fn older_files_have_their_colors_elsewhere() {
    let (mut description, data) = triangle(&[]);
    description["extensionsRequired"] = json!(["KHR_materials_pbrSpecularGlossiness"]);
    let older = json!({ "diffuseFactor": [0, 1, 0, 1] });
    description["materials"][0] =
        json!({ "extensions": { "KHR_materials_pbrSpecularGlossiness": older } });
    let model = import(&glb(&description, &data)).unwrap();
    assert_eq!(model.textures[0].rgba, [0, 255, 0, 255]);
}

#[test]
fn hidden_objects_are_left_out_with_all_inside() {
    let (mut description, data) = triangle(&[]);
    let hidden = json!({ "KHR_node_visibility": { "visible": false } });
    description["scenes"][0]["nodes"] = json!([0, 1]);
    description["nodes"] = json!([
        { "mesh": 0 },
        { "mesh": 0, "children": [2], "extensions": hidden },
        { "mesh": 0 },
    ]);
    let model = import(&glb(&description, &data)).unwrap();
    assert_eq!(model.meshes[0].triangles.len(), 1);
    // Nobody misses the animation of their shape keys either.
    description["meshes"] = json!([description["meshes"][0], description["meshes"][0]]);
    description["meshes"][1]["primitives"][0]["targets"] = json!([{ "POSITION": 0 }]);
    description["nodes"][1]["mesh"] = json!(1);
    let accessors = description["accessors"].as_array_mut().unwrap();
    accessors.push(json!({
        "bufferView": 0, "componentType": 5126, "count": 1, "type": "SCALAR",
    }));
    description["animations"] = json!([{
        "samplers": [{ "input": 4, "output": 4 }],
        "channels": [{ "sampler": 0, "target": { "node": 1, "path": "weights" } }],
    }]);
    let error = import(&glb(&description, &data)).err();
    assert!(error.is_none(), "{error:?}");
}

#[test]
fn what_cannot_be_read_says_what_to_do() {
    for (extension, message, fix) in [
        ("KHR_draco_mesh_compression", "compressed", "compression"),
        ("EXT_meshopt_compression", "compressed", "compression"),
        ("EXT_texture_webp", "WebP", "PNG or JPEG"),
        ("KHR_texture_basisu", "KTX2", "PNG or JPEG"),
    ] {
        let error = changed("/extensionsRequired", json!([extension]));
        let error = error.err().unwrap_or_else(|| panic!("{extension}"));
        assert!(error.message.contains(message), "{error}");
        assert!(error.message.contains(extension), "{error}");
        assert!(error.fix.unwrap().contains(fix));
    }
    let copies = json!({ "EXT_mesh_gpu_instancing": {} });
    let error = changed("/nodes/0/extensions", copies).unwrap_err();
    assert!(error.message.contains("copies"), "{error}");
}

#[test]
fn broken_files_are_refused_with_a_reason() {
    let part = "/meshes/0/primitives/0";
    let at = |place: &str| format!("{part}/{place}");
    let cases = [
        (at("material"), json!(1), "a material that does not exist"),
        (at("indices"), json!(9), "an accessor that does not exist"),
        (at("indices"), json!(0), "a type that is not allowed"),
        (at("attributes"), json!({}), "without positions"),
        (at("mode"), json!(1), "only triangles"),
        (
            at("targets"),
            json!([{ "POSITION": 9 }]),
            "an accessor that does not exist",
        ),
        ("/nodes/0/mesh".into(), json!(1), "a mesh that does not"),
        ("/nodes/0/mesh".into(), json!(-1), "is damaged"),
        ("/nodes/0/skin".into(), json!(0), "a skeleton that does not"),
        ("/nodes/0/children".into(), json!([0]), "in two places"),
        ("/nodes/0/children".into(), json!([7]), "does not exist"),
        ("/nodes/0/scale".into(), json!([1e30, 1, 1]), "1000 metres"),
        ("/nodes/0/rotation".into(), json!([0, 0, 0, 0]), "rotation"),
        ("/scene".into(), json!(1), "a scene that does not exist"),
        ("/scenes/0/nodes".into(), json!([]), "no triangles"),
        ("/animations".into(), json!([{}]), "nothing that"),
        ("/extensionsRequired".into(), json!(["KHR_x"]), "KHR_x"),
        ("/accessors/3/count".into(), json!(6), "past its end"),
        ("/accessors/3/count".into(), json!(2), "three corners"),
        ("/accessors/3/count".into(), json!(0), "without triangles"),
        (
            "/accessors/3/count".into(),
            json!(4294967295u32),
            "past its end",
        ),
        (
            "/accessors/0/count".into(),
            json!(2),
            "a corner that does not",
        ),
        (
            "/accessors/0/byteOffset".into(),
            json!(4294967295u32),
            "past",
        ),
        (
            "/accessors/0/sparse".into(),
            json!({ "count": 1, "indices": { "bufferView": 0 }, "values": { "bufferView": 0 } }),
            "a type that is not allowed",
        ),
        ("/bufferViews/0/byteStride".into(), json!(4), "past its end"),
        (
            "/bufferViews/0/byteLength".into(),
            json!(999),
            "past its end",
        ),
        (
            "/buffers/0/uri".into(),
            json!("../a.bin"),
            "outside the file",
        ),
    ];
    for (place, value, expected) in cases {
        let error = changed(&place, value).unwrap_err();
        assert!(error.message.contains(expected), "{place}: {error}");
    }
    let (description, data) = triangle(&[]);
    let file = glb(&description, &data);
    for end in 0..file.len() {
        assert!(import(&file[..end]).is_err(), "{end}");
    }
    let long = json!({ "extras": " ".repeat(1 << 20) });
    let error = import(&glb(&long, &[])).unwrap_err();
    assert!(error.message.contains("description"), "{error}");
    let mut old = file;
    old[4] = 1;
    assert!(import(&old).unwrap_err().message.contains("glTF 1"));
    assert!(import(b"{}").unwrap_err().fix.unwrap().contains(".glb"));
}

#[test]
fn numbers_that_are_none_are_refused() {
    for at in [0, 36, 72] {
        let (description, mut data) = triangle(&[]);
        data[at..at + 4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(import(&glb(&description, &data)).is_err(), "{at}");
    }
}

/// The same mesh can be in a scene thousands of times, so the file is small.
#[test]
fn models_with_too_many_triangles_are_refused() {
    let (mut description, data) = triangle(&[]);
    let mut fill = |count: usize| {
        description["nodes"] = vec![json!({ "mesh": 0 }); count].into();
        description["scenes"][0]["nodes"] = (0..count).collect::<Vec<_>>().into();
        import(&glb(&description, &data))
    };
    assert_eq!(fill(50_000).unwrap().meshes[0].triangles.len(), 50_000);
    let error = fill(50_001).unwrap_err();
    assert!(error.message.contains("50001 triangles"), "{error}");
    assert!(error.fix.unwrap().contains("reduce-model"));
}

#[test]
fn pictures_are_read_within_limits() {
    let with = |picture: &[u8], image: Value, importers: &Importers| {
        let (mut description, data) = triangle(picture);
        description["images"][0] = image;
        let colors = json!({ "baseColorTexture": { "index": 0 } });
        description["materials"][0]["pbrMetallicRoughness"] = colors;
        model_gltf::import(&glb(&description, &data), importers)
    };
    let all = importers(&[&texture_png::PngModule]);
    let inside = |kind: &str| json!({ "bufferView": 1, "mimeType": kind });
    let model = with(&png(2048, 1), inside("image/png"), &all).unwrap();
    assert_eq!(model.textures[0].width, 2048);

    let refused = |picture: &[u8], image: Value, importers: &Importers, expected: &str| {
        let error = with(picture, image, importers).unwrap_err();
        assert!(error.message.contains(expected), "{error}");
    };
    let png_file = inside("image/png");
    refused(&png(2049, 1), png_file.clone(), &all, "2049 x 1");
    refused(&png(4097, 1), png_file.clone(), &all, "4097 x 1");
    refused(b"no picture", png_file.clone(), &all, "not a valid PNG");
    refused(&png(1, 1), inside("image/jpeg"), &all, ".jpg");
    refused(
        &png(1, 1),
        json!({ "uri": "../secret.png" }),
        &all,
        "outside",
    );
    refused(&png(1, 1), png_file, &Importers::default(), ".png");
}

/// Each of them asks for the same picture in another color.
#[test]
fn a_small_file_can_not_fill_the_memory() {
    let (mut description, data) = triangle(&png(2048, 2048));
    let materials = (0..4).map(|i| {
        json!({ "pbrMetallicRoughness": {
            "baseColorFactor": [i as f32 / 4.0, 0, 0, 1],
            "baseColorTexture": { "index": 0 },
        } })
    });
    description["materials"] = materials.collect();
    let part = description["meshes"][0]["primitives"][0].clone();
    let parts = (0..4).map(|i| {
        let mut part = part.clone();
        part["material"] = json!(i);
        part
    });
    description["meshes"][0]["primitives"] = parts.collect();
    let error = import(&glb(&description, &data)).unwrap_err();
    assert!(error.message.contains("pixels together"), "{error}");
}
