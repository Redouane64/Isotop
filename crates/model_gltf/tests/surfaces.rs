// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Colors of points, pictures of glow, and which triangles show their backs.

use assets::{Importers, LookValues, Mistake, Model};
use serde_json::{Value, json};

const F32: u32 = 5126;
const U8: u32 = 5121;
const U16: u32 = 5123;

/// A file that is put together from parts.
struct Scene {
    description: Value,
    data: Vec<u8>,
}

impl Scene {
    fn new() -> Self {
        let description = json!({
            "scenes": [{ "nodes": [0] }],
            "nodes": [{ "mesh": 0 }],
            "meshes": [{ "primitives": [] }],
            "materials": [{}, {}],
            "accessors": [],
            "bufferViews": [],
        });
        let data = Vec::new();
        Self { description, data }
    }

    fn push(&mut self, list: &str, value: Value) -> usize {
        let list = self.description[list].as_array_mut().unwrap();
        list.push(value);
        list.len() - 1
    }

    fn view(&mut self, bytes: &[u8]) -> usize {
        let start = self.data.len();
        self.data.extend(bytes);
        self.data.resize(self.data.len().next_multiple_of(4), 0);
        let view = json!({ "buffer": 0, "byteOffset": start, "byteLength": bytes.len() });
        self.push("bufferViews", view)
    }

    fn list(&mut self, shape: &str, component: u32, count: usize, bytes: &[u8]) -> usize {
        let view = self.view(bytes);
        let list = json!({
            "bufferView": view, "componentType": component, "count": count, "type": shape,
            "normalized": component != F32,
        });
        self.push("accessors", list)
    }

    fn floats(&mut self, shape: &str, count: usize, numbers: &[f32]) -> usize {
        let bytes = numbers.iter().flat_map(|n| n.to_le_bytes());
        self.list(shape, F32, count, &bytes.collect::<Vec<_>>())
    }

    /// Without normals, and with three corners for each triangle.
    fn part(&mut self, material: usize, triangles: &[[[f32; 3]; 3]]) -> &mut Value {
        let places = triangles.as_flattened();
        let position = self.floats("VEC3", places.len(), places.as_flattened());
        let parts = self.description["meshes"][0]["primitives"].as_array_mut();
        let parts = parts.unwrap();
        parts.push(json!({ "attributes": { "POSITION": position }, "material": material }));
        parts.last_mut().unwrap()
    }

    /// The same picture is at 0 and 1.
    fn add_pictures(&mut self) {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, 1, 1);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[200, 100, 50, 255]).unwrap();
        writer.finish().unwrap();
        let view = self.view(&file);
        let image = json!({ "bufferView": view, "mimeType": "image/png" });
        self.description["images"] = json!([image, image]);
        self.description["textures"] = json!([{ "source": 0 }, { "source": 1 }]);
    }

    fn import(&self) -> Result<Model, Mistake> {
        let mut description = self.description.clone();
        description["buffers"] = json!([{ "byteLength": self.data.len() }]);
        let description = description.to_string();
        let length = |n: usize| (n as u32).to_le_bytes();
        import(
            &[
                b"glTF\x02\0\0\0",
                &length(28 + description.len() + self.data.len())[..],
                &length(description.len()),
                b"JSON",
                description.as_bytes(),
                &length(self.data.len()),
                b"BIN\0",
                &self.data,
            ]
            .concat(),
        )
    }
}

fn import(file: &[u8]) -> Result<Model, Mistake> {
    let mut modules = modules::assemble(&[&texture_png::PngModule]).unwrap();
    let importers: Importers = modules.take().unwrap();
    model_gltf::import(file, &importers)
}

#[track_caller]
fn assert_kept(model: &Model) {
    let again = import(&model_gltf::write(model, None)).unwrap();
    assert_eq!(&again, model);
}

const TRIANGLE: [[f32; 3]; 3] = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];

/// A triangle whose points have these colors, in a material where their alpha counts.
fn colored(shape: &str, component: u32, bytes: &[u8]) -> Scene {
    let mut scene = Scene::new();
    scene.part(0, &[TRIANGLE]);
    scene.description["materials"][0]["alphaMode"] = "BLEND".into();
    let colors = scene.list(shape, component, 3, bytes);
    scene.description["meshes"][0]["primitives"][0]["attributes"]["COLOR_0"] = colors.into();
    scene
}

fn floats(numbers: &[f32]) -> Vec<u8> {
    numbers.iter().flat_map(|n| n.to_le_bytes()).collect()
}

#[test]
fn points_have_colors_of_every_kind() {
    let half = (0.5f32.powf(1.0 / 2.2) * 255.0).round() as u8;
    let numbers = [1.0, 0.5, 0.0, 0.5, 0.0, 0.0, 0.0, 1.0, 9.0, -1.0, 1.0, 1.0];
    let bytes = [255, 128, 0, 128, 0, 0, 0, 255, 255, 0, 255, 255];
    let words = bytes.map(|n: u8| u16::from(n) * 257);
    let words = words.map(u16::to_le_bytes);
    let three = |with_four: &[u8], size: usize| -> Vec<u8> {
        let colors = with_four.chunks(size * 4);
        colors.flat_map(|c| &c[..size * 3]).copied().collect()
    };
    for (component, size, with_four) in [
        (F32, 4, floats(&numbers)),
        (U16, 2, words.as_flattened().to_vec()),
        (U8, 1, bytes.to_vec()),
    ] {
        let mut expected = [[255, half, 0, 128], [0, 0, 0, 255], [255, 0, 255, 255]];
        let model = colored("VEC4", component, &with_four).import().unwrap();
        assert_eq!(model.meshes[0].colors, expected, "{component}");
        assert_kept(&model);
        expected[0][3] = 255;
        let scene = if size == 4 {
            colored("VEC3", component, &three(&with_four, size))
        } else {
            // Each color starts at a multiple of four bytes.
            let mut scene = colored("VEC3", component, &with_four);
            let view = scene.description["bufferViews"].as_array_mut().unwrap();
            view.last_mut().unwrap()["byteStride"] = json!(size * 4);
            scene
        };
        let model = scene.import().unwrap();
        assert_eq!(model.meshes[0].colors, expected, "{component}");
    }
}

#[test]
fn white_points_take_no_memory() {
    let model = colored("VEC4", U8, &[255; 12]).import().unwrap();
    assert!(model.meshes[0].colors.is_empty());
}

#[test]
fn parts_without_colors_are_white_beside_others() {
    let black = [0, 0, 0, 255];
    for colored_part in [0, 1, 2] {
        let mut scene = Scene::new();
        for _ in 0..3 {
            scene.part(0, &[TRIANGLE]);
        }
        let colors = scene.list("VEC4", U8, 3, &black.repeat(3));
        let parts = &mut scene.description["meshes"][0]["primitives"];
        parts[colored_part]["attributes"]["COLOR_0"] = colors.into();
        let model = scene.import().unwrap();
        let mut expected = [[255; 4]; 9];
        expected[colored_part * 3..][..3].fill(black);
        assert_eq!(model.meshes[0].colors, expected);
        assert_kept(&model);
    }
}

/// With normals, triangles share points. Without, they don't, and neither their colors.
#[test]
fn colors_stay_with_their_points() {
    let colors = [[9, 0, 0, 255], [0, 9, 0, 255], [0, 0, 9, 255]];
    let mut scene = colored("VEC4", U16, &[0; 24]);
    let linear = colors.map(|color: [u8; 4]| color.map(|n| (f32::from(n) / 255.0).powf(2.2)));
    let linear = scene.floats("VEC4", 3, linear.as_flattened());
    let corners = scene.list("SCALAR", U8, 6, &[0, 1, 2, 2, 1, 0]);
    scene.description["accessors"][corners]["normalized"] = false.into();
    let normals = scene.floats("VEC3", 3, &[0.0, 0.0, 1.0].repeat(3));
    let part = &mut scene.description["meshes"][0]["primitives"][0];
    part["attributes"]["COLOR_0"] = linear.into();
    part["indices"] = corners.into();
    let [a, b, c] = colors;
    assert_eq!(scene.import().unwrap().meshes[0].colors, [a, b, c, c, b, a]);
    let part = &mut scene.description["meshes"][0]["primitives"][0];
    part["attributes"]["NORMAL"] = normals.into();
    assert_eq!(scene.import().unwrap().meshes[0].colors, colors);
}

#[test]
fn colors_can_say_only_what_is_different() {
    let mut scene = colored("VEC4", U8, &[255; 12]);
    let (index, value) = (scene.view(&[1]), scene.view(&[0, 0, 0, 255]));
    let colors = scene.description["accessors"].as_array_mut().unwrap();
    colors.last_mut().unwrap()["sparse"] = json!({
        "count": 1,
        "indices": { "bufferView": index, "componentType": U8 },
        "values": { "bufferView": value },
    });
    let expected = [[255; 4], [0, 0, 0, 255], [255; 4]];
    assert_eq!(scene.import().unwrap().meshes[0].colors, expected);
}

#[test]
fn opaque_parts_ignore_the_alpha_of_points() {
    let mut scene = colored("VEC4", U8, &[0; 12]);
    scene.description["materials"][0]["alphaMode"] = "OPAQUE".into();
    let model = scene.import().unwrap();
    assert_eq!(model.meshes[0].colors, [[0, 0, 0, 255]; 3]);
    // Also in glass, which is blended.
    scene.description["materials"][0]["extensions"] =
        json!({ "KHR_materials_transmission": { "transmissionFactor": 1 } });
    let model = scene.import().unwrap();
    assert_eq!(model.meshes[0].colors, [[0, 0, 0, 255]; 3]);
}

#[test]
fn broken_colors_are_refused_with_a_reason() {
    let refused = |scene: Scene, expected: &str| {
        let error = scene.import().unwrap_err();
        assert!(error.message.contains(expected), "{error}");
    };
    for number in [f32::NAN, f32::INFINITY] {
        let numbers = floats(&[number; 12]);
        refused(colored("VEC4", F32, &numbers), "not a number");
    }
    refused(colored("VEC2", U8, &[0; 12]), "a type");
    refused(colored("VEC4", 5120, &[0; 12]), "a type");
    let mut whole = colored("VEC4", U8, &[0; 12]);
    whole.description["accessors"][1]["normalized"] = false.into();
    refused(whole, "a type");
    let mut few = colored("VEC4", U8, &[0; 12]);
    few.description["accessors"][1]["count"] = 2.into();
    refused(few, "does not exist");
}

#[test]
fn every_color_is_the_same_after_writing() {
    let mut model = colored("VEC4", U8, &[0; 12]).import().unwrap();
    let mesh = &mut model.meshes[0];
    mesh.points = mesh.points.repeat(86);
    mesh.triangles = (0..86).map(|i| [0, 1, 2].map(|n| i * 3 + n)).collect();
    mesh.colors = (0..=257).map(|n| [n as u8; 4]).collect();
    assert_kept(&model);
}

/// A triangle that glows, with its material changed.
fn glowing(change: impl FnOnce(&mut Value)) -> Scene {
    let mut scene = Scene::new();
    scene.add_pictures();
    scene.part(0, &[TRIANGLE]);
    for (set, numbers) in [[0.0, 0.25, 0.5, 0.0, 0.0, 0.5], [0.75; 6]]
        .iter()
        .enumerate()
    {
        let uvs = scene.floats("VEC2", 3, numbers);
        let part = &mut scene.description["meshes"][0]["primitives"][0];
        part["attributes"][format!("TEXCOORD_{set}")] = uvs.into();
    }
    let material = &mut scene.description["materials"][0];
    *material = json!({ "emissiveFactor": [1, 0.5, 0], "emissiveTexture": { "index": 0 } });
    change(material);
    scene
}

#[test]
fn a_picture_says_where_something_glows() {
    let model = glowing(|_| {}).import().unwrap();
    let mesh = &model.meshes[0];
    assert_eq!((mesh.texture, mesh.glow_texture), (0, Some(1)));
    assert_eq!(mesh.look.glow, [1.0, 0.5, 0.0]);
    assert_eq!(model.textures[0].rgba, [255; 4]);
    assert_eq!(model.textures[1].rgba, [200, 100, 50, 255]);
    assert_eq!(mesh.points[1].uv, [0.5, 0.0]);
    assert_kept(&model);
}

#[test]
fn color_and_glow_share_a_picture() {
    let colors = |factor: f32, index: usize| {
        let base = json!({
            "baseColorFactor": [factor, 1, 1, 1], "baseColorTexture": { "index": index },
        });
        glowing(|material| material["pbrMetallicRoughness"] = base)
    };
    let model = colors(1.0, 0).import().unwrap();
    assert_eq!(model.meshes[0].glow_texture, Some(0));
    assert_eq!(model.textures.len(), 1);
    assert_kept(&model);
    // Another color or picture needs one of its own.
    for scene in [colors(0.5, 0), colors(1.0, 1)] {
        let mut scene = scene;
        scene.part(1, &[TRIANGLE]);
        scene.description["materials"][1] = scene.description["materials"][0].clone();
        let model = scene.import().unwrap();
        let used = model.meshes.iter().map(|m| (m.texture, m.glow_texture));
        assert_eq!(used.collect::<Vec<_>>(), [(0, Some(1)); 2]);
        assert_eq!(model.textures.len(), 2);
        assert_kept(&model);
    }
}

#[test]
fn a_picture_of_glow_alone_can_be_anywhere() {
    let uv = |info: Value| {
        let scene = glowing(|material| material["emissiveTexture"] = info);
        let model = scene.import().unwrap();
        assert_eq!(model.meshes[0].glow_texture, Some(1));
        model.meshes[0].points[1].uv
    };
    assert_eq!(uv(json!({ "index": 0, "texCoord": 1 })), [0.75; 2]);
    let moved = json!({ "KHR_texture_transform": { "scale": [2, 2], "offset": [1, 0] } });
    assert_eq!(uv(json!({ "index": 0, "extensions": moved })), [2.0, 0.0]);
}

#[test]
fn a_picture_of_glow_elsewhere_than_the_color_is_left_out() {
    let moved = |by: f32| json!({ "KHR_texture_transform": { "offset": [by, 0] } });
    for (glow, fits) in [
        (json!({ "index": 0 }), true),
        (json!({ "index": 0, "extensions": moved(0.0) }), true),
        (json!({ "index": 0, "extensions": moved(0.5) }), false),
        (json!({ "index": 0, "texCoord": 1 }), false),
    ] {
        let mut scene = glowing(|material| {
            material["emissiveTexture"] = glow;
            material["pbrMetallicRoughness"] = json!({ "baseColorTexture": { "index": 1 } });
        });
        let model = scene.import().unwrap();
        let mesh = &model.meshes[0];
        assert_eq!(mesh.glow_texture.is_some(), fits);
        assert_eq!(mesh.look.glow != [0.0; 3], fits);
        assert_eq!(mesh.points[1].uv, [0.5, 0.0]);
        animate(&mut scene, [1.0; 6]);
        assert_eq!(scene.import().unwrap().skeleton.is_some(), fits);
    }
}

/// Changes the glow from one color to another.
fn animate(scene: &mut Scene, glows: [f32; 6]) {
    let times = scene.floats("SCALAR", 2, &[0.0, 1.0]);
    let glows = scene.floats("VEC3", 2, &glows);
    let pointer = json!({ "pointer": "/materials/0/emissiveFactor" });
    let extensions = json!({ "KHR_animation_pointer": pointer });
    scene.description["animations"] = json!([{
        "name": "blink",
        "channels": [{ "sampler": 0, "target": { "path": "pointer", "extensions": extensions } }],
        "samplers": [{ "input": times, "output": glows }],
    }]);
}

#[test]
fn a_picture_of_what_never_glows_is_left_out() {
    let mut scene = glowing(|material| material["emissiveFactor"] = json!([0, 0, 0]));
    let model = scene.import().unwrap();
    assert_eq!(model.meshes[0].glow_texture, None);
    assert_eq!(model.textures.len(), 1);

    animate(&mut scene, [0.0; 6]);
    assert_eq!(scene.import().unwrap().meshes[0].glow_texture, None);

    let glows = [0.0, 0.0, 0.0, 1.0, 0.5, 0.0];
    animate(&mut scene, glows);
    let model = scene.import().unwrap();
    assert_eq!(model.meshes[0].glow_texture, Some(1));
    let tracks = &model.skeleton.as_ref().unwrap().animations[0].looks;
    let expected = LookValues::Glow(glows.as_chunks().0.to_vec());
    assert_eq!(tracks[0].values, expected);
    assert_kept(&model);
}

/// Twelve triangles that face outwards, two for each side. The last two are the top.
fn cube() -> Vec<[[f32; 3]; 3]> {
    let mut triangles = Vec::new();
    for axis in 0..3 {
        for end in [0.0, 1.0] {
            let corner = |a: f32, b: f32| {
                let mut place = [end; 3];
                place[(axis + 1) % 3] = a;
                place[(axis + 2) % 3] = b;
                // Blender writes -0 for some.
                place.map(|n| if n == 0.0 && a == b { -0.0 } else { n })
            };
            let [a, b, c, d] = [
                corner(0.0, 0.0),
                corner(1.0, 0.0),
                corner(1.0, 1.0),
                corner(0.0, 1.0),
            ];
            triangles.extend(match end {
                0.0 => [[a, c, b], [a, d, c]],
                _ => [[a, b, c], [a, c, d]],
            });
        }
    }
    triangles
}

/// Whether the backs of each material show, if the file asks for both sides of all.
#[track_caller]
fn backs(parts: &[(&[[[f32; 3]; 3]], &str)]) -> Vec<bool> {
    let mut scene = Scene::new();
    for (material, (triangles, mode)) in parts.iter().enumerate() {
        scene.part(material, triangles);
        scene.description["materials"][material] =
            json!({ "doubleSided": true, "alphaMode": mode });
    }
    let model = scene.import().unwrap();
    assert_kept(&model);
    for material in 0..parts.len() {
        scene.description["materials"][material]["doubleSided"] = false.into();
    }
    let one_sided = scene.import().unwrap();
    assert!(one_sided.meshes.iter().all(|mesh| !mesh.both_sides));
    model.meshes.iter().map(|mesh| mesh.both_sides).collect()
}

fn turned(triangles: &[[[f32; 3]; 3]]) -> Vec<[[f32; 3]; 3]> {
    triangles.iter().map(|[a, b, c]| [*a, *c, *b]).collect()
}

#[test]
fn backs_show_only_where_people_could_see_them() {
    let cube = cube();
    let plane = [TRIANGLE.map(|place| place.map(|n| n + 5.0))];
    assert_eq!(backs(&[(&plane, "OPAQUE")]), [true]);
    assert_eq!(backs(&[(&cube, "OPAQUE")]), [false]);
    assert_eq!(backs(&[(&cube, "BLEND")]), [false]);
    assert_eq!(backs(&[(&plane, "BLEND")]), [true]);
    // Without its top, one can look inside.
    assert_eq!(backs(&[(&cube[..10], "OPAQUE")]), [true]);
    assert_eq!(backs(&[(&turned(&cube), "OPAQUE")]), [true]);
    // One sees the other side through the holes of its picture.
    assert_eq!(backs(&[(&cube, "MASK")]), [true]);
    // Something else that is open beside it changes nothing, except in the same mesh.
    assert_eq!(
        backs(&[(&cube, "OPAQUE"), (&plane, "OPAQUE")]),
        [false, true]
    );
    assert_eq!(backs(&[(&[&cube[..], &plane].concat(), "OPAQUE")]), [true]);
}

/// Such as paper with another picture on its back. The two would flicker.
#[test]
fn sheets_with_triangles_for_both_sides_need_no_backs() {
    let corner = |x: f32, y: f32| [x, y, x * 0.3 + y * 0.7];
    let [a, b, c, d] = [
        corner(0.1, 0.2),
        corner(1.3, 0.1),
        corner(1.1, 1.7),
        corner(0.3, 1.9),
    ];
    let front = [[a, b, c], [a, c, d]];
    let back = turned(&front);
    // Divided along the other diagonal.
    let other_back = turned(&[[a, b, d], [b, c, d]]);
    for mode in ["OPAQUE", "MASK", "BLEND"] {
        assert_eq!(backs(&[(&front, mode), (&back, mode)]), [false; 2]);
        assert_eq!(backs(&[(&[&front[..], &back].concat(), mode)]), [false]);
    }
    assert_eq!(
        backs(&[(&front, "OPAQUE"), (&other_back, "OPAQUE")]),
        [false; 2]
    );
    // One that faces the same way is no back.
    assert_eq!(backs(&[(&front, "OPAQUE"), (&front, "OPAQUE")]), [true; 2]);
}

#[test]
fn two_materials_can_close_a_surface_together() {
    let cube = cube();
    let (sides, top) = cube.split_at(10);
    assert_eq!(backs(&[(sides, "OPAQUE"), (top, "OPAQUE")]), [false; 2]);
    assert_eq!(backs(&[(sides, "OPAQUE"), (top, "MASK")]), [false, true]);
}

/// A triangle without any width has no back either.
#[test]
fn lines_open_no_surface() {
    let line = [[5.0; 3], [6.0; 3], [6.0; 3]];
    let edge = [[0.0; 3], [1.0, 0.0, 0.0], [0.0; 3]];
    let triangles = [&[line], &cube()[..], &[edge]].concat();
    assert_eq!(backs(&[(&triangles, "OPAQUE")]), [false]);
}
