// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

mod scripts;

use modules::{Info, Module, RegisterError, Registry, assemble};
use script_api::{Functions, Languages, Limits, Problem};
use script_checks::check;
use script_toy::ToyModule;
use scripts::SCRIPTS;
use std::time::Duration;

#[test]
fn it_passes_the_shared_checks() {
    check(&ToyModule, &SCRIPTS);
}

/// The same language from another module.
struct Copied;

impl Module for Copied {
    fn info(&self) -> Info {
        Info {
            name: "copied",
            ..ToyModule.info()
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        ToyModule.register(registry)
    }
}

#[test]
fn two_languages_cannot_read_the_same_files() {
    let error = assemble(&[&ToyModule, &Copied]).err().unwrap();
    assert_eq!(
        error.to_string(),
        "module `copied` failed to register: Toy and Toy both read files that end with .toy"
    );
}

#[test]
fn the_file_ending_chooses_the_language() {
    let languages: Languages = assemble(&[&ToyModule]).unwrap().take().unwrap();
    let functions = Functions::<()>::default();
    let limits = Limits {
        time: Duration::from_secs(1),
        memory: 1000,
    };
    let load = |file| languages.load(file, "", limits, &mut functions.on(&mut ()));
    assert!(load("scripts/door.toy").is_ok());
    for file in ["scripts/door.wasm", "scripts/door", "toy", "door.toy.txt"] {
        let error = load(file).err().unwrap();
        assert_eq!(error.problem, Problem::UnknownLanguage);
        assert_eq!(error.file, file);
    }
}
