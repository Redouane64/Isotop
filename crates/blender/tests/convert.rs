// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Converts files that `files/make.py` makes with the installed Blender, and
//! compares the result with where Blender shows the points.
//!
//!     cargo test -p blender -- --ignored
//!
//! `ISOTOPE_BLENDER` names another program than the one that is found.

mod glb;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use assets::{LookValues, Model, Transparency};
use blender::{Blender, Converted, Problem, find};
use glam::Vec3;
use glb::Glb;
use serde_json::json;

const FRAMES_PER_SECOND: f32 = 24.0;

/// Where Blender shows the points in each frame of each animation.
type Truth = BTreeMap<String, Vec<Vec<[f32; 3]>>>;

/// A folder with a project and a folder outside it. Removed at the end.
struct Test {
    blender: Blender,
    folder: PathBuf,
    file: PathBuf,
}

impl Test {
    fn new(name: &str) -> Self {
        let program = std::env::var_os("ISOTOPE_BLENDER").map(PathBuf::from);
        let blender = find(program.as_deref(), &AtomicBool::new(false)).unwrap();
        static NEXT: AtomicU32 = AtomicU32::new(0); // Several tests use the same name.
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = format!("isotope-blender-test-{}-{number}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        let _ = fs::remove_dir_all(&folder);
        let test = Self {
            blender,
            file: folder.join("project").join(format!("{name}.blend")),
            folder,
        };
        for folder in [test.project(), test.outside()] {
            fs::create_dir_all(folder).unwrap();
        }
        let make = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files/make.py");
        let output = Command::new(&test.blender.program)
            .args(["--background", "--factory-startup"])
            .args(["--python-exit-code", "1", "--python"])
            .args([&make, Path::new("--"), Path::new(name)])
            .args([test.project(), test.outside()])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{text}{errors}");
        test
    }

    fn project(&self) -> PathBuf {
        self.folder.join("project")
    }

    fn outside(&self) -> PathBuf {
        self.folder.join("outside")
    }

    fn try_convert(&self) -> Result<Converted, Problem> {
        let cancel = AtomicBool::new(false);
        self.blender.convert(&self.file, &self.project(), &cancel)
    }

    /// Checks that nothing in the project changed, too.
    fn convert(&self) -> (Glb, Vec<String>) {
        let before = contents(&self.project());
        let converted = self.try_convert().unwrap();
        assert!(contents(&self.project()) == before, "the project changed");
        (Glb::read(&converted.glb), converted.warnings)
    }

    fn truth(&self) -> Truth {
        let truth = fs::read(self.file.with_extension("json")).unwrap();
        serde_json::from_slice(&truth).unwrap()
    }
}

impl Drop for Test {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn contents(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        match path.is_dir() {
            true => found.extend(contents(&path)),
            false => _ = found.insert(path.clone(), fs::read(&path).unwrap()),
        }
    }
    found
}

/// Every point of the model must be at one of Blender, and the other way round.
/// `ignore` says which points of the model are of something else.
fn assert_moves_as_in_blender(glb: &Glb, truth: &Truth, ignore: impl Fn(Vec3) -> bool) {
    assert!(!truth.is_empty());
    for (animation, frames) in truth {
        for (number, expected) in frames.iter().enumerate() {
            let seconds = number as f32 / FRAMES_PER_SECOND;
            let triangles = glb.triangles(Some((animation, seconds)));
            let points = triangles.iter().flatten().map(|(point, _)| *point);
            let points: Vec<Vec3> = points.filter(|point| !ignore(*point)).collect();
            let expected: Vec<Vec3> = expected.iter().map(|p| Vec3::from(*p)).collect();
            let distance = farthest(&points, &expected).max(farthest(&expected, &points));
            assert!(distance < 1e-4, "{animation}, frame {number}: {distance}");
        }
        // Otherwise, a model that doesn't move would pass.
        let moved = frames[0].iter().zip(frames.last().unwrap());
        let moved = moved.map(|(a, b)| Vec3::from(*a).distance((*b).into()));
        let moved = moved.fold(0.0, f32::max);
        let repeats = Vec3::from(frames[0][0]).distance(frames[frames.len() / 2][0].into());
        assert!(moved.max(repeats) > 0.01, "{animation}");
    }
}

fn farthest(from: &[Vec3], to: &[Vec3]) -> f32 {
    let nearest = |a: &Vec3| {
        to.iter()
            .map(|b| a.distance(*b))
            .fold(f32::INFINITY, f32::min)
    };
    from.iter().map(nearest).fold(0.0, f32::max)
}

/// The light must come from the right side while a shape changes.
fn assert_normals_fit(glb: &Glb, animation: &str, seconds: f32) {
    for corners in glb.triangles(Some((animation, seconds))) {
        let [a, b, c] = corners.map(|(point, _)| point);
        let flat = (b - a).cross(c - a).normalize();
        for (_, normal) in corners {
            assert!(normal.dot(flat) > 0.7, "{animation}: {normal} on {flat}");
        }
    }
}

fn names(list: &serde_json::Value) -> Vec<&str> {
    let mut names: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["name"].as_str().unwrap())
        .collect();
    names.sort();
    names
}

/// The file has a name that is hard to pass on. The engine can use the model.
#[test]
#[ignore = "needs Blender"]
fn a_rig_moves_as_in_blender() {
    let mut test = Test::new("rig");
    let truth = test.truth();
    let folder = test.project().join("-it's a läufer");
    fs::create_dir(&folder).unwrap();
    let file = folder.join("-- löwe's & 'rig' %TEMP% $HOME.blend");
    fs::rename(&test.file, &file).unwrap();
    test.file = file;
    let (glb, warnings) = test.convert();
    assert_moves_as_in_blender(&glb, &truth, |_| false);
    let model = model_gltf::import(&test.try_convert().unwrap().glb, &Default::default()).unwrap();
    let skeleton = model.skeleton.unwrap();
    assert_eq!(skeleton.attachments[0].name, "grip");
    // A key of the armature that changes nothing makes no bone.
    assert_eq!(skeleton.bones.len(), 2);

    let mut bones: Vec<_> = glb.json["skins"][0]["joints"]
        .as_array()
        .unwrap()
        .iter()
        .collect();
    bones.sort_by_key(|bone| bone.as_u64());
    let name = |bone: &&serde_json::Value| {
        glb.json["nodes"][bone.as_u64().unwrap() as usize]["name"].clone()
    };
    let mut bones: Vec<_> = bones.iter().map(name).collect();
    bones.sort_by_key(|name| name.to_string());
    assert_eq!(bones, ["shin", "thigh"]);
    let shin = glb.node("shin")["children"].as_array().unwrap();
    let nodes = glb.json["nodes"].as_array().unwrap();
    let grip = nodes
        .iter()
        .position(|node| node["name"] == "grip")
        .unwrap();
    assert_eq!(shin, &[json!(grip)]);

    assert_eq!(names(&glb.json["animations"]), ["crouch", "sway", "walk"]);
    let facts = |name: &str| glb.animation(name)["extras"]["isotope"].clone();
    let events = json!([{ "at": 0.25, "name": "footstep" }]);
    assert_eq!(facts("walk"), json!({ "repeats": true, "events": events }));
    let events = json!([{ "at": 0.25, "name": "down" }]);
    assert_eq!(
        facts("crouch"),
        json!({ "repeats": false, "events": events })
    );
    assert_eq!(facts("sway"), json!({ "repeats": true, "events": [] }));
    let [warning] = &warnings[..] else {
        panic!("{warnings:?}");
    };
    assert!(warning.contains("The marker “before”"), "{warning}");
}

#[test]
#[ignore = "needs Blender"]
fn a_face_moves_as_in_blender() {
    let test = Test::new("face");
    let (glb, warnings) = test.convert();
    assert_moves_as_in_blender(&glb, &test.truth(), |_| false);
    assert_normals_fit(&glb, "frown", 11.0 / FRAMES_PER_SECOND);
    assert_eq!(names(&glb.json["animations"]), ["frown", "smile"]);
    let [warning] = &warnings[..] else {
        panic!("{warnings:?}");
    };
    assert!(
        warning.contains("“Face”") && warning.contains("“Mirror”"),
        "{warning}"
    );
}

#[test]
#[ignore = "needs Blender"]
fn a_flag_is_recorded() {
    let test = Test::new("flag");
    let (glb, warnings) = test.convert();
    assert_eq!(warnings, Vec::<String>::new());
    assert_moves_as_in_blender(&glb, &test.truth(), |_| false);
    assert_normals_fit(&glb, "Flag", 11.0 / FRAMES_PER_SECOND);
    let sampler = &glb.animation("Flag")["samplers"][0];
    assert_eq!(sampler["interpolation"], "LINEAR");
}

/// Beside a body that bones move.
#[test]
#[ignore = "needs Blender"]
fn a_cape_is_recorded_for_each_action() {
    let test = Test::new("cape");
    let (glb, warnings) = test.convert();
    assert_eq!(warnings, Vec::<String>::new());
    assert_moves_as_in_blender(&glb, &test.truth(), |_| false);
    assert_eq!(names(&glb.json["animations"]), ["run", "turn"]);
    assert!(glb.node("Box").get("skin").is_some());
    assert!(glb.node("Cape").get("skin").is_none());
}

#[test]
#[ignore = "needs Blender"]
fn modifiers_are_recorded_or_applied() {
    let test = Test::new("modifiers");
    let (glb, warnings) = test.convert();
    // Everything else is further to the right or higher.
    assert_moves_as_in_blender(&glb, &test.truth(), |p| p.x > 1.5 || p.z > 1.5);
    let [warning] = &warnings[..] else {
        panic!("{warnings:?}");
    };
    assert!(warning.contains("“House” can't be recorded"), "{warning}");
    let mut nodes = names(&glb.json["nodes"]);
    nodes.sort();
    assert_eq!(nodes, ["Half", "House", "Pond", "Sign"]);
    let triangles = glb.triangles(None);
    let boxes = triangles.iter().filter(|corners| corners[0].0.z > 4.0);
    assert_eq!(boxes.count(), 3 * 12);
}

#[test]
#[ignore = "needs Blender"]
fn pictures_are_png_and_from_the_project() {
    let test = Test::new("pictures");
    let (glb, warnings) = test.convert();
    // Nothing about the roughness that changes, because the engine never shows it.
    let [warning] = &warnings[..] else {
        panic!("{warnings:?}");
    };
    let expected = "“secret.png” of “Secret” is outside the project";
    assert!(warning.contains(expected), "{warning}");
    assert_eq!(names(&glb.json["images"]), ["packed", "photo"]);
    for image in glb.json["images"].as_array().unwrap() {
        assert_eq!(image["mimeType"], "image/png");
        let view = &glb.json["bufferViews"][image["bufferView"].as_u64().unwrap() as usize];
        let start = view["byteOffset"].as_u64().unwrap_or(0) as usize;
        assert!(glb.binary[start..].starts_with(b"\x89PNG"));
    }
}

#[test]
#[ignore = "needs Blender"]
fn modifiers_read_nothing_outside_the_project() {
    let test = Test::new("private");
    let (glb, warnings) = test.convert();
    assert_eq!(glb.json.get("images"), None);
    // Without the text, nothing is left of the other object.
    assert_eq!(names(&glb.json["meshes"]).len(), 1);
    let highest = glb.triangles(None).into_iter().flatten().map(|(p, _)| p.z);
    let highest = highest.fold(0.0, f32::max);
    assert!(highest < 1.6, "{highest}");
    let has = |text: &str| warnings.iter().any(|warning| warning.contains(text));
    assert!(has("“secret.png” of “Paint” is outside"), "{warnings:?}");
    assert!(has("“secret.png” of “Bumps” is outside"), "{warnings:?}");
    if test.outside().join("secret.txt").exists() {
        assert!(has("The node Import Text in “Letters”"), "{warnings:?}");
    }
}

#[test]
#[ignore = "needs Blender"]
fn a_pose_without_an_action_stays() {
    let test = Test::new("statue");
    let (glb, warnings) = test.convert();
    assert_eq!(warnings, Vec::<String>::new());
    let points = glb.triangles(None);
    let points: Vec<_> = points.iter().flatten().map(|(point, _)| *point).collect();
    let expected: Vec<Vec3> = test.truth()[""][0].iter().map(|p| (*p).into()).collect();
    assert!(farthest(&points, &expected) < 1e-4, "{points:?}");
}

/// The same for the engine, which makes bones of moving objects.
fn assert_engine_moves_as_in_blender(model: &Model, truth: &Truth) {
    let skeleton = model.skeleton.as_ref().unwrap();
    for (name, frames) in truth {
        let animation = skeleton.animations.iter().find(|a| a.name == *name);
        for (number, expected) in frames.iter().enumerate() {
            let seconds = number as f32 / FRAMES_PER_SECOND;
            let pose = skeleton.pose(Some(animation.unwrap()), seconds);
            let bones = pose.matrices(skeleton);
            let meshes = model.meshes.iter();
            let points = meshes.flat_map(|mesh| mesh.bent(&bones, pose.shapes()));
            let points: Vec<Vec3> = points.map(|point| point.position.into()).collect();
            let expected: Vec<Vec3> = expected.iter().map(|p| Vec3::from(*p)).collect();
            let distance = farthest(&points, &expected).max(farthest(&expected, &points));
            assert!(distance < 1e-4, "{name}, frame {number}: {distance}");
        }
    }
}

#[test]
#[ignore = "needs Blender"]
fn objects_move_without_bones_as_in_blender() {
    let test = Test::new("fan");
    let truth = test.truth();
    let (glb, warnings) = test.convert();
    assert_eq!(warnings, Vec::<String>::new());
    assert_moves_as_in_blender(&glb, &truth, |_| false);
    let animations = ["drive", "grow", "roll", "spin"];
    assert_eq!(names(&glb.json["animations"]), animations);
    let model = model_gltf::import(&test.try_convert().unwrap().glb, &Default::default()).unwrap();
    assert_engine_moves_as_in_blender(&model, &truth);
    // With neither the lamp on the rotor nor the armature, which only follow.
    let bones = model.skeleton.as_ref().unwrap().bones.iter();
    let mut bones: Vec<_> = bones.map(|bone| bone.name.as_str()).collect();
    bones.sort_unstable();
    let moved = ["Bubble", "Cart", "Rotor", "Wheel", "spine"];
    assert_eq!(bones, [&["(around Wheel)", "(still)"][..], &moved].concat());
    let mut modules = modules::assemble(&[&texture_png::PngModule]).unwrap();
    let written = model_gltf::write(&model, None);
    let again = model_gltf::import(&written, &modules.take().unwrap()).unwrap();
    assert_engine_moves_as_in_blender(&again, &truth);
}

/// The color with alpha, if Blender has one without pictures, and the glow.
type LookInBlender = (Option<[f32; 4]>, [f32; 3]);

/// Every material must look as Blender shows it in each frame of every animation.
fn assert_looks_as_in_blender(model: &Model, test: &Test) {
    let truth = fs::read(test.file.with_extension("looks.json")).unwrap();
    let truth: BTreeMap<String, Vec<BTreeMap<String, LookInBlender>>> =
        serde_json::from_slice(&truth).unwrap();
    assert!(!truth.is_empty());
    let skeleton = model.skeleton.as_ref().unwrap();
    for (name, frames) in &truth {
        let animation = skeleton.animations.iter().find(|a| a.name == *name);
        let animation = animation.unwrap_or_else(|| panic!("there is no {name}"));
        for (number, materials) in frames.iter().enumerate() {
            let pose = skeleton.pose(Some(animation), number as f32 / FRAMES_PER_SECOND);
            for (material, (color, glow)) in materials {
                let mut meshes = model.meshes.iter();
                let mesh = meshes.find(|mesh| mesh.material == *material).unwrap();
                let look = mesh.shown_look(pose.looks());
                let place = format!("{name}, frame {number}, {material}");
                assert_close(&look.glow, glow, 0.002, &place);
                let Some(color) = color else {
                    continue;
                };
                let tracks = skeleton.animations.iter().flat_map(|a| &a.looks);
                let mut tracks = tracks.filter(|track| Some(track.look) == mesh.moving_look);
                if tracks.any(|track| matches!(track.values, LookValues::Color(_))) {
                    assert_close(&look.color, color, 0.002, &place);
                } else {
                    // A color that stays is in the texture, which is less exact.
                    let texture = &model.textures[mesh.texture as usize].rgba;
                    let [r, g, b, a] = [0, 1, 2, 3].map(|i| f32::from(texture[i]) / 255.0);
                    let texture = [r.powf(2.2), g.powf(2.2), b.powf(2.2), a];
                    assert_close(&texture, color, 0.01, &place);
                }
            }
        }
    }
}

#[track_caller]
fn assert_close(found: &[f32], expected: &[f32], most: f32, place: &str) {
    let close = found.iter().zip(expected);
    let close = close.map(|(a, b)| (a - b).abs()).all(|far| far < most);
    assert!(close, "{place}: {found:?} instead of {expected:?}");
}

/// With the model again after it was written.
fn imported(glb: &[u8]) -> [Model; 2] {
    let mut modules = modules::assemble(&[&texture_png::PngModule]).unwrap();
    let importers = modules.take().unwrap();
    let model = model_gltf::import(glb, &importers).unwrap();
    let again = model_gltf::import(&model_gltf::write(&model, None), &importers).unwrap();
    [model, again]
}

#[test]
#[ignore = "needs Blender"]
fn colors_and_glow_change_as_in_blender() {
    let test = Test::new("lamps");
    let (glb, warnings) = test.convert();
    assert_eq!(warnings, Vec::<String>::new());
    assert_moves_as_in_blender(&glb, &test.truth(), |p| p.z < 15.0);
    for model in imported(&test.try_convert().unwrap().glb) {
        assert_looks_as_in_blender(&model, &test);
        let animations = &model.skeleton.as_ref().unwrap().animations;
        let facts = animations.iter().map(|a| (a.name.as_str(), a.repeats));
        let mut facts: Vec<_> = facts.collect();
        facts.sort_unstable();
        let expected = [
            ("blink", false),
            ("open", false),
            ("pulse", false),
            ("turn", true),
        ];
        assert_eq!(facts, expected);
        let blink = animations.iter().find(|a| a.name == "blink").unwrap();
        assert_eq!(blink.events[0].at, 0.25);
        let dial = model.meshes.iter().find(|mesh| mesh.material == "Dial");
        assert_eq!(dial.unwrap().transparency, Transparency::Blended);
    }
}

/// In groups of nodes, over a picture, with a driver, and with an action that nothing uses.
#[test]
#[ignore = "needs Blender"]
fn looks_are_found_behind_other_nodes() {
    let test = Test::new("signal");
    let (_, warnings) = test.convert();
    let [warning] = &warnings[..] else {
        panic!("{warnings:?}");
    };
    assert!(
        warning.contains("The material “Moved” on “Moved” changes over time"),
        "{warning}"
    );
    for model in imported(&test.try_convert().unwrap().glb) {
        assert_looks_as_in_blender(&model, &test);
    }
}

#[test]
#[ignore = "needs Blender"]
fn a_look_can_follow_the_time_of_the_scene() {
    let test = Test::new("flicker");
    let (_, warnings) = test.convert();
    assert_eq!(warnings, Vec::<String>::new());
    for model in imported(&test.try_convert().unwrap().glb) {
        assert_looks_as_in_blender(&model, &test);
    }
}

/// The engine multiplies with these colors, so only what a material shows may be there.
#[test]
#[ignore = "needs Blender"]
fn points_keep_the_colors_that_materials_show() {
    let test = Test::new("colors");
    let (glb, warnings) = test.convert();
    // At each point, the color tells where it is.
    for (material, size, tint) in [
        ("Plain", 1.0, [1.0; 3]),
        ("Tinted", 1.0, [1.0, 0.5, 0.25]),
        ("Active", 1.0, [1.0; 3]),
        ("Left", 1.0, [1.0; 3]),
        ("Placed", 1.0, [1.0; 3]),
        ("Right", 0.5, [1.0; 3]),
    ] {
        let parts = glb.points_of(material);
        assert!(!parts.is_empty(), "{material}");
        for (point, color) in parts.iter().flatten() {
            let expected = (*point + 1.0) / 2.0 * size;
            let expected = [expected.x, expected.y, expected.z, 1.0];
            let color = color.unwrap_or_else(|| panic!("{material} has no colors"));
            assert_close(&color, &expected, 0.005, material);
        }
        let factor = &glb.material(material)["pbrMetallicRoughness"]["baseColorFactor"];
        let factor: Vec<f32> = serde_json::from_value(factor.clone()).unwrap();
        assert_close(&factor, &[tint[0], tint[1], tint[2], 1.0], 1e-4, material);
    }
    let texture = |name: &str| glb.material(name)["pbrMetallicRoughness"].get("baseColorTexture");
    assert!(texture("Tinted").is_some() && texture("Plain").is_none());
    for material in ["Clear", "Both"] {
        for (_, color) in glb.points_of(material).iter().flatten() {
            assert_close(&color.unwrap(), &[1.0, 1.0, 1.0, 0.5], 0.005, material);
        }
        assert_eq!(glb.material(material)["alphaMode"], "BLEND");
    }
    assert!(texture("Both").is_some());
    let set = &texture("Placed").unwrap()["texCoord"];
    assert_eq!(*set, 1, "the picture is at the wrong place");
    let factor = &glb.material("Clear")["pbrMetallicRoughness"]["baseColorFactor"];
    assert_eq!(*factor, json!([0.5, 0.0, 0.0, 1.0]));
    for material in ["Without", "Unused", "", "Mask", "Weak"] {
        let parts = glb.points_of(material);
        assert!(!parts.is_empty(), "{material}");
        let mut colors = parts.iter().flatten().map(|(_, color)| color);
        assert!(colors.all(Option::is_none), "{material}");
    }

    // Blender shows both sides of a material without Backface Culling.
    assert_eq!(glb.material("Plain").get("doubleSided"), None);
    assert_eq!(glb.material("Tinted")["doubleSided"], true);

    let has = |text: &str| warnings.iter().any(|warning| warning.contains(text));
    assert!(has("“Nowhere”, but “Lost” has none"), "{warnings:?}");
    assert!(has("“Mask” on “Mask” mixes the colors"), "{warnings:?}");
    assert!(has("“Weak” on “Weak” mixes the colors"), "{warnings:?}");
    assert!(has("color of the material “Number”"), "{warnings:?}");
    assert_eq!(warnings.len(), 4, "{warnings:?}");
    for model in imported(&test.try_convert().unwrap().glb) {
        assert_looks_as_in_blender(&model, &test);
    }
}

#[test]
#[ignore = "needs Blender"]
fn pictures_glow() {
    let test = Test::new("windows");
    let (glb, warnings) = test.convert();
    for (material, color, strength) in [
        ("House", [1.0; 3], 5.0),
        ("Dim", [0.5; 3], 1.0),
        ("Orange", [1.0, 0.5, 0.25], 4.0),
        ("Evening", [0.0; 3], 4.0),
    ] {
        let found = glb.material(material);
        assert!(found["emissiveTexture"]["index"].is_u64(), "{found}");
        let factor: Vec<f32> = serde_json::from_value(found["emissiveFactor"].clone()).unwrap();
        assert_close(&factor, &color, 1e-4, material);
        let extension = &found["extensions"]["KHR_materials_emissive_strength"];
        let found = extension["emissiveStrength"].as_f64().unwrap_or(1.0);
        assert!((found - strength).abs() < 1e-4, "{material}: {found}");
    }
    // Otherwise, all of it would glow.
    for material in ["Secret", "Noise", "Points", "Mask"] {
        let found = glb.material(material);
        assert_eq!(found.get("emissiveFactor"), None, "{material}");
        assert_eq!(found.get("emissiveTexture"), None, "{material}");
    }
    let has = |text: &str| warnings.iter().any(|warning| warning.contains(text));
    assert!(has("“secret.png” of “Secret” is outside"), "{warnings:?}");
    for material in ["Noise", "Points", "Mask"] {
        let text =
            format!("The glow of the material “{material}” on “{material}” is made by nodes");
        assert!(has(&text), "{warnings:?}");
    }
    assert_eq!(warnings.len(), 4, "{warnings:?}");
    for model in imported(&test.try_convert().unwrap().glb) {
        assert_looks_as_in_blender(&model, &test);
    }
}

#[test]
#[ignore = "needs Blender"]
fn objects_follow_others_during_their_own_actions() {
    let test = Test::new("followers");
    let (glb, warnings) = test.convert();
    assert_moves_as_in_blender(&glb, &test.truth(), |p| p.z > 2.0);
    assert_eq!(names(&glb.json["animations"]), ["rise"]);
    let [shadow, load] = &warnings[..] else {
        panic!("{warnings:?}");
    };
    assert!(
        shadow.contains("“Shadow” is moved by a constraint"),
        "{shadow}"
    );
    assert!(load.contains("“Load” doesn't move with “Lorry”"), "{load}");
}

/// What the engine can't use is reported, and the rest still works in it.
#[test]
#[ignore = "needs Blender"]
fn clothes_follow_the_bones_without_being_recorded() {
    let test = Test::new("clothes");
    let (glb, warnings) = test.convert();
    assert_moves_as_in_blender(&glb, &test.truth(), |p| p.z > 4.0);
    assert!(glb.node("Shirt").get("skin").is_some());
    let [marker] = &warnings[..] else {
        panic!("{warnings:?}");
    };
    assert!(marker.contains("marker at frame 3"), "{marker}");
    let model = model_gltf::import(&test.try_convert().unwrap().glb, &Default::default()).unwrap();
    let skeleton = model.skeleton.unwrap();
    let bones: Vec<_> = skeleton.bones.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(bones, ["Door", "spine"]);
    let animations: Vec<_> = skeleton
        .animations
        .iter()
        .map(|a| a.name.as_str())
        .collect();
    assert_eq!(animations, ["nod", "open"]);
    assert!(skeleton.animations.iter().all(|a| a.events.is_empty()));
}

#[test]
#[ignore = "needs Blender"]
fn a_long_simulation_is_refused_at_once() {
    let problem = Test::new("long").try_convert().unwrap_err();
    let expected = "The motion of “Flag” would take 513 recorded frames, but a model can have 512";
    assert_eq!(problem.message, expected);
}

/// `make.py` checks that the same file does run its scripts if it is trusted.
#[test]
#[ignore = "needs Blender"]
fn nothing_in_a_file_runs() {
    let test = Test::new("stranger");
    let (_, warnings) = test.convert();
    assert!(contents(&test.outside()).is_empty());
    let [warning] = &warnings[..] else {
        panic!("{warnings:?}");
    };
    assert!(
        warning.contains("“Trap” has a driver with Python"),
        "{warning}"
    );
}

#[test]
#[ignore = "needs Blender"]
fn libraries_are_from_the_project() {
    let test = Test::new("libraries");
    let (glb, warnings) = test.convert();
    assert_eq!(names(&glb.json["nodes"]), ["Own"]);
    assert_eq!(glb.triangles(None).len(), 2 * 12);
    let [warning] = &warnings[..] else {
        panic!("{warnings:?}");
    };
    assert!(
        warning.contains("“Foreign-kit.blend” is outside the project"),
        "{warning}"
    );
}

#[test]
#[ignore = "needs Blender"]
fn a_file_without_a_model_is_explained() {
    let test = Test::new("nothing");
    let problem = test.try_convert().unwrap_err();
    assert_eq!(
        problem.message,
        "The file shows nothing that can be a model"
    );
}

#[test]
#[ignore = "needs Blender"]
fn a_damaged_file_is_explained() {
    let test = Test::new("rig");
    let file = fs::read(&test.file).unwrap();
    for damaged in [&file[..file.len() / 3], b"BLENDER-v", b"text", b""] {
        fs::write(&test.file, damaged).unwrap();
        let problem = test.try_convert().unwrap_err();
        assert!(problem.message.contains("can't open the file"), "{problem}");
    }
    fs::remove_file(&test.file).unwrap();
    assert!(test.try_convert().is_err());
}

/// Even if the editor crashes. Its end of the pipe is closed then.
#[test]
#[ignore = "needs Blender"]
fn blender_ends_with_the_program_that_started_it() {
    let test = Test::new("flag");
    let folder = test.folder.join("result");
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/convert.py");
    let run = || {
        fs::create_dir(&folder).unwrap();
        Command::new(&test.blender.program)
            .args(["--background", "--factory-startup", "--python"])
            .args([&script, Path::new("--"), &test.file])
            .args([&test.project(), &folder])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    };
    let mut open = run();
    let _pipe = open.stdin.take();
    assert!(open.wait().unwrap().success());
    assert!(folder.join("model.glb").exists());
    fs::remove_dir_all(&folder).unwrap();
    // Waiting closes it.
    assert_eq!(run().wait().unwrap().code(), Some(1));
    assert!(!folder.exists());
}

#[test]
#[ignore = "needs Blender"]
fn blender_can_be_stopped() {
    let mut test = Test::new("nothing");
    let start = Instant::now();
    let cancel = AtomicBool::new(false);
    let problem = std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(100));
            cancel.store(true, Ordering::Relaxed);
        });
        test.blender.convert(&test.file, &test.project(), &cancel)
    });
    assert_eq!(problem.unwrap_err().message, "the conversion was cancelled");

    test.blender.time_limit = Duration::from_millis(100);
    let problem = test.try_convert().unwrap_err();
    assert!(problem.message.contains("not done after"), "{problem}");
    assert!(start.elapsed() < Duration::from_secs(10));
}
