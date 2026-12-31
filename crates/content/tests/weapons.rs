// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The weapons in the folder of a project.

use content::Maps;
use project::{Error, FolderName, Line, NewProject};
use std::fs;

#[test]
fn a_mistake_leaves_out_only_that_weapon() {
    let parent = std::env::temp_dir().join(format!("isotope-weapons-{}", std::process::id()));
    fs::create_dir(&parent).unwrap();
    let line = |text| Line::new(text).unwrap();
    let new = NewProject {
        folder: FolderName::new("game").unwrap(),
        name: line("Game"),
        author: line("Ada"),
        license: line("MIT"),
    };
    project::create(&parent, &new).unwrap();
    let folder = parent.join("game");
    let good = b"kind = \"melee\"\nmodel = \"bar\"";
    for (name, text) in [
        ("crowbar.toml", &good[..]),
        ("Crowbar 2.toml", good),
        ("notes.txt", good),
        ("broken.toml", b"kind = \"melee\"\nmodel = \"../x\""),
        ("huge.toml", &[b'#'; 64 * 1024 + 1]),
    ] {
        fs::write(folder.join("weapons").join(name), text).unwrap();
    }
    let project = Some(project::open(&folder, &[]).unwrap());
    let (weapons, errors) = Maps { project }.weapons();
    assert_eq!(weapons.keys().collect::<Vec<_>>(), ["crowbar"]);
    assert_eq!(weapons["crowbar"].model.name(), "bar");
    let places: Vec<_> = errors.iter().map(|e| (e.file.as_str(), e.line)).collect();
    let expected = [
        ("weapons/huge.toml", None),
        ("weapons/Crowbar 2.toml", None),
        ("weapons/broken.toml", Some(2)),
        ("weapons/notes.txt", None),
    ];
    assert_eq!(
        places,
        expected,
        "{:?}",
        errors.iter().map(Error::to_string)
    );
    fs::remove_dir_all(parent).unwrap();
}
