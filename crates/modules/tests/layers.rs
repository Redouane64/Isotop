// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Enforces the dependency rules in `docs/architecture.md` for every crate.
//! Each crate names its layer in its own `Cargo.toml`.

use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::process::Command;

/// A layer, and the layers its crates may depend on.
#[rustfmt::skip]
const RULES: &[(&str, &[&str])] = &[
    ("core",      &["core"]),
    ("interface", &["interface"]),
    ("rules",     &["rules", "core"]),
    ("view",      &["view", "rules", "interface", "core"]),
    ("backend",   &["interface", "core"]),
    ("program",   &["backend", "view", "rules", "interface", "core"]),
];

/// Tests may use any crate, so dev-dependencies are not checked.
fn problems(metadata: &Value) -> Vec<String> {
    let packages = metadata["packages"].as_array().unwrap();
    let layer_of = |name: &Value| {
        let package = packages.iter().find(|p| p["name"] == *name)?;
        package["metadata"]["isotope"]["layer"].as_str()
    };
    let mut problems = Vec::new();
    for package in packages {
        let name = &package["name"];
        let layer = layer_of(name);
        let Some((layer, allowed)) = RULES.iter().find(|(l, _)| Some(*l) == layer) else {
            let layers: Vec<_> = RULES.iter().map(|(l, _)| *l).collect();
            problems.push(format!(
                "{name} needs `layer` under [package.metadata.isotope], one of {layers:?}"
            ));
            continue;
        };
        for dependency in package["dependencies"].as_array().unwrap() {
            // Only crates from this repository have no source.
            if !dependency["source"].is_null() || dependency["kind"] == "dev" {
                continue;
            }
            let needed = layer_of(&dependency["name"]).unwrap_or("unclassified");
            if !allowed.contains(&needed) {
                problems.push(format!(
                    "{name} ({layer}) must not depend on {} ({needed})",
                    dependency["name"]
                ));
            }
        }
    }
    problems
}

/// Everything from this repository that can end up inside a crate, with the
/// features that are off as well.
fn contents(metadata: &Value, name: &str) -> BTreeSet<String> {
    let packages = metadata["packages"].as_array().unwrap();
    let mut found = BTreeSet::new();
    let mut left = vec![name.to_string()];
    while let Some(name) = left.pop() {
        let package = packages.iter().find(|p| p["name"] == name.as_str());
        let package = package.unwrap_or_else(|| panic!("there is no crate {name}"));
        for dependency in package["dependencies"].as_array().unwrap() {
            let own = dependency["source"].is_null() && dependency["kind"] != "dev";
            let name = dependency["name"].as_str().unwrap();
            if own && found.insert(name.into()) {
                left.push(name.into());
            }
        }
    }
    found
}

/// The way in for coding agents, and egui with the panels that use it. Exported
/// games are `isotope_game` as well.
#[test]
fn only_the_editor_contains_mcp_and_panels() {
    let metadata = metadata();
    for name in ["mcp", "editor_api"] {
        let contains = |program| contents(&metadata, program).contains(name);
        assert!(contains("isotope_editor"), "{name}");
        assert!(!contains("isotope_game"), "{name}");
        assert!(!contains("isotope_server"), "{name}");
    }
}

#[test]
fn the_server_contains_no_audio() {
    let contents = contents(&metadata(), "isotope_server");
    assert!(contents.contains("game_server"));
    let audio: Vec<_> = contents.iter().filter(|c| c.contains("audio")).collect();
    assert!(audio.is_empty(), "{audio:?}");
}

fn metadata() -> Value {
    let out = Command::new(env!("CARGO"))
        .args(["metadata", "--offline", "--no-deps", "--format-version=1"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn every_crate_follows_the_dependency_rules() {
    let metadata = metadata();
    let packages = metadata["packages"].as_array().unwrap();
    assert!(packages.iter().any(|p| p["name"] == "isotope_editor"));

    let problems = problems(&metadata);
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

fn package(name: &str, layer: &str, dependencies: Value) -> Value {
    json!({
        "name": name,
        "metadata": { "isotope": { "layer": layer } },
        "dependencies": dependencies,
    })
}

#[test]
fn a_forbidden_dependency_is_reported() {
    let gl = package("render_gl", "backend", json!([]));
    let check = |kind: Value, source: Value| {
        let dependency = json!({ "name": "render_gl", "kind": kind, "source": source });
        let game = package("game", "rules", json!([dependency]));
        problems(&json!({ "packages": [game, gl] }))
    };
    let expected = [r#""game" (rules) must not depend on "render_gl" (backend)"#];
    assert_eq!(check(Value::Null, Value::Null), expected);
    assert_eq!(check(json!("build"), Value::Null), expected);
    assert!(check(json!("dev"), Value::Null).is_empty());
    assert!(check(Value::Null, json!("registry+https://example.com")).is_empty());
}

#[test]
fn a_program_must_not_depend_on_another() {
    let editor = package("editor", "program", json!([]));
    let game = package("game", "program", json!([{ "name": "editor" }]));
    let expected = [r#""game" (program) must not depend on "editor" (program)"#];
    assert_eq!(problems(&json!({ "packages": [game, editor] })), expected);
}

#[test]
fn a_crate_without_a_known_layer_is_reported() {
    let unclassified = json!({ "name": "new", "metadata": null, "dependencies": [] });
    for new in [unclassified, package("new", "misspelled", json!([]))] {
        let found = problems(&json!({ "packages": [new] }));
        assert_eq!(found.len(), 1);
        assert!(found[0].starts_with(r#""new" needs `layer`"#));
    }
}
