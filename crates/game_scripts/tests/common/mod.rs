// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use game_scripts::{File, register};
use modules::assemble;
use script_luau::LuauModule;
use script_toy::ToyModule;
use world::EntityTypes;

/// The types of the engine and of these scripts, and what is wrong with them.
pub fn types(scripts: &[(&str, &str)]) -> (EntityTypes, Vec<String>) {
    let modules: [&dyn modules::Module; 3] =
        [&mechanisms::MechanismsModule, &LuauModule, &ToyModule];
    let mut registry = assemble(&modules).unwrap();
    let mut types = registry.take().unwrap();
    let files = scripts.iter().map(|(name, source)| File {
        name: name.to_string(),
        source: source.to_string(),
    });
    let errors = register(files.collect(), registry.take().unwrap(), &mut types);
    (types, errors.iter().map(|e| e.to_string()).collect())
}
