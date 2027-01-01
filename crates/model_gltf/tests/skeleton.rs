// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use assets::{Importers, Mistake, Model, Skeleton, Skin};
use glam::Vec3;
use serde_json::{Value, json};

fn import(file: &[u8]) -> Result<Model, Mistake> {
    model_gltf::import(file, &Importers::default())
}

/// Finds the point of Blender's model that each point of ours is, while nothing
/// moves, and then looks how far both are apart in every animation.
/// The scripts in `tests/data` made both files.
#[track_caller]
fn assert_as_in_blender(file: &[u8], expected: &str, frames: usize) -> Model {
    let model = import(file).unwrap();
    let skeleton = model.skeleton.as_ref().unwrap();
    let expected: Value = serde_json::from_str(expected).unwrap();
    let points = |value: &Value| -> Vec<Vec3> {
        let points: Vec<[f32; 3]> = serde_json::from_value(value.clone()).unwrap();
        points.into_iter().map(Vec3::from).collect()
    };
    let rest = points(&expected["rest"]);
    let still = skeleton.pose(None, 0.0);
    let meshes = model.meshes.iter();
    let own = meshes.flat_map(|mesh| mesh.shaped(still.shapes()));
    let same = own.map(|point| {
        let near = |at: &Vec3| at.distance(point.position.into()) < 2e-5;
        rest.iter()
            .position(near)
            .expect("a point is not at its place")
    });
    let same: Vec<usize> = same.collect();
    let mut compared = 0;
    let animations = expected["animations"].as_object().unwrap();
    assert_eq!(skeleton.animations.len(), animations.len());
    for (name, frames) in animations {
        let animation = skeleton.animations.iter().find(|a| a.name == *name);
        let animation = animation.unwrap();
        assert!((animation.seconds() - 1.0).abs() < 1e-5, "{name}");
        for (frame, at) in frames.as_object().unwrap() {
            let expected = points(at);
            let seconds = frame.parse::<f32>().unwrap() / 24.0;
            let pose = skeleton.pose(Some(animation), seconds);
            let bones = pose.matrices(skeleton);
            let meshes = model.meshes.iter();
            let bent = meshes.flat_map(|mesh| mesh.bent(&bones, pose.shapes()));
            for (point, &same) in bent.zip(&same) {
                let away = expected[same].distance(point.position.into());
                assert!(away < 1e-4, "{name} is {away} m off at {frame}");
            }
            let far = rest.iter().zip(&expected).map(|(a, b)| a.distance(*b));
            assert!(
                far.fold(0.0, f32::max) > 0.05 || frame == "0",
                "{name} {frame}"
            );
            compared += 1;
        }
    }
    assert_eq!(compared, frames);
    model
}

/// The test of the design: two bones that follow a control bone.
#[test]
fn a_leg_bends_as_in_blender() {
    let expected = include_str!("data/leg.json");
    let model = assert_as_in_blender(include_bytes!("data/leg.glb"), expected, 10);
    let bones = model.skeleton.unwrap().bones;
    let bones: Vec<_> = bones.iter().map(|b| (b.name.as_str(), b.parent)).collect();
    assert_eq!(bones, [("thigh", None), ("shin", Some(0))]);
}

/// With parts that hang on one bone or none, more than one bone for each point,
/// and a rig that is moved, turned and scaled.
#[test]
fn a_plant_bends_as_in_blender() {
    let file = include_bytes!("../../../test-files/models/plant.glb");
    let model = assert_as_in_blender(file, include_str!("data/plant.json"), 6);
    let skeleton = model.skeleton.as_ref().unwrap();
    let names: Vec<_> = skeleton.bones.iter().map(|b| b.name.as_str()).collect();
    let stem = ["stem.1", "stem.2", "stem.3", "stem.4", "(still)"];
    assert_eq!(names, stem);
    let used = |material: &str| {
        let mesh = model.meshes.iter().find(|mesh| mesh.material == material);
        let skins = mesh.unwrap().skins.iter();
        skins
            .map(|s| s.weights.iter().filter(|&&w| w > 0).count())
            .max()
    };
    assert_eq!(used("stem"), Some(4));
    assert_eq!(used("flower"), Some(1));
}

/// Shape keys of a face that also follows a bone, some of them in sparse lists, and
/// of an eye that is there twice, once in a mirror. `tests/data/face.py` made it.
#[test]
fn a_face_moves_as_in_blender() {
    let expected = include_str!("data/face.json");
    let model = assert_as_in_blender(include_bytes!("data/face.glb"), expected, 6);
    let skeleton = model.skeleton.as_ref().unwrap();
    let mut shapes: Vec<_> = skeleton.shapes.iter().map(|s| s.name.as_str()).collect();
    shapes.sort_unstable();
    assert_eq!(shapes, ["blink", "frown", "smile", "wide"]);
    // The animation doesn't change `wide`, which shows a little all the time.
    let wide = skeleton.shapes.iter().find(|s| s.name == "wide").unwrap();
    assert_eq!(wide.rest, 0.25);
    assert_eq!(skeleton.animations[0].shapes.len(), 3);
}

/// A file whose numbers are each in a view of their own.
#[derive(Default)]
struct Builder {
    data: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Builder {
    fn add(&mut self, shape: &str, kind: u32, count: usize, bytes: &[u8]) -> usize {
        let view = json!({ "buffer": 0, "byteOffset": self.data.len(), "byteLength": bytes.len() });
        self.views.push(view);
        self.data.extend(bytes);
        self.data.resize(self.data.len().next_multiple_of(4), 0);
        self.accessors.push(json!({
            "bufferView": self.views.len() - 1, "componentType": kind, "count": count, "type": shape,
        }));
        self.accessors.len() - 1
    }

    fn floats<const N: usize>(&mut self, shape: &str, numbers: &[[f32; N]]) -> usize {
        let bytes: Vec<u8> = numbers
            .iter()
            .flatten()
            .flat_map(|n| n.to_le_bytes())
            .collect();
        self.add(shape, 5126, numbers.len(), &bytes)
    }
}

const POSITIONS: usize = 0;
const JOINTS: usize = 1;
const WEIGHTS: usize = 2;
const TIMES: usize = 3;
const TURNS: usize = 4;
const MOVES: usize = 5;
const PARTS: [&str; 6] = ["VEC3", "VEC4", "VEC4", "SCALAR", "VEC4", "VEC3"];

/// A triangle on two bones, without a parent and 1 m above it. The second turns
/// and the first moves.
fn rigged(change: impl FnOnce(&mut Value, &mut Vec<Vec<u8>>)) -> Result<Model, Mistake> {
    let floats =
        |numbers: &[f32]| -> Vec<u8> { numbers.iter().flat_map(|n| n.to_le_bytes()).collect() };
    let mut parts = vec![
        floats(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 2.0, 0.0]),
        vec![0, 1, 1, 1, 0, 1, 1, 1, 1, 0, 0, 0],
        floats(&[1.0, 0.0, 0.0, 0.0, 0.5, 1.5, 0.0, 0.0, 0.2, 0.0, 0.0, 0.0]),
        floats(&[0.5, 1.5]),
        floats(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 2.0, 2.0]),
        floats(&[0.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
    ];
    let mut description = json!({
        "scenes": [{ "nodes": [0, 2] }],
        "nodes": [
            { "name": "low", "children": [1] },
            { "name": "high", "translation": [0, 1, 0] },
            { "mesh": 0, "skin": 0 },
        ],
        "meshes": [{ "primitives": [{
            "attributes": { "POSITION": POSITIONS, "JOINTS_0": JOINTS, "WEIGHTS_0": WEIGHTS },
        }] }],
        "skins": [{ "joints": [0, 1] }],
        "animations": [{
            "name": "walk",
            "channels": [
                { "sampler": 0, "target": { "node": 1, "path": "rotation" } },
                { "sampler": 1, "target": { "node": 0, "path": "translation" } },
            ],
            "samplers": [
                { "input": TIMES, "output": TURNS },
                { "input": TIMES, "output": MOVES, "interpolation": "STEP" },
            ],
        }],
        "buffers": [{}],
    });
    change(&mut description, &mut parts);
    let mut builder = Builder::default();
    for (i, bytes) in parts.iter().enumerate() {
        let (kind, size) = if i == JOINTS { (5121, 1) } else { (5126, 4) };
        let shape = PARTS[i];
        let numbers = match shape {
            "SCALAR" => 1,
            "VEC3" => 3,
            _ => 4,
        };
        builder.add(shape, kind, bytes.len() / (numbers * size), bytes);
    }
    // The second bone sees points 1 m lower.
    let mut matrices = [glam::Mat4::IDENTITY.to_cols_array(); 2];
    matrices[1][13] = -1.0;
    let matrices = builder.floats("MAT4", &matrices);
    if let Some(skin) = description.pointer_mut("/skins/0") {
        skin["inverseBindMatrices"] = json!(matrices);
    }
    description["accessors"] = builder.accessors.into();
    description["bufferViews"] = builder.views.into();
    import(&glb(&description, &builder.data))
}

fn glb(description: &Value, data: &[u8]) -> Vec<u8> {
    let description = description.to_string();
    let length = |n: usize| (n as u32).to_le_bytes();
    let whole = length(28 + description.len() + data.len());
    let (json, bin) = (length(description.len()), length(data.len()));
    [
        b"glTF\x02\0\0\0",
        &whole[..],
        &json,
        b"JSON",
        description.as_bytes(),
        &bin,
        b"BIN\0",
        data,
    ]
    .concat()
}

#[track_caller]
fn assert_corners(model: &Model, seconds: f32, expected: [[f32; 3]; 3]) {
    let skeleton = model.skeleton.as_ref().unwrap();
    let bones = skeleton.matrices(skeleton.animations.first(), seconds);
    let points = model.meshes[0].bent(&bones, &[]);
    for (point, expected) in points.iter().zip(expected) {
        let away = Vec3::from(point.position).distance(expected.into());
        assert!(away < 1e-4, "{points:?}");
    }
}

#[test]
fn weights_and_times_are_put_in_order() {
    let model = rigged(|_, _| {}).unwrap();
    let skin = |bones, weights| Skin { bones, weights };
    let quarter = Skin::WHOLE / 4;
    let expected = [
        skin([0; 4], [Skin::WHOLE, 0, 0, 0]),
        skin([1, 0, 0, 0], [Skin::WHOLE - quarter, quarter, 0, 0]),
        skin([1, 0, 0, 0], [Skin::WHOLE, 0, 0, 0]),
    ];
    assert_eq!(model.meshes[0].skins, expected);
    // It starts at once, although the first time in the file is later.
    let walk = &model.skeleton.as_ref().unwrap().animations[0];
    assert_eq!((walk.name.as_str(), walk.seconds()), ("walk", 1.0));
    let corners = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 2.0]];
    assert_corners(&model, 0.0, corners);
    // The second bone has turned by 90 degrees, around where it is at 1 m, and
    // then both are 1 m higher.
    let corners = [[0.0, 0.0, 1.0], [1.0, 0.0, 2.5], [-1.0, 0.0, 2.0]];
    assert_corners(&model, 1.0, corners);
}

#[test]
fn only_the_four_strongest_bones_are_kept() {
    let model = rigged(|description, parts| {
        let more = json!({
            "POSITION": POSITIONS,
            "JOINTS_0": JOINTS, "WEIGHTS_0": WEIGHTS, "JOINTS_1": JOINTS, "WEIGHTS_1": WEIGHTS,
        });
        description["meshes"][0]["primitives"][0]["attributes"] = more;
        let weights = [4.0f32, 1.0, 3.0, 2.0].map(f32::to_le_bytes);
        parts[WEIGHTS] = [weights; 3].concat().as_flattened().into();
    });
    let skins = &model.unwrap().meshes[0].skins;
    // 4, 4, 3 and 3 of 14.
    assert_eq!(skins[0].bones, [0, 0, 1, 1]);
    let expected = [18726, 18724, 14043, 14043];
    let off = |(a, b): (&u16, u16)| a.abs_diff(b) <= 3;
    assert!(skins[0].weights.iter().zip(expected).all(off), "{skins:?}");
}

/// The armature is an object around the bones, which the file does not count as
/// one of them.
#[test]
fn what_is_around_bones_moves_them_too() {
    let model = rigged(|description, _| {
        let nodes = description["nodes"].as_array_mut().unwrap();
        nodes.push(json!({ "children": [0], "translation": [5, 0, 0], "scale": [2, 2, 2] }));
        description["scenes"][0]["nodes"] = json!([3, 2]);
    });
    let corners = [[5.0, 0.0, 2.0], [7.0, 0.0, 5.0], [3.0, 0.0, 4.0]];
    assert_corners(&model.unwrap(), 1.0, corners);
}

/// An empty in Blender, here inside another one that hangs on a bone.
#[test]
fn empties_on_bones_become_attachment_points() {
    let build = |empties: Value| {
        rigged(|description, _| {
            let nodes = description["nodes"].as_array_mut().unwrap();
            nodes.extend(empties.as_array().unwrap().iter().cloned());
            nodes[1]["children"] = json!([3]);
        })
    };
    let holder = json!({ "name": "holder", "translation": [0, 1, 0], "children": [4] });
    let hand = json!({ "name": "hand", "translation": [0, 0.5, 0], "rotation": [1, 0, 0, 0] });
    let model = build(json!([holder, hand])).unwrap();
    let skeleton = model.skeleton.as_ref().unwrap();
    let found = skeleton.attachments.iter();
    let found: Vec<_> = found.map(|a| (a.name.as_str(), a.bone)).collect();
    assert_eq!(found, [("holder", 1), ("hand", 1)]);
    // 1.5 m along a bone that has turned by 90 degrees and is 2 m high.
    let written = model_gltf::write(&model, None);
    let mut modules = modules::assemble(&[&texture_png::PngModule]).unwrap();
    let again = model_gltf::import(&written, &modules.take().unwrap()).unwrap();
    for skeleton in [skeleton, again.skeleton.as_ref().unwrap()] {
        let pose = skeleton.pose(skeleton.animations.first(), 1.0);
        let place = pose.attachment(skeleton, "hand").unwrap();
        let at = place.w_axis.truncate();
        assert!(at.distance(Vec3::new(-1.5, 0.0, 2.0)) < 1e-5, "{at}");
    }
    let camera = json!([{ "name": "eye", "camera": 0 }]);
    let model = build(camera).unwrap();
    assert!(model.skeleton.unwrap().attachments.is_empty());

    let twice = json!([{ "name": "hand", "children": [4] }, { "name": "hand" }]);
    let flat = json!([{ "scale": [1, 0, 1] }]);
    for (empties, expected) in [(twice, "two attachment points"), (flat, "slanted")] {
        let error = build(empties).unwrap_err();
        assert!(error.message.contains(expected), "{error}");
    }
}

#[test]
fn broken_skeletons_are_refused_with_a_reason() {
    let part = "/meshes/0/primitives/0/attributes";
    let channel = "/animations/0/channels/0";
    let cases = [
        ("/skins/0/joints".into(), json!([]), "without bones"),
        (
            "/skins/0/joints".into(),
            json!([0; 129].as_slice()),
            "128 bones",
        ),
        ("/skins/0/joints".into(), json!([0]), "a bone that does not"),
        ("/skins/0/joints".into(), json!([0, 9]), "not in its scene"),
        ("/skins/0/joints".into(), json!([0, 0]), "different poses"),
        ("/scenes/0/nodes".into(), json!([2]), "not in its scene"),
        ("/nodes/1/name".into(), json!("low"), "two bones"),
        ("/nodes/0/scale".into(), json!([1e30, 1, 1]), "1000 metres"),
        (format!("{part}/JOINTS_0"), json!(WEIGHTS), "a type"),
        (format!("{part}/WEIGHTS_0"), json!(JOINTS), "a type"),
        (format!("{part}/WEIGHTS_0"), json!(POSITIONS), "a type"),
        (part.into(), json!({ "POSITION": 0 }), "follow no bone"),
        (
            part.into(),
            json!({ "POSITION": 0, "JOINTS_0": 1 }),
            "without weights",
        ),
        (format!("{channel}/target/node"), json!(9), "an object that"),
        (
            format!("{channel}/target/path"),
            json!("weights"),
            "shape keys that nothing",
        ),
        (
            format!("{channel}/target/path"),
            json!("pointer"),
            "unknown",
        ),
        (format!("{channel}/sampler"), json!(1), "a type"),
        (format!("{channel}/sampler"), json!(2), "does not exist"),
        (
            format!("{channel}/target"),
            json!({ "node": 0, "path": "translation" }),
            "a type",
        ),
        (
            format!("{channel}/target"),
            json!({ "path": "rotation" }),
            "not an object",
        ),
        (
            "/animations/0/samplers/0/interpolation".into(),
            json!("CUBICSPLINE"),
            "curves",
        ),
        (
            "/animations/0/samplers/0/interpolation".into(),
            json!("X"),
            "unknown",
        ),
        (
            "/animations/0/samplers/0/input".into(),
            json!(TURNS),
            "a type",
        ),
        ("/skins".into(), json!([]), "a skeleton that does not"),
    ];
    for (place, value, expected) in cases {
        let error = rigged(|description, _| {
            let (parent, name) = place.rsplit_once('/').unwrap();
            description.pointer_mut(parent).unwrap()[name] = value;
        });
        let error = error.map(|_| place.clone()).unwrap_err();
        assert!(error.message.contains(expected), "{place}: {error}");
    }
    let bytes = |number: f32| number.to_le_bytes();
    let numbers = [
        (WEIGHTS, 0, 0.0, "follows no bone"),
        (WEIGHTS, 1, -1.0, "a weight"),
        (WEIGHTS, 1, f32::NAN, "a weight"),
        (TIMES, 1, 0.5, "out of order"),
        (TIMES, 1, 1e9, "longer"),
        (TIMES, 0, f32::NAN, "longer"),
        (TURNS, 3, 0.0, "a rotation"),
        (TURNS, 3, f32::NAN, "a rotation"),
        (MOVES, 1, f32::INFINITY, "not allowed"),
    ];
    for (part, at, number, expected) in numbers {
        let error = rigged(|_, parts| {
            parts[part][at * 4..][..4].copy_from_slice(&bytes(number));
        });
        let error = error.unwrap_err();
        assert!(
            error.message.contains(expected),
            "{part} {at} {number}: {error}"
        );
    }
    let error = rigged(|_, parts| parts[TIMES].truncate(4)).unwrap_err();
    assert!(error.message.contains("a time for each"), "{error}");
}

/// Channels can all read the same numbers, so the file is small.
#[test]
fn a_small_file_can_not_fill_the_memory() {
    let count = 1000;
    let error = rigged(|description, parts| {
        parts[TIMES] = (0..count).flat_map(|i| (i as f32).to_le_bytes()).collect();
        parts[MOVES] = vec![0; count * 12];
        let channel = json!({ "sampler": 1, "target": { "node": 0, "path": "translation" } });
        description["animations"][0]["channels"] = vec![channel; 600].into();
    });
    let error = error.unwrap_err();
    assert!(
        error.message.contains(&Skeleton::MAX_KEYS.to_string()),
        "{error}"
    );
}

/// Triangles without a skin that hang on objects, some of which an animation moves.
/// The channels are of the animation `go`, with values at 0 and 1 seconds.
fn objects(nodes: Value, channels: &[(usize, &str, [[f32; 4]; 2])]) -> Result<Model, Mistake> {
    let mut builder = Builder::default();
    let corners = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let mut description = json!({
        "scenes": [{ "nodes": [0] }],
        "nodes": nodes,
        "meshes": [{ "primitives": [{
            "attributes": { "POSITION": builder.floats("VEC3", &corners) },
        }] }],
        "buffers": [{}],
    });
    let times = builder.floats("SCALAR", &[[0.0], [1.0]]);
    let (mut all, mut samplers) = (Vec::new(), Vec::new());
    for (node, path, values) in channels {
        let output = match *path {
            "rotation" => builder.floats("VEC4", values),
            _ => builder.floats("VEC3", &values.map(|[x, y, z, _]| [x, y, z])),
        };
        all.push(json!({ "sampler": samplers.len(), "target": { "node": node, "path": path } }));
        samplers.push(json!({ "input": times, "output": output }));
    }
    description["animations"] = json!([{ "name": "go", "channels": all, "samplers": samplers }]);
    description["accessors"] = builder.accessors.into();
    description["bufferViews"] = builder.views.into();
    import(&glb(&description, &builder.data))
}

fn bone_names(model: &Model) -> Vec<&str> {
    let bones = model.skeleton.iter().flat_map(|skeleton| &skeleton.bones);
    bones.map(|bone| bone.name.as_str()).collect()
}

/// A quarter turn around the Z axis of glTF.
const QUARTER: [[f32; 4]; 2] = [[0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]];

/// A pole that stands still, and a stretched blade with a smaller one on it.
#[test]
fn objects_move_without_bones_and_carry_others() {
    let nodes = json!([
        { "name": "pole", "mesh": 0, "children": [1] },
        { "name": "blade", "mesh": 0, "children": [2], "translation": [0, 2, 0], "scale": [3, 1, 0.5] },
        { "name": "tip", "mesh": 0, "translation": [1, 0, 0] },
    ]);
    let model = objects(nodes, &[(1, "rotation", QUARTER)]).unwrap();
    assert_eq!(bone_names(&model), ["blade", "(still)"]);
    let written = model_gltf::write(&model, None);
    let mut modules = modules::assemble(&[&texture_png::PngModule]).unwrap();
    let again = model_gltf::import(&written, &modules.take().unwrap()).unwrap();
    for model in [&model, &again] {
        let skeleton = model.skeleton.as_ref().unwrap();
        for (seconds, expected) in [
            (0.0, [[0.0, 2.0], [3.0, 2.0], [0.0, 3.0]]),
            (1.0, [[0.0, 2.0], [0.0, 5.0], [-1.0, 2.0]]),
        ] {
            let bones = skeleton.matrices(skeleton.animations.first(), seconds);
            let points = model.meshes[0].bent(&bones, &[]);
            // Y of glTF is Z here.
            let blade = |i: usize, [x, z]: [f32; 2]| {
                let close = |p: &assets::Point| {
                    Vec3::from(p.position).distance(Vec3::new(x, 0.0, z)) < 1e-5
                };
                assert!(points.iter().any(close), "{i} at {seconds}: {points:?}");
            };
            (0..3).for_each(|i| blade(i, expected[i]));
            blade(3, [1.0, 0.0]); // Of the pole.
            let tip = if seconds == 0.0 {
                [6.0, 2.0]
            } else {
                [0.0, 8.0]
            };
            blade(4, tip);
        }
    }
}

/// Together they are slanted while they turn, which takes two bones.
#[test]
fn objects_turn_inside_something_stretched_or_mirrored() {
    for (scale, top) in [([2.0, 1.0, 1.0], 2.0), ([-2.0, 1.0, 1.0], -2.0)] {
        let nodes = json!([
            { "name": "frame", "scale": scale, "children": [1] },
            { "name": "wheel", "mesh": 0 },
        ]);
        let model = objects(nodes, &[(1, "rotation", QUARTER)]).unwrap();
        assert_eq!(bone_names(&model), ["(around wheel)", "wheel"]);
        let skeleton = model.skeleton.as_ref().unwrap();
        let mesh = &model.meshes[0];
        for (seconds, expected) in [
            (0.0, [[0.0, 0.0], [top, 0.0], [0.0, 1.0]]),
            (1.0, [[0.0, 0.0], [0.0, 1.0], [-top, 0.0]]),
        ] {
            let bones = skeleton.matrices(skeleton.animations.first(), seconds);
            let points = mesh.bent(&bones, &[]);
            for [x, z] in expected {
                let close = |p: &assets::Point| {
                    Vec3::from(p.position).distance(Vec3::new(x, 0.0, z)) < 1e-5
                };
                assert!(points.iter().any(close), "{points:?}");
            }
            // The front stays in front, also in a mirror.
            let [a, b, c] = mesh.triangles[0].map(|i| Vec3::from(points[i as usize].position));
            let flat = (b - a).cross(c - a).normalize();
            assert!(flat.dot(points[0].normal.into()) > 0.999, "{points:?}");
        }
    }
    let slanted = json!([
        { "scale": [2, 1, 1], "children": [1] },
        { "rotation": [0, 0, 0.5, 1], "children": [2] },
        { "mesh": 0 },
    ]);
    let error = objects(slanted, &[(2, "rotation", QUARTER)]).unwrap_err();
    assert!(error.message.contains("slanted"), "{error}");
}

/// A bubble that has no size at first.
#[test]
fn objects_can_grow_from_nothing() {
    let nodes = json!([{ "name": "bubble", "mesh": 0, "scale": [0, 0, 0] }]);
    let sizes = [[0.0; 4], [2.0; 4]];
    let model = objects(nodes, &[(0, "scale", sizes)]).unwrap();
    let mut modules = modules::assemble(&[&texture_png::PngModule]).unwrap();
    let written = model_gltf::write(&model, None);
    let again = model_gltf::import(&written, &modules.take().unwrap()).unwrap();
    for model in [model, again] {
        assert_corners(&model, 0.0, [[0.0; 3]; 3]);
        assert_corners(&model, 1.0, [[0.0; 3], [2.0, 0.0, 0.0], [0.0, 0.0, 2.0]]);
        let rest = model.at_rest();
        assert!(rest.meshes[0].points.iter().all(|p| p.position == [0.0; 3]));
    }
}

/// An armature that is moved as a whole, with an empty on a bone that moves too.
/// The object around the armature has the name of one of its bones.
#[test]
fn objects_carry_armatures_and_hang_on_bones() {
    let model = rigged(|description, _| {
        let nodes = description["nodes"].as_array_mut().unwrap();
        nodes[1]["children"] = json!([4]);
        nodes.push(json!({ "name": "high", "children": [0] }));
        nodes.push(json!({ "name": "grip", "translation": [0, 1, 0] }));
        description["scenes"][0]["nodes"] = json!([3, 2]);
        let channels = [(1, 3), (1, 4)].map(
            |(sampler, node)| json!({ "sampler": sampler, "target": { "node": node, "path": "translation" } }),
        );
        let all = description["animations"][0]["channels"]
            .as_array_mut()
            .unwrap();
        all.extend(channels);
    });
    let model = model.unwrap();
    assert_eq!(bone_names(&model), ["high_2", "low", "high", "grip"]);
    // As without the object around it, and 1 m higher.
    let corners = [[0.0, 0.0, 2.0], [1.0, 0.0, 3.5], [-1.0, 0.0, 3.0]];
    assert_corners(&model, 1.0, corners);
    let skeleton = model.skeleton.as_ref().unwrap();
    let points: Vec<_> = skeleton
        .attachments
        .iter()
        .map(|a| a.name.as_str())
        .collect();
    assert_eq!(points, ["grip"]);
    let pose = skeleton.pose(skeleton.animations.first(), 1.0);
    let grip = pose.attachment(skeleton, "grip").unwrap().w_axis;
    let expected = Vec3::new(-1.0, 0.0, 3.0);
    assert!(grip.truncate().distance(expected) < 1e-5, "{grip}");
}

/// Nobody sees how a camera or an empty moves.
#[test]
fn motion_of_what_shows_nothing_is_left_out() {
    let nodes = json!([
        { "mesh": 0, "children": [1, 2, 3] },
        { "name": "eye", "camera": 0 },
        { "name": "target" },
        { "name": "lid", "mesh": 0 },
    ]);
    let all = [1, 2, 3].map(|node| (node, "rotation", QUARTER));
    let model = objects(nodes.clone(), &all).unwrap();
    assert_eq!(bone_names(&model), ["lid", "(still)"]);
    assert_eq!(model.skeleton.unwrap().animations[0].tracks.len(), 1);
    let error = objects(nodes, &all[..2]).unwrap_err();
    assert!(error.message.contains("nothing that"), "{error}");
}

#[test]
fn too_many_moving_objects_are_refused() {
    let build = |count: usize| {
        let mut nodes = vec![json!({ "children": (1..=count).collect::<Vec<_>>() })];
        nodes.extend((0..count).map(|_| json!({ "name": "part", "mesh": 0 })));
        let all: Vec<_> = (1..=count).map(|n| (n, "rotation", QUARTER)).collect();
        objects(nodes.into(), &all)
    };
    let model = build(Skeleton::MAX_BONES).unwrap();
    assert_eq!(bone_names(&model)[..2], ["part", "part_2"]);
    let error = build(Skeleton::MAX_BONES + 1).unwrap_err();
    assert!(error.message.contains("every object that moves"), "{error}");
    assert!(error.fix.unwrap().contains("join objects"));
}
