// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which files the maps, groups, materials and models of a project name, for
//! `check-project`, `remove-package` and `list-assets`.

use std::collections::BTreeSet;

use animations::{AnimationSet, Look, PLAYER_MODEL};
use assets::{Asset, Assets, Material, Name, Source, Surface};
use audio_api::MusicFormats;
use commands::Error;
use content::{Maps, OWN_TEXTURES};
use controls::Controls;
use map_api::{Brush, Format, Map};
use menus::Needed;
use project::{GroupPath, MAX_SETTINGS_BYTES, Project, ProjectSettings, SettingsFile, Uses};
use script_api::{Languages, MAX_SOURCE_BYTES};
use settings::{GameSettings, Settings};
use ui::Face;

use crate::groups::read_group;
use crate::packs::mistake_in;
use crate::script_names;

/// Far more than a folder needs.
pub const MAX_FILES: usize = 10_000;

pub fn find_uses(project: Project) -> Result<Uses, Error> {
    let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
    let format = registry.take().map_err(Error::failed)?;
    let mut uses = Uses::default();
    let mut files_in = |folder: &str, ending: &str| match project.names_in(folder, MAX_FILES) {
        Ok(mut names) => {
            names.retain(|name| name.ends_with(ending));
            names
        }
        Err(message) => {
            uses.mistakes.push(project::Error {
                file: folder.into(),
                line: None,
                message,
                fix: None,
            });
            Vec::new()
        }
    };
    let materials = files_in("materials", ".toml");
    let surfaces = files_in("surfaces", ".toml");
    let controls = files_in("controls", ".toml");
    let animations = files_in("models", ".animations.toml");
    let map_names = project.map_names();
    let groups = files_in("groups", ".group").into_iter();
    let groups = groups.filter_map(|file| {
        let group = read_group(&project, &GroupPath::new(&file)?, format);
        Some((file, group))
    });
    let groups: Vec<_> = groups.collect();
    let maps = Maps {
        project: Some(project),
    };
    let assets = maps.assets(registry.take().unwrap_or_default());

    match map_names {
        Ok(names) => {
            for file in names {
                let read = in_map(&mut uses, &maps, &assets, format, &file);
                uses.mistakes.extend(read.err());
            }
        }
        Err(error) => uses.mistakes.push(error),
    }
    for (file, group) in groups {
        match group {
            Ok(group) => in_lines(&mut uses, &assets, &file, group.map()),
            Err(error) => uses.mistakes.push(error),
        }
    }
    for file in materials {
        let material = assets.load::<Material>(&file);
        match material.problem() {
            Some(error) => uses.mistakes.push(mistake_in(&file, error)),
            None => {
                let material = material.get();
                uses.add(&file, None, format!("textures/{}.png", material.texture));
                if let Some(surface) = &material.surface {
                    uses.add(&file, None, format!("surfaces/{surface}.toml"));
                }
            }
        }
    }
    for file in surfaces {
        let surface = assets.load::<Surface>(&file);
        match surface.problem() {
            Some(error) => uses.mistakes.push(mistake_in(&file, error)),
            None => {
                for sound in surface.get().sounds.values() {
                    uses.add(&file, None, format!("sounds/{sound}.wav"));
                }
            }
        }
    }
    for file in animations {
        let read = in_animations(&mut uses, &assets, &file);
        uses.mistakes.extend(read.err());
    }
    in_player_model(&mut uses, &assets);
    if let Some(project) = &maps.project {
        let (_, mistakes) = project.read_scripts(MAX_SOURCE_BYTES);
        uses.mistakes.extend(mistakes);
        let (_, mistakes) = project.read_item_scripts(MAX_SOURCE_BYTES);
        uses.mistakes.extend(mistakes);
        let (_, mistakes) = project.read_view_scripts(MAX_SOURCE_BYTES);
        uses.mistakes.extend(mistakes);
        let mut actions = BTreeSet::new();
        for file in controls {
            match in_controls(project, &file) {
                Ok(controls) => actions.extend(names_of(&controls)),
                Err(error) => uses.mistakes.push(error),
            }
        }
        if project
            .settings
            .all_play()
            .any(|play| play.controls.is_none())
        {
            actions.extend(names_of(&Controls::default()));
        }
        in_menus(
            &mut uses,
            project,
            &actions,
            &registry.take().unwrap_or_default(),
        );
        in_choices(&mut uses, project);
        uses.mistakes.extend(crate::texts::check(project));
    }
    Ok(uses)
}

/// Materials whose texture is missing, and surfaces whose sounds are. `list-assets` finds
/// them by itself.
pub fn without_file(project: &Project, uses: &Uses) -> Vec<project::Error> {
    let own = OWN_TEXTURES.map(|name| format!("textures/{name}.png"));
    let uses = uses.uses.iter();
    let named = uses.filter(|found| {
        // Most surfaces need no file.
        let needs = |from, to| found.file.starts_with(from) && found.name.starts_with(to);
        needs("materials/", "textures/") || needs("surfaces/", "sounds/")
    });
    let missing =
        named.filter(|found| !own.contains(&found.name) && !has_file(project, &found.name));
    let mistake = |found: &project::Use| project::Error {
        file: found.file.clone(),
        line: found.line,
        message: format!("there is no {}", found.name),
        fix: Some(format!("add {}, or write another name", found.name)),
    };
    missing.map(mistake).collect()
}

fn names_of(controls: &Controls) -> impl Iterator<Item = String> {
    controls.actions().map(|(name, _)| name.to_string())
}

/// Mistakes in scripts that show when they are loaded, and wrong names in the others. Apart
/// from [`find_uses`], because the names in such a script are still found.
pub fn check_scripts(project: &Project) -> Result<Vec<project::Error>, Error> {
    let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
    let maps = Maps {
        project: Some(project.clone()),
    };
    let languages = registry.slot::<Languages>().clone();
    let (_, mut mistakes) = maps.item_scripts(&languages, &[]);
    mistakes.extend(view_scripts::load(&maps, None, &languages).1);
    let (types, more) = maps.entity_types(&mut registry);
    mistakes.extend(more);
    let wrong = script_names::check(&maps, None, &languages, &types, &mistakes);
    mistakes.extend(wrong);
    Ok(mistakes)
}

/// Also if only upper and lower case differ, which has a warning of its own.
fn has_file(project: &Project, name: &str) -> bool {
    let (Ok(name), files) = (Name::new(name), project.files()) else {
        return false;
    };
    files.read(&name, 0) != Err(assets::Error::Missing) || files.real_name(&name).is_some()
}

/// The files of menus, and what they name.
fn in_menus(uses: &mut Uses, project: &Project, actions: &BTreeSet<String>, music: &MusicFormats) {
    let (menus, mistakes) = menus::load(Some(project));
    uses.mistakes.extend(mistakes);
    for (name, menu) in &menus {
        for (line, needed) in menu.needs() {
            let name_of_file = match needed {
                Needed::Menu(name) => format!("menus/{name}.toml"),
                Needed::Picture(name) => format!("textures/{name}.png"),
                Needed::Sound(name) => format!("sounds/{name}.wav"),
                Needed::Music(name) => format!("music/{name}.ogg"),
                // The engine has these two, but the game can have its own.
                Needed::Font(Face::NORMAL_NAME | Face::BOLD_NAME) => continue,
                Needed::Font(name) => format!("fonts/{name}.ttf"),
                Needed::Map(name) => name.into(),
                Needed::Setting(_) | Needed::Action(_) => continue,
            };
            uses.add(&format!("menus/{name}.toml"), line, name_of_file);
        }
    }
    let settings = match GameSettings::of(project) {
        Ok(settings) => Some(Settings::new(settings)),
        Err(error) => {
            uses.mistakes.push(error);
            None
        }
    };
    let has = |needed: Needed| match needed {
        Needed::Menu(name) => has_file(project, &format!("menus/{name}.toml")),
        Needed::Picture(name) => {
            OWN_TEXTURES.contains(&name) || has_file(project, &format!("textures/{name}.png"))
        }
        Needed::Sound(name) => has_file(project, &format!("sounds/{name}.wav")),
        Needed::Music(name) => {
            let mut formats = music.0.iter();
            formats.any(|format| has_file(project, &format!("music/{name}.{}", format.ending)))
        }
        Needed::Font(name) => {
            [Face::NORMAL_NAME, Face::BOLD_NAME].contains(&name)
                || has_file(project, &format!("fonts/{name}.ttf"))
        }
        Needed::Map(name) => has_file(project, name),
        // Nobody knows those of a broken file.
        Needed::Setting(name) => settings.as_ref().is_none_or(|all| all.get(name).is_some()),
        Needed::Action(name) => actions.contains(name),
    };
    uses.mistakes.extend(menus::check(&menus, has));
}

/// The files that the settings of the project choose.
fn in_choices(uses: &mut Uses, project: &Project) {
    let mut names = BTreeSet::new();
    let settings = &project.settings;
    names.extend(settings.start_menu.iter().map(|name| ("menus", name)));
    for play in settings.all_play() {
        let menus = [&play.pause_menu, &play.loading_menu].into_iter();
        names.extend(menus.flatten().map(|name| ("menus", name)));
        names.extend(play.controls.iter().map(|name| ("controls", name)));
    }
    for (folder, name) in names {
        let file = format!("{folder}/{}.toml", &**name);
        if !has_file(project, &file) {
            uses.mistakes.push(project::Error {
                file: ProjectSettings::FILE.into(),
                line: None,
                message: format!("there is no {file}"),
                fix: Some(format!("add {file}, or write another name")),
            });
        }
        uses.add(ProjectSettings::FILE, None, file);
    }
}

/// They name no files, but can have mistakes.
fn in_controls(project: &Project, file: &str) -> Result<Controls, project::Error> {
    let bytes = Name::new(file).and_then(|name| project.files().read(&name, MAX_SETTINGS_BYTES));
    let bytes = bytes.map_err(|error| mistake_in(file, error))?;
    Controls::read(&bytes).map_err(|error| project::Error {
        file: file.into(),
        ..error
    })
}

fn in_map(
    uses: &mut Uses,
    maps: &Maps,
    assets: &Assets,
    format: Format,
    file: &str,
) -> Result<(), project::Error> {
    let map = (format.parse)(&maps.read(file)?).map_err(|error| project::Error {
        file: file.into(),
        line: error.line,
        message: error.message,
        fix: error.fix,
    })?;
    in_lines(uses, assets, file, &map);
    Ok(())
}

/// The same for what was read from a map or a group.
fn in_lines(uses: &mut Uses, assets: &Assets, file: &str, map: &Map) {
    let mut add = |line, texture: &str| {
        let material = format!("materials/{texture}.toml");
        // A material hides a texture with the same name.
        if assets.read(&material, Material::MAX_FILE_BYTES) == Err(assets::Error::Missing) {
            uses.add(file, line, format!("textures/{texture}.png"));
            // The engine's own say what they are made of without a file.
            let surface = content::material(assets, texture).get().surface.clone();
            if let Some(surface) = surface {
                uses.add(file, line, format!("surfaces/{surface}.toml"));
            }
        }
        uses.add(file, line, material);
    };
    // The first line with each texture is enough.
    let mut lines = vec![None; map.textures.len()];
    let movers = map.movers.iter().flat_map(|mover| &mover.brushes);
    for brush in map.brushes.iter().chain(movers) {
        for face in Brush::faces(brush) {
            let line = &mut lines[face.paint.texture];
            *line = line.or(brush.line);
        }
    }
    for (texture, line) in map.textures.iter().zip(lines) {
        add(line, texture);
    }
    if let Some(texture) = &map.backdrop.texture {
        add(None, texture);
    }
    let sprites = map
        .sprites
        .iter()
        .map(|sprite| (&sprite.texture, sprite.line));
    let marks = map.marks.iter().map(|mark| (&mark.texture, mark.line));
    let mut pictures = BTreeSet::new();
    for (texture, line) in sprites.chain(marks) {
        if pictures.insert(texture) {
            add(line, texture);
        }
    }
    let mut models = BTreeSet::new();
    for model in &map.models {
        if models.insert(&model.name) {
            uses.add(file, model.line, model.file());
        }
    }
    for entity in map.entities.iter().filter(|e| e.type_name == "music") {
        for (_, track) in entity.properties.iter().filter(|(name, _)| name == "track") {
            uses.add(file, entity.line, format!("music/{track}.ogg"));
        }
    }
}

fn in_animations(uses: &mut Uses, assets: &Assets, file: &str) -> Result<(), project::Error> {
    let bytes = assets.read(file, animations::MAX_FILE_BYTES);
    let bytes = bytes.map_err(|error| mistake_in(file, error))?;
    let mut set = AnimationSet::default();
    set.change(&bytes).map_err(|error| project::Error {
        file: file.into(),
        ..error
    })?;
    for lender in set.shared() {
        uses.add(file, None, lender.clone());
    }
    for sound in set.sounds() {
        uses.add(file, None, format!("sounds/{sound}.wav"));
    }
    Ok(())
}

/// The sounds of its markers, which no text file names.
fn in_player_model(uses: &mut Uses, assets: &Assets) {
    let look = Look::load(assets);
    for sound in look.animations.sounds() {
        let file = format!("sounds/{sound}.wav");
        if !uses.uses.iter().any(|found| found.name == file) {
            uses.add(PLAYER_MODEL, None, file);
        }
    }
}

/// What maps, groups and scripts say that can be a name.
pub enum Word<'a> {
    /// The type of an entity in a map.
    Type(&'a str),
    /// A value of an entity, or a text in a script. It can also mean something else.
    Any(&'a str),
}

/// Passes on every such word with its file and line. Scripts can put names together, so
/// not all can be found. Files with mistakes are left out, because [`find_uses`] reports
/// them. Returns the folders that can't be listed.
pub fn find_words(
    project: &Project,
    found: &mut dyn FnMut(&str, Option<usize>, Word),
) -> Result<Vec<String>, Error> {
    let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
    let format: Format = registry.take().map_err(Error::failed)?;
    let mut unknown = Vec::new();
    let mut names_or_none = |names: Result<Vec<String>, project::Error>| {
        names.unwrap_or_else(|error| {
            unknown.push(error.file);
            Vec::new()
        })
    };
    let map_names = names_or_none(project.map_names());
    let group_names = names_or_none(project.group_names());
    let mut in_entities = |file: &str, map: &Map| {
        for entity in &map.entities {
            found(file, entity.line, Word::Type(&entity.type_name));
            let values = entity.properties.iter().filter(|(name, _)| name != "name");
            for (_, value) in values {
                found(file, entity.line, Word::Any(value));
            }
        }
    };
    for file in map_names {
        let bytes = project.read_map(&file).ok();
        if let Some(Ok(map)) = bytes.map(|bytes| (format.parse)(&bytes)) {
            in_entities(&file, &map);
        }
    }
    for file in group_names {
        let group = GroupPath::new(&file).map(|name| read_group(project, &name, format));
        if let Some(Ok(group)) = group {
            in_entities(&file, group.map());
        }
    }
    let (scripts, _) = project.read_scripts(MAX_SOURCE_BYTES);
    let (item_scripts, _) = project.read_item_scripts(MAX_SOURCE_BYTES);
    let (view_scripts, _) = project.read_view_scripts(MAX_SOURCE_BYTES);
    let scripts = scripts.iter().chain(&item_scripts).chain(&view_scripts);
    for (file, source) in scripts {
        for (i, line) in source.lines().enumerate() {
            for word in quoted(line) {
                found(file, Some(i + 1), Word::Any(word));
            }
        }
    }
    Ok(unknown)
}

/// What is between two quotes in a line of a script, in any language.
pub fn quoted(line: &str) -> impl Iterator<Item = &str> {
    let parts: Vec<_> = line.split(['"', '\'', '`']).collect();
    let inside = parts.len().saturating_sub(2);
    parts.into_iter().skip(1).take(inside)
}
