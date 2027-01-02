// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which texts of a project a map needs, for `list-files` and the panel "Files".

use std::collections::{BTreeMap, BTreeSet};

use commands::{Context, Error};
use editor_api::map_scripts;
use item_scripts::item_of;
use map_api::Map;
use menus::Needed;
use project::{Project, ProjectSettings, SettingsFile, split_package};
use script_api::MAX_SOURCE_BYTES;
use view_scripts::ViewScripts;
use world::EntityTypes;

use crate::maps::load_parts;
use crate::names::quoted;
use crate::scripts::read_map;

/// The same as [`used_files`], for a map that has not been read yet.
pub fn find_used_files(context: &Context, folder: &str, name: &str) -> Result<Vec<String>, Error> {
    let (maps, mut registry) = load_parts(context, Some(folder))?;
    let format = registry.take().map_err(Error::failed)?;
    let map = read_map(&maps, format, folder, name)?;
    let (view_scripts, _) = view_scripts::load(&maps, Some(name), registry.slot());
    let (types, _) = maps.entity_types(&mut registry);
    let Some(project) = &maps.project else {
        return Ok(Vec::new());
    };
    let files = used_files(project, name, &map, &types, &view_scripts);
    Ok(files.map_err(|error| error.inside(folder))?)
}

/// Those of `Project::text_files` that the map called `name` needs, sorted. Scripts can put
/// names together, so not all can be found. What has mistakes can be missing too.
pub fn used_files(
    project: &Project,
    name: &str,
    map: &Map,
    types: &EntityTypes,
    view_scripts: &ViewScripts,
) -> Result<Vec<String>, project::Error> {
    let mut used = scripts(project, map, types);
    used.extend(
        view_scripts
            .files()
            .map(|file| split_package(file).1.into()),
    );
    used.extend(menus(project, name));
    let controls = project.settings.play(name).controls;
    used.extend(controls.map(|name| format!("controls/{}.toml", &*name)));
    let textures = map.textures.iter().chain(&map.backdrop.texture);
    used.extend(textures.map(|name| format!("materials/{name}.toml")));

    // Scripts can play a sound on any surface.
    let for_all = ["texts/", "surfaces/"];
    let is_always_used = |file: &str| {
        [ProjectSettings::FILE, "settings.toml"].contains(&file)
            || for_all.iter().any(|folder| file.starts_with(folder))
    };
    let files = project.text_files()?.into_keys();
    let files = files.map(|file| file.to_string());
    Ok(files
        .filter(|file| is_always_used(file) || used.contains(file))
        .collect())
}

/// The scripts of its entities and items, and those of what these scripts name.
fn scripts(project: &Project, map: &Map, types: &EntityTypes) -> BTreeSet<String> {
    let (mut sources, _) = project.read_scripts(MAX_SOURCE_BYTES);
    let (items, _) = project.read_item_scripts(MAX_SOURCE_BYTES);
    // What scripts call each entity type and item, with its file.
    let scripted = types.iter().filter_map(|t| Some((t.name(), t.script()?)));
    let named: Vec<(&str, &str)> = scripted
        .chain(items.iter().map(|(file, _)| (item_of(file), &**file)))
        .collect();

    let values = map.entities.iter().flat_map(|entity| &entity.properties);
    let values = values.filter(|(property, _)| property != "name");
    let values: BTreeSet<&str> = values.map(|(_, value)| &**value).collect();
    let in_map = items.iter().map(|(file, _)| &**file);
    let in_map = in_map.filter(|file| values.contains(item_of(file)));
    let mut left: Vec<&str> = in_map.collect();
    left.extend(map_scripts(types, map).iter().map(|script| script.file));

    sources.extend(items.iter().cloned());
    let sources: BTreeMap<String, String> = sources.into_iter().collect();
    let mut used = BTreeSet::new();
    while let Some(file) = left.pop() {
        if !used.insert(file) {
            continue;
        }
        let lines = sources.get(file).into_iter().flat_map(|text| text.lines());
        let words: BTreeSet<&str> = lines.flat_map(quoted).collect();
        let more = named.iter().filter(|(name, _)| words.contains(name));
        left.extend(more.map(|(_, file)| file));
    }
    let used = used.into_iter().map(|file| split_package(file).1.into());
    used.collect()
}

/// Those that the settings choose for the map, and those that these open.
fn menus(project: &Project, map: &str) -> BTreeSet<String> {
    let (menus, _) = menus::load(Some(project));
    let play = project.settings.play(map);
    let first = [
        &project.settings.start_menu,
        &play.pause_menu,
        &play.loading_menu,
    ];
    let mut left: Vec<&str> = first.into_iter().flatten().map(|name| &**name).collect();
    let mut used = BTreeSet::new();
    while let Some(name) = left.pop() {
        // One with a mistake is used all the same.
        if let (true, Some(menu)) = (used.insert(name), menus.get(name)) {
            left.extend(
                menu.needs()
                    .into_iter()
                    .filter_map(|(_, needed)| match needed {
                        Needed::Menu(name) => Some(name),
                        _ => None,
                    }),
            );
        }
    }
    let used = used.into_iter().map(|name| format!("menus/{name}.toml"));
    used.collect()
}
