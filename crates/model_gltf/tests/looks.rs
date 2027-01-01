// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use assets::{Importers, Look, LookTrack, LookValues, Mistake, Model};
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
/// 1, 2 and 3 seconds.
const TIMES: usize = 1;
/// 1.5 and 3 seconds.
const OTHER_TIMES: usize = 2;
const COLORS: usize = 3;
const GLOWS: usize = 4;
/// For the other times.
const STRENGTHS: usize = 5;
/// 3, 2 and 1 seconds.
const BACKWARDS: usize = 6;

const COLOR: &str = "/materials/0/pbrMetallicRoughness/baseColorFactor";
const GLOW: &str = "/materials/0/emissiveFactor";
const STRENGTH: &str = "/materials/0/extensions/KHR_materials_emissive_strength/emissiveStrength";

/// Two triangles, each with a material.
fn description() -> (Value, Vec<u8>) {
    let numbers: [f32; 41] = [
        0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, // positions
        1.0, 2.0, 3.0, 1.5, 3.0, // times
        1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.5, 0.0, 7.0, -1.0, 0.0, // colors
        0.0, 0.0, 0.0, 1.0, 0.5, 0.0, 1.0, 0.5, 0.0, // glows
        2.0, 6.0, // strengths
        3.0, 2.0, 1.0, 0.0,
    ];
    let data = numbers.map(f32::to_le_bytes).as_flattened().to_vec();
    let list = |start: usize, count: usize, shape: &str| {
        json!({ "bufferView": 0, "byteOffset": start * 4, "componentType": 5126, "count": count,
            "type": shape })
    };
    let part = |material| json!({ "attributes": { "POSITION": 0 }, "material": material });
    let description = json!({
        "extensionsRequired": ["KHR_animation_pointer", "KHR_materials_emissive_strength"],
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "mesh": 0 }],
        "meshes": [{ "primitives": [part(0), part(1)] }],
        "materials": [
            {
                "name": "Lamp.1",
                "pbrMetallicRoughness": { "baseColorFactor": [0.5, 1, 1, 1] },
                "emissiveFactor": [0, 1, 0.5],
                "extensions": { "KHR_materials_emissive_strength": { "emissiveStrength": 4 } },
            },
            { "name": "Lamp_1", "emissiveFactor": [0.25, 0, 0] },
            { "name": "unused" },
        ],
        "accessors": [
            list(0, 3, "VEC3"),
            list(9, 3, "SCALAR"),
            list(12, 2, "SCALAR"),
            list(14, 3, "VEC4"),
            list(26, 3, "VEC3"),
            list(35, 2, "SCALAR"),
            list(37, 3, "SCALAR"),
        ],
        "bufferViews": [{ "buffer": 0, "byteLength": data.len() }],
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

/// Changes what each pointer names, with its times and values.
fn blink(channels: &[(&str, usize, usize)]) -> Value {
    let samplers = channels.iter();
    let samplers = samplers.map(|(_, input, output)| json!({ "input": input, "output": output }));
    let samplers: Vec<_> = samplers.collect();
    let channels = channels.iter().enumerate().map(|(at, (pointer, ..))| {
        let extensions = json!({ "KHR_animation_pointer": { "pointer": pointer } });
        json!({ "sampler": at, "target": { "path": "pointer", "extensions": extensions } })
    });
    let channels: Vec<_> = channels.collect();
    json!({ "name": "blink", "channels": channels, "samplers": samplers })
}

fn with(channels: &[(&str, usize, usize)]) -> Result<Model, Mistake> {
    changed(|d| d["animations"] = json!([blink(channels)]))
}

fn tracks(model: &Model) -> &[LookTrack] {
    &model.skeleton.as_ref().unwrap().animations[0].looks
}

#[test]
fn materials_glow_as_strongly_as_the_file_says() {
    let glows = |model: &Model| -> Vec<_> { model.meshes.iter().map(|m| m.look.glow).collect() };
    let model = changed(|_| {}).unwrap();
    assert_eq!(glows(&model), [[0.0, 4.0, 2.0], [0.25, 0.0, 0.0]]);
    assert!(model.skeleton.is_none());
    // The color is in the texture.
    assert_eq!(model.meshes[0].look.color, [1.0; 4]);
    assert_eq!(model.textures[0].rgba, [186, 255, 255, 255]);
    let bright = changed(|d| {
        d["materials"][0]["emissiveFactor"] = json!([1, 1000, -1]);
        d["materials"][1]["emissiveTexture"] = json!({ "index": 0 });
    });
    let expected = [[4.0, Look::MAX_GLOW, 0.0], [0.0; 3]];
    assert_eq!(glows(&bright.unwrap()), expected);
}

#[test]
fn an_animation_changes_a_color_instead_of_the_texture() {
    let model = with(&[(COLOR, TIMES, COLORS)]).unwrap();
    let skeleton = model.skeleton.as_ref().unwrap();
    assert_eq!(skeleton.bones[0].name, "(still)");
    let rest = Look {
        color: [0.5, 1.0, 1.0, 1.0],
        glow: [0.0, 4.0, 2.0],
    };
    assert_eq!(skeleton.looks[0].rest, rest);
    assert_eq!(skeleton.looks[0].material, "Lamp_1");
    assert_eq!(model.meshes[0].moving_look, Some(0));
    assert_eq!(model.meshes[1].moving_look, None);
    assert_eq!(model.textures[0].rgba, [255; 4]);
    let values = vec![
        [1.0, 0.0, 0.0, 1.0],
        [0.0, 1.0, 0.0, 0.5],
        [0.0, 1.0, 0.0, 0.0],
    ];
    let expected = LookTrack {
        look: 0,
        step: false,
        times: vec![0.0, 1.0, 2.0],
        values: LookValues::Color(values),
    };
    assert_eq!(tracks(&model), [expected]);
}

#[test]
fn glow_and_its_strength_change_together() {
    let model = with(&[(GLOW, TIMES, GLOWS)]).unwrap();
    // The color that stays is in the texture, as without the animation.
    assert_eq!(model.textures[0].rgba, [186, 255, 255, 255]);
    let bright = [4.0, 2.0, 0.0];
    let expected = LookValues::Glow(vec![[0.0; 3], bright, bright]);
    assert_eq!(tracks(&model)[0].values, expected);

    let model = with(&[(STRENGTH, OTHER_TIMES, STRENGTHS)]).unwrap();
    let expected = LookValues::Glow(vec![[0.0, 2.0, 1.0], [0.0, 6.0, 3.0]]);
    assert_eq!(tracks(&model)[0].values, expected);
    assert_eq!(tracks(&model)[0].times, [0.0, 1.5]);

    let both = [(GLOW, TIMES, GLOWS), (STRENGTH, OTHER_TIMES, STRENGTHS)];
    let model = with(&both).unwrap();
    let [track] = tracks(&model) else {
        panic!("{:?}", tracks(&model));
    };
    assert_eq!(track.times, [0.0, 0.5, 1.0, 2.0]);
    let skeleton = model.skeleton.as_ref().unwrap();
    for (seconds, expected) in [(0.0, 0.0), (0.5, 1.0), (1.0, 10.0 / 3.0), (2.0, 6.0)] {
        let pose = skeleton.pose(skeleton.animations.first(), seconds);
        let red = pose.looks()[0].glow[0];
        assert!((red - expected).abs() < 1e-5, "{seconds}: {red}");
    }
}

#[test]
fn a_strength_in_steps_changes_at_once_beside_a_slow_glow() {
    let model = changed(|d| {
        let both = [(GLOW, TIMES, GLOWS), (STRENGTH, OTHER_TIMES, STRENGTHS)];
        d["animations"] = json!([blink(&both)]);
        d["animations"][0]["samplers"][1]["interpolation"] = json!("STEP");
    });
    let skeleton = model.unwrap().skeleton.unwrap();
    for (seconds, expected) in [(0.5, 1.0), (1.0, 2.0), (1.99, 2.0), (2.0, 6.0)] {
        let pose = skeleton.pose(skeleton.animations.first(), seconds);
        let red = pose.looks()[0].glow[0];
        assert!((red - expected).abs() < 1e-5, "{seconds}: {red}");
    }
}

#[test]
fn what_the_engine_does_not_show_is_ignored() {
    let roughness = "/materials/0/pbrMetallicRoughness/roughnessFactor";
    let others = [
        roughness,
        "/materials/0/pbrMetallicRoughness/baseColorTexture/extensions/KHR_texture_transform/offset",
        "/nodes/0/translation",
        "/materials",
        "",
        // Nothing in the scene has it.
        "/materials/2/emissiveFactor",
    ];
    for pointer in others {
        let model = with(&[(pointer, TIMES, GLOWS)]).unwrap();
        assert!(model.skeleton.is_none(), "{pointer}");
    }
    let model = with(&[(roughness, TIMES, TIMES), (COLOR, TIMES, COLORS)]).unwrap();
    assert_eq!(tracks(&model).len(), 1);
    let model = changed(|d| {
        d["materials"][0]["emissiveTexture"] = json!({ "index": 0 });
        d["animations"] = json!([blink(&[(GLOW, TIMES, GLOWS)])]);
    });
    assert!(model.unwrap().skeleton.is_none());
}

#[test]
fn a_written_model_keeps_its_looks() {
    let other_color = COLOR.replace('0', "1");
    let all = [
        (GLOW, TIMES, GLOWS),
        (STRENGTH, OTHER_TIMES, STRENGTHS),
        (COLOR, TIMES, COLORS),
        (&other_color, TIMES, COLORS),
    ];
    let model = with(&all).unwrap();
    let looks = &model.skeleton.as_ref().unwrap().looks;
    let names: Vec<_> = looks.iter().map(|look| look.material.as_str()).collect();
    assert_eq!(names, ["Lamp_1", "Lamp_1_2"]);
    let still = changed(|_| {}).unwrap();
    let stepped = changed(|d| {
        d["animations"] = json!([blink(&all[1..2])]);
        d["animations"][0]["samplers"][0]["interpolation"] = json!("STEP");
    });
    for model in [model, still, stepped.unwrap()] {
        let again = import(&model_gltf::write(&model, None)).unwrap();
        assert_eq!(again.skeleton, model.skeleton);
        assert_eq!(again.textures, model.textures);
        for (old, new) in model.meshes.iter().zip(&again.meshes) {
            assert_eq!((old.look, old.moving_look), (new.look, new.moving_look));
        }
    }
}

#[test]
fn a_color_that_is_no_part_of_the_texture_is_written_too() {
    let model = with(&[(COLOR, TIMES, COLORS)]).unwrap().at_rest();
    assert_eq!(model.meshes[0].look.color, [0.5, 1.0, 1.0, 1.0]);
    let again = import(&model_gltf::write(&model, None)).unwrap();
    assert_eq!(again.textures[0].rgba, [186, 255, 255, 255]);
    assert_eq!(again.meshes[0].look.glow, model.meshes[0].look.glow);
}

#[test]
fn broken_looks_are_refused_with_a_reason() {
    let none = COLOR.replace('0', "9");
    let text = COLOR.replace('0', "x");
    type Channels<'a> = &'a [(&'a str, usize, usize)];
    let cases: [(Channels, _); 8] = [
        (&[(&none, TIMES, COLORS)], "a material that does not exist"),
        (&[(&text, TIMES, COLORS)], "a material that does not exist"),
        (&[(COLOR, TIMES, 99)], "does not exist"),
        (&[(COLOR, TIMES, GLOWS)], "a type"),
        (&[(STRENGTH, TIMES, STRENGTHS)], "a time for each"),
        (&[(GLOW, BACKWARDS, GLOWS)], "out of order"),
        (&[(GLOW, POSITIONS, GLOWS)], "a type"),
        (
            &[(COLOR, TIMES, COLORS), (COLOR, TIMES, COLORS)],
            "two ways",
        ),
    ];
    for (channels, expected) in cases {
        let error = with(channels).unwrap_err();
        assert!(error.message.contains(expected), "{error}");
    }
    let without = changed(|d| {
        d["animations"] = json!([blink(&[(COLOR, TIMES, COLORS)])]);
        d["animations"][0]["channels"][0]["target"]["extensions"] = json!({});
    });
    let error = without.unwrap_err();
    assert!(error.message.contains("unknown kind"), "{error}");
}
