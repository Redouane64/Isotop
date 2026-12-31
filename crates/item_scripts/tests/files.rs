// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The item scripts in the folder of a project and in its packages.

use assets::Embedded;
use content::Maps;
use item_scripts::ItemScripts;
use project::{Error, FolderName, MAX_ITEM_SCRIPTS, UsedPackage};
use script_api::Languages;

type Files = Vec<(String, String)>;

fn embedded(files: Files) -> Box<Embedded> {
    let leak = |text: String| -> &'static str { text.leak() };
    let files = files.into_iter();
    let files = files.map(|(name, text)| (leak(name), leak(text).as_bytes()));
    Box::new(Embedded(files.collect::<Vec<_>>().leak()))
}

fn load(mut own: Files, packages: Vec<(&str, Files)>) -> (ItemScripts, Vec<String>) {
    let settings = "format = 1\nname = 'Game'\nversion = '0.1.0'\nauthor = 'Ada'\n\
        license = 'MIT'\nstart_map = 'maps/start.map'\nmodules = []\n";
    own.push(("isotope.toml".into(), settings.into()));
    own.push(("maps/start.map".into(), "never read here".into()));
    let packages = packages.into_iter().map(|(name, files)| UsedPackage {
        name: FolderName::new(name).unwrap(),
        modules: Vec::new(),
        files: embedded(files),
    });
    let project = project::open_from(embedded(own), packages.collect(), &[]).unwrap();
    let maps = Maps {
        project: Some(project),
    };
    let modules: &[&dyn modules::Module] = &[&script_luau::LuauModule, &script_toy::ToyModule];
    let mut registry = modules::assemble(modules).unwrap();
    let (scripts, errors) = item_scripts::load(&maps, registry.slot::<Languages>(), &[]);
    (scripts, errors.iter().map(Error::to_string).collect())
}

/// A script in the folder, whose state has this name.
fn script(file: &str, state: &str) -> (String, String) {
    let source = match file.ends_with(".toy") {
        true => format!("state \"{state}\" 0\nfunction step now\nend"),
        false => format!("state('{state}', 0) function step(now) end"),
    };
    (format!("item-scripts/{file}"), source)
}

#[test]
fn a_project_and_its_packages_have_item_scripts() {
    let own = vec![script("torch.luau", "own"), script("key.toy", "own")];
    let tools = vec![
        script("torch.luau", "other"),
        script("key.luau", "other"),
        script("rod.luau", "other"),
    ];
    let (scripts, errors) = load(own, vec![("tools", tools)]);
    assert_eq!(errors, [""; 0]);
    assert_eq!(scripts.state_names("torch"), ["own"]);
    // Whatever language it is in.
    assert_eq!(scripts.state_names("key"), ["own"]);
    assert_eq!(scripts.state_names("rod"), ["other"]);
    assert!(scripts.start("lamp", 0, 0).is_none());
}

#[test]
fn a_file_needs_the_name_of_an_item_that_has_no_other_script() {
    let long = format!("{}.luau", "a".repeat(33));
    let names = ["Torch.luau", "a key.luau", &long];
    let mut own = Vec::from(names.map(|name| script(name, "a")));
    own.push(script("lamp.luau", "a"));
    own.push(script("lamp.toy", "b"));
    let (scripts, errors) = load(own, Vec::new());
    assert_eq!(errors.len(), 4, "{errors:?}");
    for name in names {
        let start = format!("item-scripts/{name}: the name of an item needs small letters");
        assert!(errors.iter().any(|e| e.starts_with(&start)), "{errors:?}");
    }
    let twice = "item-scripts/lamp.toy: `lamp` already has the script item-scripts/lamp.luau";
    assert_eq!(errors.last().unwrap(), twice);
    assert_eq!(scripts.state_names("lamp"), ["a"]);
}

#[test]
fn a_project_can_have_64_item_scripts_with_those_of_its_packages() {
    let many = |count| Vec::from_iter((0..count).map(|i| script(&format!("{i}.luau"), "a")));
    let (scripts, errors) = load(many(MAX_ITEM_SCRIPTS), Vec::new());
    assert_eq!(errors, [""; 0]);
    assert!(scripts.start("63", 0, 0).is_some());

    let tools = vec![script("torch.luau", "a")];
    let (scripts, errors) = load(many(MAX_ITEM_SCRIPTS), vec![("tools", tools)]);
    assert_eq!(errors.len(), 1);
    let file = "packages/tools.package/item-scripts: a project can have 64 files there";
    assert!(errors[0].starts_with(file), "{errors:?}");
    assert!(scripts.start("63", 0, 0).is_some() && scripts.start("torch", 0, 0).is_none());

    let (scripts, errors) = load(many(MAX_ITEM_SCRIPTS + 1), Vec::new());
    assert_eq!(errors, ["item-scripts: has more than 64 files"]);
    assert!(scripts.start("0", 0, 0).is_none());
}
