// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where the scripts come from.

use crate::{ItemScripts, Times};
use content::Maps;
use project::is_from_package;
use script_api::{Languages, MAX_SOURCE_BYTES};
use std::collections::BTreeSet;

/// Loads the item scripts of a project and its packages. One with a mistake is left out,
/// which the errors and the log explain. `actions` are those of [`ItemScripts::new`]. No
/// mistake that this finds depends on them.
pub fn load(
    maps: &Maps,
    languages: &Languages,
    actions: &[String],
) -> (ItemScripts, Vec<project::Error>) {
    let Some(project) = &maps.project else {
        return Default::default();
    };
    let (mut files, errors) = project.read_item_scripts(MAX_SOURCE_BYTES);
    // The project's own take the place of those in packages, whatever their language.
    let own = files.iter().filter(|(file, _)| !is_from_package(file));
    let own: BTreeSet<String> = own.map(|(file, _)| item_of(file).into()).collect();
    files.retain(|(file, _)| !is_from_package(file) || !own.contains(item_of(file)));
    let (scripts, mistakes) = ItemScripts::new(files, languages, actions, Times::default());
    (scripts, content::left_out_scripts(errors, mistakes))
}

/// The name of a file, without its folder and its ending.
pub(crate) fn item_of(file: &str) -> &str {
    let (_, name) = file.rsplit_once('/').unwrap_or(("", file));
    name.rsplit_once('.').map_or(name, |(item, _)| item)
}
