// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

// Not every test reads the log.
#[allow(dead_code)]
pub mod log;

use game_scripts::{File, Times, register};
use modules::assemble;
use script_luau::LuauModule;
use script_toy::ToyModule;
use std::time::Duration;
use world::EntityTypes;

/// Far more than any script here needs, even on a busy computer.
pub const LONG: Duration = Duration::from_secs(20);

/// The types of the engine and of these scripts, and what is wrong with them.
pub fn types(scripts: &[(&str, &str)], times: Times) -> (EntityTypes, Vec<String>) {
    let modules: [&dyn modules::Module; 4] = [
        &mechanisms::MechanismsModule,
        &pushables::PushablesModule,
        &LuauModule,
        &ToyModule,
    ];
    let mut registry = assemble(&modules).unwrap();
    let mut types = registry.take().unwrap();
    let files = scripts.iter().map(|(name, source)| File {
        name: name.to_string(),
        source: source.to_string(),
        is_replaceable: name.starts_with("packages/"),
    });
    let errors = register(files.collect(), registry.take().unwrap(), times, &mut types);
    (types, errors.iter().map(|e| e.to_string()).collect())
}
