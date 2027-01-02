// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Imports Blender files with the real program.

mod agent;

use agent::Agent;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

const IMPORT: [&str; 3] = ["import-models", "--folder", "game"];

/// `blender` goes into machine.toml.
fn agent(test: &str, blender: &Path) -> Agent {
    let agent = Agent::new(test);
    agent.create_game();
    fs::create_dir_all(agent.0.join("game/models")).unwrap();
    // Where Linux, macOS and Windows keep it.
    for folder in ["isotope", "Library/Application Support/Isotope", "Isotope"] {
        let folder = agent.0.join("settings").join(folder);
        fs::create_dir_all(&folder).unwrap();
        let text = format!("blender = '{}'", blender.display());
        fs::write(folder.join("machine.toml"), text).unwrap();
    }
    agent
}

fn warnings(agent: &Agent) -> Vec<Value> {
    let checked = agent.done(&["check-project", "--folder", "game"]);
    let warnings = checked["warnings"].as_array().unwrap().iter();
    warnings.map(|warning| warning["file"].clone()).collect()
}

#[test]
fn each_file_has_its_own_result() {
    let missing = std::env::temp_dir().join("no-blender-here");
    let agent = agent("import", &missing);
    let models = agent.0.join("game/models");
    for file in ["chair.blend", "chair.blend1", "drum.blend"] {
        fs::write(models.join(file), "not read").unwrap();
    }
    let drum = include_bytes!("../../../test-files/models/drum.glb");
    fs::write(models.join("drum.glb"), drum).unwrap();
    assert_eq!(warnings(&agent), ["game/models/chair.blend"]);

    let changed = |ago: u64| {
        for file in ["chair.blend", "drum.blend"] {
            let file = fs::File::options().write(true).open(models.join(file));
            let time = std::time::SystemTime::now() - std::time::Duration::from_secs(ago);
            file.unwrap().set_modified(time).unwrap();
        }
    };
    // Someone may still be writing them, unless the file is named. The check above
    // may have taken long.
    changed(0);
    let result = agent.done(&IMPORT);
    assert_eq!(result["models"][0]["state"], "skipped", "{result}");
    assert_eq!(result["models"][1]["state"], "skipped", "{result}");
    let named = agent.done(&[&IMPORT[..], &["--model", "models/chair.blend"]].concat());
    assert_eq!(named["models"][0]["state"], "failed", "{named}");
    changed(60);

    let result = agent.done(&IMPORT);
    let [chair, own] = result["models"].as_array().unwrap().as_slice() else {
        panic!("{result}");
    };
    assert_eq!(chair["model"], "models/chair.blend");
    assert_eq!(chair["state"], "failed");
    let problem = chair["problem"]["message"].as_str().unwrap();
    assert!(problem.contains("no-blender-here"), "{problem}");
    assert!(chair["problem"]["fix"].is_string());
    assert_eq!(own["state"], "exported_by_hand");
    assert_eq!(fs::read(models.join("drum.glb")).unwrap(), drum);

    let only = agent.done(&[&IMPORT[..], &["--model", "models/drum.blend"]].concat());
    assert_eq!(only["models"], json!([own]));
    let (code, _) = agent.json(&[&IMPORT[..], &["--model", "models/drum.glb"]].concat());
    assert_eq!(code, 2);
}

/// `ISOTOPE_BLENDER` names another program than the one that is found.
#[test]
#[ignore = "needs Blender"]
fn a_saved_file_becomes_a_model_that_fits_its_limits() {
    let program = std::env::var_os("ISOTOPE_BLENDER").map(PathBuf::from);
    let blender = blender::find(program.as_deref(), &AtomicBool::new(false))
        .unwrap()
        .program;
    let agent = agent("import-real", &blender);
    let settings = agent.0.join("game/isotope.toml");
    let text = fs::read_to_string(&settings).unwrap();
    let text = text + "\n[model_types]\n\"models/guard.glb\" = \"character\"\n";
    fs::write(&settings, text).unwrap();
    let models = agent.0.join("game/models");
    let make = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/import/make.py");
    let save = |actions: &[&str]| {
        let output = Command::new(&blender)
            .args(["--background", "--factory-startup"])
            .args(["--python-exit-code", "1", "--python"])
            .args([&make, Path::new("--"), &models.join("guard.blend")])
            .args(actions)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{text}{errors}");
    };
    let import = || agent.done(&IMPORT)["models"][0].clone();
    let animations = |imported: &Value| {
        let list = imported["made"]["animations"].as_array().unwrap().iter();
        let mut names: Vec<_> = list.map(|a| a["name"].as_str().unwrap().into()).collect();
        names.sort();
        names
    };

    save(&["nod"]);
    let imported = import();
    assert_eq!(imported["state"], "imported", "{imported}");
    let made = &imported["made"];
    assert_eq!(made["output"], "models/guard.glb");
    assert_eq!(made["model_type"], "character");
    assert_eq!(made["warnings"], json!([]));
    assert_eq!(made["before"]["triangles"], 2 * 80 * 59);
    let triangles = made["after"]["triangles"].as_u64().unwrap();
    assert!((4500..=5000).contains(&triangles), "{made}");
    let first: Vec<String> = animations(&imported);
    assert!(first.contains(&"nod".into()), "{first:?}");
    let model = fs::read(models.join("guard.glb")).unwrap();
    let mut importers = modules::assemble(&[&texture_png::PngModule]).unwrap();
    let model = model_gltf::import(&model, &importers.take().unwrap()).unwrap();
    assert_eq!(model.triangles() as u64, triangles);
    let skeleton = model.skeleton.unwrap();
    assert!(skeleton.bones.iter().any(|bone| bone.name == "head"));
    assert_eq!(skeleton.shapes[0].name, "smile");
    assert!(model.meshes.iter().any(|mesh| !mesh.shapes[0].is_empty()));

    assert_eq!(import()["state"], "up_to_date");
    save(&["nod", "look_up"]);
    assert_eq!(warnings(&agent), ["game/models/guard.blend"]);
    let imported = import();
    assert_eq!(imported["state"], "imported", "{imported}");
    let second = animations(&imported);
    assert_eq!(second.len(), first.len() + 1, "{second:?}");
    assert!(second.contains(&"look_up".into()), "{second:?}");
    assert_eq!(import()["state"], "up_to_date");
    assert_eq!(warnings(&agent), [""; 0]);
}
