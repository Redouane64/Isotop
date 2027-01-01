// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A scripting language can only be replaced if nothing but its own module
//! names it.

use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::Command;

/// The crate of each language, whether it exists yet or not, and the words that
/// no other crate may use.
const LANGUAGES: &[(&str, &[&str])] = &[
    ("script_luau", &["luau", "lua", "mlua"]),
    ("script_toy", &["toy"]),
];

/// Needs the interface without being a language: it runs any of them elsewhere.
const BARRIER: &str = "script_process";

/// `evaluate` has no language in it, `LuauModule` and `load_lua` have.
fn words(text: &str) -> impl Iterator<Item = String> {
    let mut words = vec![String::new()];
    let mut after_small = false;
    for c in text.chars() {
        if !c.is_ascii_alphabetic() || (after_small && c.is_ascii_uppercase()) {
            words.push(String::new());
        }
        if c.is_ascii_alphabetic() {
            words.last_mut().unwrap().push(c.to_ascii_lowercase());
        }
        after_small = c.is_ascii_lowercase();
    }
    words.into_iter().filter(|word| !word.is_empty())
}

/// The languages that a crate names without being allowed to.
fn named(crate_name: &str, layer: &str, text: &str) -> Vec<&'static str> {
    let others = LANGUAGES.iter().filter(|(own, _)| *own != crate_name);
    let named = others.filter(|(language, forbidden)| {
        let mut text = text.to_string();
        if layer == "program" {
            // Programs choose modules, and this is how they name one, and the
            // Cargo feature that leaves it out.
            let word = language.strip_prefix("script_").unwrap();
            let module = format!("{}{}Module", word[..1].to_uppercase(), &word[1..]);
            text = text.replace(&format!("{language}::{module}"), "");
            text = text.replace(&format!("feature = \"{word}\""), "");
        }
        words(&text).any(|word| forbidden.contains(&word.as_str()))
    });
    named.map(|(language, _)| *language).collect()
}

fn source(directory: &Path) -> String {
    let mut text = String::new();
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            text += &source(&path);
        } else if path.extension().is_some_and(|ending| ending == "rs") {
            text += &fs::read_to_string(path).unwrap();
        }
    }
    text
}

fn packages() -> Vec<Value> {
    let out = Command::new(env!("CARGO"))
        .args(["metadata", "--offline", "--no-deps", "--format-version=1"])
        .output()
        .unwrap();
    let mut metadata: Value = serde_json::from_slice(&out.stdout).unwrap();
    metadata["packages"].take().as_array().unwrap().clone()
}

/// Names of what a crate needs, except for its tests.
fn dependencies(package: &Value) -> Vec<&str> {
    let all = package["dependencies"].as_array().unwrap().iter();
    let needed = all.filter(|dependency| dependency["kind"] != "dev");
    needed.map(|d| d["name"].as_str().unwrap()).collect()
}

#[test]
fn only_its_own_module_names_a_language() {
    let packages = packages();
    assert!(packages.iter().any(|p| p["name"] == "script_toy"));
    for package in &packages {
        let name = package["name"].as_str().unwrap();
        let layer = package["metadata"]["isotope"]["layer"].as_str().unwrap();
        let folder = Path::new(package["manifest_path"].as_str().unwrap()).parent();
        let mut text = source(&folder.unwrap().join("src"));
        for dependency in dependencies(package) {
            let chosen = LANGUAGES
                .iter()
                .any(|(language, _)| *language == dependency);
            // `layers.rs` checks who may depend on a module.
            if !chosen {
                text += &format!(" {dependency}");
            }
        }
        let named = named(name, layer, &text);
        assert!(named.is_empty(), "{name} must not name {named:?}");
    }
}

#[test]
fn every_language_is_known_here() {
    for package in &packages() {
        let backend = package["metadata"]["isotope"]["layer"] == "backend";
        if backend && package["name"] != BARRIER && dependencies(package).contains(&"script_api") {
            let known = LANGUAGES.iter().any(|(name, _)| package["name"] == *name);
            assert!(known, "add {} to LANGUAGES", package["name"]);
        }
    }
}

#[test]
fn no_program_contains_the_language_for_tests() {
    for package in &packages() {
        assert!(!dependencies(package).contains(&"script_toy"));
    }
}

#[test]
fn a_named_language_is_found() {
    let luau = ["script_luau"];
    for text in ["door.luau", "a Lua table", "LuauError", "mlua", "is_lua()"] {
        assert_eq!(named("game_server", "rules", text), luau, "{text}");
        assert!(named("script_luau", "backend", text).is_empty());
    }
    assert!(named("game_server", "rules", "evaluate(value)").is_empty());

    let choice = r#"#[cfg(feature = "luau")] &script_luau::LuauModule,"#;
    assert!(named("isotope_game", "program", choice).is_empty());
    assert_eq!(named("game_server", "rules", choice), luau);
    assert_eq!(
        named("isotope_game", "program", "script_luau::version()"),
        luau
    );
}
