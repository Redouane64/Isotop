// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The scripts in the folder of a project.

use content::Maps;
use modules::{Module, assemble};
use project::{Error, FolderName, Line, NewProject, Project};
use std::fs;
use world::EntityTypes;

fn entity_types(project: Project, modules: &[&dyn Module]) -> (EntityTypes, Vec<Error>) {
    let project = Some(project);
    Maps { project }.entity_types(&mut assemble(modules).unwrap())
}

#[test]
fn a_project_defines_types_in_its_folder() {
    let parent = std::env::temp_dir().join(format!("isotope-scripts-{}", std::process::id()));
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
    let open = || project::open(&folder, &[]).unwrap();
    let toy: &[&dyn Module] = &[&script_toy::ToyModule];
    let scripts = folder.join("scripts");
    fs::remove_dir(&scripts).unwrap();
    assert!(entity_types(open(), toy).1.is_empty());

    fs::create_dir(&scripts).unwrap();
    let write = |name: &str, text: &[u8]| fs::write(scripts.join(name), text).unwrap();
    write("bell.toy", b"entity_type \"bell\" \"Rings\"");
    write("broken.toy", b"entity_type \"broken\" \"x\"\nfail oh no");
    write("latin.toy", b"# caf\xe9");
    write("huge.toy", &[b'#'; script_api::MAX_SOURCE_BYTES + 1]);
    write(".hidden", b"");
    fs::create_dir(scripts.join("more")).unwrap();
    let (types, errors) = entity_types(open(), toy);
    let names: Vec<_> = types.iter().map(|t| t.name()).collect();
    assert_eq!(names, ["bell"]);
    let errors: Vec<_> = errors.iter().map(Error::to_string).collect();
    assert_eq!(
        errors,
        [
            "scripts/huge.toy: is larger than 262144 bytes",
            "scripts/latin.toy: is not text in UTF-8",
            "scripts/more: is not a file",
            "scripts/broken.toy, line 2: oh no",
        ]
    );

    // A program without the language says so.
    let (types, errors) = entity_types(open(), &[]);
    assert_eq!(types.iter().count(), 0);
    assert!(errors.iter().any(|e| e.file == "scripts/bell.toy"));

    for i in 0..project::MAX_SCRIPTS {
        write(&format!("{i}.toy"), b"");
    }
    let (types, errors) = entity_types(open(), toy);
    assert_eq!(types.iter().count(), 0);
    let errors: Vec<_> = errors.iter().map(Error::to_string).collect();
    assert_eq!(errors, ["scripts: has more than 256 files"]);
    fs::remove_dir_all(parent).unwrap();
}
