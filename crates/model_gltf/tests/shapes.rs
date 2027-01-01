// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use assets::{Event, Importers, Mistake, Model, ShapeTrack};
use glam::Vec3;
use model_gltf::{Mark, Weight};
use serde_json::{Value, json};

fn glb(description: &Value, data: &[u8]) -> Vec<u8> {
    let mut description = description.to_string();
    while !description.len().is_multiple_of(4) {
        description.push(' ');
    }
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

const POSITIONS: usize = 0;
const NORMALS: usize = 1;
/// Lifts the second and the third point by 1 and 2 m.
const LIFT: usize = 2;
/// The same in a sparse list.
const SPARSE: usize = 3;
const TIMES: usize = 4;
/// For two shapes at three times, or for one at six.
const WEIGHTS: usize = 5;
const SIX_TIMES: usize = 6;

/// A triangle on the ground of glTF, which looks up, with a shape.
fn description() -> (Value, Vec<u8>) {
    let numbers: [f32; 45] = [
        0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, // positions
        0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, // normals
        0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 2.0, 0.0, // how far a shape lifts them
        1.0, 2.0, 3.0, 4.0, 5.0, 6.0, // times
        0.0, 0.5, 1.0, 0.5, 0.0, 0.5, // weights
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
    ];
    let mut data = numbers.map(f32::to_le_bytes).as_flattened().to_vec();
    data.extend([1, 2, 0, 0]);
    let list = |start: usize, count: usize, shape: &str| {
        json!({ "bufferView": 0, "byteOffset": start * 4, "componentType": 5126, "count": count,
            "type": shape })
    };
    let description = json!({
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "mesh": 0 }],
        "meshes": [{ "primitives": [{
            "attributes": { "POSITION": POSITIONS, "NORMAL": NORMALS },
            "targets": [{ "POSITION": LIFT }],
        }] }],
        "accessors": [
            list(0, 3, "VEC3"),
            list(9, 3, "VEC3"),
            list(18, 3, "VEC3"),
            { "componentType": 5126, "count": 3, "type": "VEC3", "sparse": {
                "count": 2,
                "indices": { "bufferView": 1, "componentType": 5121 },
                "values": { "bufferView": 0, "byteOffset": 84 },
            } },
            list(27, 3, "SCALAR"),
            list(33, 6, "SCALAR"),
            list(27, 6, "SCALAR"),
        ],
        "bufferViews": [
            { "buffer": 0, "byteLength": 180 },
            { "buffer": 0, "byteOffset": 180, "byteLength": 4 },
        ],
        "buffers": [{ "byteLength": data.len() }],
    });
    (description, data)
}

fn import(file: &[u8]) -> Result<Model, Mistake> {
    let mut modules = modules::assemble(&[&texture_png::PngModule]).unwrap();
    let importers: Importers = modules.take().unwrap();
    model_gltf::import(file, &importers)
}

fn changed(change: impl FnOnce(&mut Value)) -> Result<Model, Mistake> {
    let (mut description, data) = description();
    change(&mut description);
    import(&glb(&description, &data))
}

/// An animation of the first object, by default over six times.
fn animation(node: usize, input: usize) -> Value {
    json!({
        "name": "wave",
        "channels": [{ "sampler": 0, "target": { "node": node, "path": "weights" } }],
        "samplers": [{ "input": input, "output": WEIGHTS }],
    })
}

/// Where the points of the first mesh are.
fn places(model: &Model, weights: &[f32]) -> Vec<Vec3> {
    let points = model.meshes[0].shaped(weights).into_iter();
    points.map(|point| point.position.into()).collect()
}

#[track_caller]
fn assert_places(model: &Model, weights: &[f32], expected: &[[f32; 3]]) {
    let places = places(model, weights);
    let expected = expected.iter().map(|&at| Vec3::from(at));
    let close = places.iter().zip(expected.clone());
    assert!(places.len() == expected.len(), "{places:?}");
    assert!(
        close.clone().all(|(a, b)| a.distance(b) < 1e-5),
        "{places:?}"
    );
}

/// The points at 1/2, seen from Blender, where +Y of glTF is up.
const HALF: [[f32; 3]; 3] = [[0.0, 0.0, 0.0], [0.0, -1.0, 0.5], [1.0, 0.0, 1.0]];

#[test]
fn shapes_are_read_with_the_axes_of_blender() {
    for target in [LIFT, SPARSE] {
        let target = json!([{ "POSITION": target }]);
        let model = changed(|d| d["meshes"][0]["primitives"][0]["targets"] = target).unwrap();
        assert_places(&model, &[0.5], &HALF);
        assert_eq!(model.meshes[0].shapes[0].len(), 2);
        let skeleton = model.skeleton.unwrap();
        assert_eq!(skeleton.bones[0].name, "(still)");
        assert_eq!(skeleton.shapes[0].name, "shape_0");
    }
}

#[test]
fn objects_turn_and_mirror_their_shapes_without_moving_them() {
    let model = changed(|d| {
        let half = std::f32::consts::FRAC_1_SQRT_2;
        d["nodes"][0] = json!({
            "mesh": 0, "translation": [5, 0, 0], "scale": [-1, 3, 1],
            "rotation": [0, half, 0, half],
        });
    });
    // Three times as high, and turned to the left after the mirror. That also
    // changes the order of the corners.
    let expected = [[5.0, 0.0, 0.0], [5.0, -1.0, 3.0], [6.0, 0.0, 1.5]];
    assert_places(&model.unwrap(), &[0.5], &expected);
}

/// The shape leans the triangle, and so its light.
#[test]
fn normals_follow_a_shape() {
    let flat = changed(|d| {
        let part = &mut d["meshes"][0]["primitives"][0];
        part["attributes"] = json!({ "POSITION": POSITIONS });
        part["targets"] = json!([{ "POSITION": LIFT }]);
    });
    let flat = flat.unwrap();
    let [a, b, c] = *places(&flat, &[1.0]).as_array().unwrap();
    let expected = (b - a).cross(c - a).normalize();
    let up = Vec3::Z;
    for (weight, expected) in [
        (0.0, up),
        (1.0, expected),
        (0.5, (up + expected).normalize()),
    ] {
        for point in flat.meshes[0].shaped(&[weight]) {
            assert!(expected.distance(point.normal.into()) < 1e-5, "{weight}");
        }
    }
    let model = changed(|d| {
        d["meshes"][0]["primitives"][0]["targets"] = json!([{ "POSITION": LIFT, "NORMAL": LIFT }]);
        d["nodes"][0]["scale"] = json!([1, 0.5, 1]);
    });
    // What makes the normal longer here doesn't turn it.
    let offsets = &model.unwrap().meshes[0].shapes[0];
    assert_eq!(offsets[1].normal, [0.0, 0.0, 2.0]);
}

#[test]
fn meshes_share_the_shapes_that_always_show_the_same() {
    let twice = |weights: Option<Value>, animations: Value| {
        let model = changed(|d| {
            d["scenes"][0]["nodes"] = json!([0, 1]);
            d["nodes"] = json!([{ "mesh": 0 }, { "mesh": 0 }]);
            if let Some(weights) = weights {
                d["nodes"][1]["weights"] = weights;
            }
            d["meshes"][0]["weights"] = json!([0.25]);
            d["meshes"][0]["extras"] = json!({ "targetNames": ["smile"] });
            d["animations"] = animations;
        });
        let skeleton = model.unwrap().skeleton.unwrap();
        let shapes = skeleton.shapes.iter();
        let mut shapes: Vec<_> = shapes.map(|s| (s.name.clone(), s.rest)).collect();
        shapes.sort_by(|a, b| a.0.cmp(&b.0));
        shapes
    };
    let smile = || ("smile".to_owned(), 0.25);
    assert_eq!(twice(None, json!([])), [smile()]);
    assert_eq!(twice(Some(json!([0.25])), json!([])), [smile()]);
    let other = twice(Some(json!([1])), json!([]));
    assert_eq!(other.len(), 2);
    assert_eq!(
        (other[0].0.as_str(), other[1].0.as_str()),
        ("smile", "smile_2")
    );
    // One of them moves by itself.
    let alone = twice(None, json!([animation(0, SIX_TIMES)]));
    assert_eq!(alone.len(), 2);
    let mut both = animation(0, SIX_TIMES);
    let other = animation(1, SIX_TIMES)["channels"][0].clone();
    both["channels"].as_array_mut().unwrap().push(other);
    assert_eq!(twice(None, json!([both])), [smile()]);
}

fn animated() -> Value {
    let mut wave = animation(0, TIMES);
    wave["extras"] = json!({ "isotope": {
        "repeats": true, "events": [{ "at": 0.5, "name": "pop" }],
    } });
    wave
}

fn two_shapes() -> Model {
    let model = changed(|d| {
        d["meshes"][0]["primitives"][0]["targets"] =
            json!([{ "POSITION": LIFT }, { "POSITION": POSITIONS, "NORMAL": LIFT }]);
        d["meshes"][0]["weights"] = json!([0, 0.5]);
        d["meshes"][0]["extras"] = json!({ "targetNames": ["up", "side"], "other": 1 });
        d["animations"] = json!([animated()]);
    });
    model.unwrap()
}

#[test]
fn animations_change_shapes_and_have_events() {
    let model = two_shapes();
    let skeleton = model.skeleton.as_ref().unwrap();
    let wave = &skeleton.animations[0];
    assert_eq!((wave.repeats, wave.seconds()), (true, 2.0));
    let event = Event {
        at: 0.5,
        name: "pop".into(),
    };
    assert_eq!(wave.events, [event]);
    // The other shape stays at rest, so that this leaves it to what plays below.
    let expected = ShapeTrack {
        shape: 0,
        step: false,
        times: vec![0.0, 1.0, 2.0],
        weights: vec![0.0, 1.0, 0.0],
    };
    assert_eq!(wave.shapes, [expected]);
    assert_eq!(skeleton.pose(Some(wave), 0.5).shapes(), [0.5, 0.5]);
    // Something of another program in the same place does no harm.
    for extras in [json!(3), json!({ "isotop": 1 }), json!([])] {
        let model = changed(|d| {
            d["animations"] = json!([animation(0, SIX_TIMES)]);
            d["animations"][0]["extras"] = extras;
        });
        assert!(!model.unwrap().skeleton.unwrap().animations[0].repeats);
    }
}

#[track_caller]
fn assert_same(old: &Model, new: &Model) {
    assert_eq!(old.skeleton, new.skeleton);
    for (old, new) in old.meshes.iter().zip(&new.meshes) {
        assert_eq!(old.triangles, new.triangles);
        assert_eq!(old.shapes.len(), new.shapes.len());
        for (old, new) in old.shapes.iter().zip(&new.shapes) {
            assert_eq!(old.len(), new.len());
            for (old, new) in old.iter().zip(new) {
                assert_eq!(old.point, new.point);
                let far = Vec3::from(old.position).distance(new.position.into());
                assert!(far < 1e-5, "{old:?} {new:?}");
                let far = Vec3::from(old.normal).distance(new.normal.into());
                assert!(far < 1e-4, "{old:?} {new:?}");
            }
        }
    }
}

#[test]
fn a_written_model_keeps_its_shapes() {
    let model = two_shapes();
    assert_same(&model, &import(&model_gltf::write(&model, None)).unwrap());
    let mut face = import(include_bytes!("data/face.glb")).unwrap();
    face.skeleton.as_mut().unwrap().animations[0].repeats = true;
    let again = import(&model_gltf::write(&face, None)).unwrap();
    // Rounding changes the bones a little, and other tests look at those.
    let (old, new) = (
        face.skeleton.as_ref().unwrap(),
        again.skeleton.as_ref().unwrap(),
    );
    assert_eq!(old.animations[0].shapes, new.animations[0].shapes);
    assert_eq!(old.shapes, new.shapes);
    assert!(new.animations[0].repeats);
    face.skeleton.clone_from(&again.skeleton);
    assert_same(&face, &again);
}

/// glTF can only have both at the same times and in the same way.
#[test]
fn slow_changes_and_steps_can_be_written_together() {
    let mut model = two_shapes();
    let skeleton = model.skeleton.as_mut().unwrap();
    skeleton.animations[0].shapes.push(ShapeTrack {
        shape: 1,
        step: true,
        times: vec![0.0, 0.7, 1.9],
        weights: vec![0.0, 1.0, -0.5],
    });
    let old = model.skeleton.as_ref().unwrap();
    let again = import(&model_gltf::write(&model, None)).unwrap();
    let new = again.skeleton.as_ref().unwrap();
    for at in 0..=42 {
        let seconds = at as f32 * 0.05 + 0.001;
        let shapes = |skeleton: &assets::Skeleton| {
            let pose = skeleton.pose(skeleton.animations.first(), seconds);
            [pose.shapes()[0], pose.shapes()[1]]
        };
        let (old, new) = (shapes(old), shapes(new));
        let same = old.iter().zip(new).all(|(a, b)| (a - b).abs() < 1e-5);
        assert!(same, "{seconds}: {old:?} {new:?}");
    }
    let animations = &mut model.skeleton.as_mut().unwrap().animations;
    animations[0].shapes.remove(0);
    let again = import(&model_gltf::write(&model, None)).unwrap();
    assert_eq!(again.skeleton, model.skeleton);
}

#[test]
fn a_mark_says_who_made_a_file() {
    let model = two_shapes();
    let mark = Mark {
        source: "0f".repeat(32),
        importer: 7,
        before: None,
    };
    let file = model_gltf::write(&model, Some(&mark));
    assert_eq!(model_gltf::mark(&file), Some(mark.clone()));
    assert_same(&model, &import(&file).unwrap());
    assert_eq!(model_gltf::mark(&model_gltf::write(&model, None)), None);
    assert_eq!(model_gltf::mark(&file[..file.len() - 1]), None);
    assert_eq!(model_gltf::mark(include_bytes!("data/face.glb")), None);
    for extras in [
        json!({ "isotope": 1 }),
        json!({ "isotope": { "source": "a" } }),
    ] {
        let asset = json!({ "asset": { "extras": extras } });
        assert_eq!(model_gltf::mark(&glb(&asset, &[])), None);
    }

    let before = Weight {
        triangles: 9000,
        texture_size: 2048,
        bones: 3,
    };
    let lighter = Mark {
        before: Some(before),
        ..mark.clone()
    };
    let file = model_gltf::write(&model, Some(&lighter));
    assert_eq!(model_gltf::mark(&file), Some(lighter.clone()));
    assert!(lighter.is_up_to_date(&mark) && mark.is_up_to_date(&lighter));
    // Damaged numbers don't change who made the file.
    for before in [
        json!(null),
        json!("many"),
        json!([]),
        json!({ "triangles": 1 }),
        json!({ "triangles": -1, "texture_size": 1, "bones": 1 }),
        json!({ "triangles": 1e300, "texture_size": 1, "bones": 1 }),
        json!({ "triangles": 1, "texture_size": u64::MAX, "bones": 1 }),
    ] {
        let own = json!({ "source": mark.source, "importer": 7, "before": before });
        let asset = json!({ "asset": { "extras": { "isotope": own } } });
        assert_eq!(model_gltf::mark(&glb(&asset, &[])), Some(mark.clone()));
    }
}

#[test]
fn broken_shapes_are_refused_with_a_reason() {
    let target = "/meshes/0/primitives/0/targets/0";
    let sparse = "/accessors/3/sparse";
    let at = |place: &str, name: &str| format!("{place}/{name}");
    let cases = [
        (at(target, "POSITION"), json!(9), "does not exist"),
        (at(target, "POSITION"), json!(TIMES), "a type"),
        (at(target, "NORMAL"), json!(WEIGHTS), "a type"),
        ("/accessors/2/count".into(), json!(2), "does not fit"),
        ("/accessors/2/byteOffset".into(), json!(170), "past its end"),
        (at(sparse, "count"), json!(5), "past its end"),
        (at(sparse, "count"), json!(4294967295u32), "1000000 points"),
        (at(sparse, "count"), json!(3), "out of order"),
        (at(sparse, "indices/bufferView"), json!(9), "does not exist"),
        (at(sparse, "indices/componentType"), json!(5126), "a type"),
        (at(sparse, "indices/byteOffset"), json!(3), "past its end"),
        (at(sparse, "values/byteOffset"), json!(170), "past its end"),
        ("/meshes/0/weights".into(), json!([]), "a value for each"),
        ("/nodes/0/weights".into(), json!([0, 0]), "a value for each"),
        (
            "/meshes/0/weights".into(),
            json!([11]),
            "between -10 and 10",
        ),
        (
            "/animations/0/samplers/0/input".into(),
            json!(TIMES),
            "a time",
        ),
        (
            "/animations/0/samplers/0/output".into(),
            json!(LIFT),
            "a type",
        ),
        (
            "/animations/0/channels/0/sampler".into(),
            json!(1),
            "does not",
        ),
        (
            "/animations/0/channels/0/target/node".into(),
            json!(1),
            "nothing in",
        ),
        (
            "/animations/0/samplers/0/interpolation".into(),
            json!("CUBICSPLINE"),
            "curves",
        ),
        (
            "/animations/0/extras".into(),
            json!({ "isotope": { "repeats": 1 } }),
            "is damaged",
        ),
        (
            "/animations/0/extras".into(),
            json!({ "isotope": { "events": [{ "at": -1, "name": "a" }] } }),
            "a moment",
        ),
        (
            "/animations/0/extras".into(),
            json!({ "isotope": { "events": vec![json!({ "at": 0, "name": "a" }); 257] } }),
            "256 events",
        ),
        (
            "/meshes/0/primitives/0/targets".into(),
            vec![json!({ "POSITION": LIFT }); 513].into(),
            "512 shape keys",
        ),
        (
            "/meshes/0/primitives".into(),
            json!([
                { "attributes": { "POSITION": 0 }, "targets": [{}] },
                { "attributes": { "POSITION": 0 } },
            ]),
            "different shape keys",
        ),
    ];
    for (place, value, expected) in cases {
        let error = changed(|d| {
            d["animations"] = json!([animation(0, SIX_TIMES)]);
            if place.starts_with(sparse) {
                *d.pointer_mut(target).unwrap() = json!({ "POSITION": SPARSE });
            }
            let (parent, name) = place.rsplit_once('/').unwrap();
            d.pointer_mut(parent).unwrap()[name] = value;
        });
        let error = error.map(|_| place.clone()).unwrap_err();
        assert!(error.message.contains(expected), "{place}: {error}");
    }
    for at in [21, 33] {
        let (mut description, mut data) = description();
        description["animations"] = json!([animation(0, SIX_TIMES)]);
        data[at * 4..][..4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(import(&glb(&description, &data)).is_err(), "{at}");
    }
}

/// Everything here refers to the same few numbers, so the file is small.
#[test]
fn a_small_file_can_not_fill_the_memory() {
    let targets: Value = vec![json!({ "POSITION": LIFT }); 512].into();
    let error = changed(|d| {
        d["meshes"][0]["primitives"][0]["targets"] = targets.clone();
        d["nodes"] = vec![json!({ "mesh": 0 }); 1000].into();
        d["scenes"][0]["nodes"] = (0..1000).collect::<Vec<_>>().into();
    });
    let error = error.unwrap_err();
    assert!(error.message.contains("1000000 points"), "{error}");
    assert!(error.fix.unwrap().contains("cloth"));

    // Shapes that move nothing also take time.
    let error = changed(|d| {
        d["accessors"][LIFT] = json!({ "componentType": 5126, "count": 3, "type": "VEC3" });
        d["meshes"][0]["primitives"][0]["targets"] = targets.clone();
        d["nodes"] = vec![json!({ "mesh": 0 }); 30_000].into();
        d["scenes"][0]["nodes"] = (0..30_000).collect::<Vec<_>>().into();
    });
    let error = error.unwrap_err();
    assert!(error.message.contains("32000000 points"), "{error}");

    let (mut description, mut data) = description();
    let view = json!({ "buffer": 0, "byteOffset": data.len(), "byteLength": 4000 });
    data.extend((0..1000).flat_map(|i| (i as f32).to_le_bytes()));
    description["bufferViews"][1] = view;
    description["accessors"][SIX_TIMES] =
        json!({ "bufferView": 1, "componentType": 5126, "count": 1000, "type": "SCALAR" });
    let mut many = animation(0, SIX_TIMES);
    many["samplers"][0]["output"] = json!(SIX_TIMES);
    many["channels"] = vec![many["channels"][0].clone(); 600].into();
    description["animations"] = json!([many]);
    let error = import(&glb(&description, &data)).unwrap_err();
    assert!(error.message.contains("500000 values"), "{error}");
}
