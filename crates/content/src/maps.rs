// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use assets::{Assets, Cache, Importers, Source};
use item_scripts::{ItemScripts, item_of};
use map_api::{Format, Map, MapError};
use modules::Registry;
use project::{Error, Project, is_from_package};
use script_api::{Languages, MAX_SOURCE_BYTES};
use std::collections::BTreeSet;
use world::EntityTypes;

const START: &str = "room";

/// The maps that a program plays: those of a project, or else the engine's own.
#[derive(Debug, Default)]
pub struct Maps {
    pub project: Option<Project>,
}

impl Maps {
    /// What maps name: materials and textures. Converted files are kept in this
    /// person's cache.
    pub fn assets(&self, importers: Importers) -> Assets {
        let mut sources: Vec<Box<dyn Source>> = Vec::new();
        if let Some(project) = &self.project {
            sources.push(Box::new(project.files().clone()));
        }
        let cache = project::cache_folder().map(|folder| Cache::open(&folder));
        let cache = cache.and_then(|cache| {
            let warn = |error: &std::io::Error| {
                let error = error.kind().to_string();
                tracing::warn!(error, "converted assets can't be kept for the next time");
            };
            cache.inspect_err(warn).ok()
        });
        let assets = Assets::new(sources, importers, cache);
        match &self.project {
            Some(project) => assets.with_texture_size(project.settings.texture_size()),
            None => assets,
        }
    }

    /// What the entities of a map can be: the types in the registry, and those
    /// that the scripts of the project and its packages define. A script with a
    /// mistake is left out, which the errors and the log explain.
    pub fn entity_types(&self, registry: &mut Registry) -> (EntityTypes, Vec<Error>) {
        // A game may have none of its own.
        let types = registry.take().unwrap_or_default();
        self.with_scripts(types, registry.take().unwrap_or_default())
    }

    /// The same without a registry, for a program that needs them more than once.
    pub fn with_scripts(
        &self,
        mut types: EntityTypes,
        languages: Languages,
    ) -> (EntityTypes, Vec<Error>) {
        let Some(project) = &self.project else {
            return (types, Vec::new());
        };
        let (scripts, errors) = project.read_scripts(MAX_SOURCE_BYTES);
        let files = scripts.into_iter();
        let files = files.map(|(name, source)| game_scripts::File {
            is_replaceable: is_from_package(&name),
            name,
            source,
        });
        let mistakes =
            game_scripts::register(files.collect(), languages, Default::default(), &mut types);
        (types, left_out_scripts(errors, mistakes))
    }

    /// The scripts of the items that players hold, of the project and its packages. One with
    /// a mistake is left out, which the errors and the log explain. `actions` are those of
    /// [`ItemScripts::new`]. No mistake that this finds depends on them.
    ///
    /// Call it before [`Self::entity_types`], which takes the languages out of the registry.
    pub fn item_scripts(
        &self,
        languages: &Languages,
        actions: &[String],
    ) -> (ItemScripts, Vec<Error>) {
        let Some(project) = &self.project else {
            return Default::default();
        };
        let (mut files, errors) = project.read_item_scripts(MAX_SOURCE_BYTES);
        // The project's own take the place of those in packages, whatever their language.
        let own = files.iter().filter(|(file, _)| !is_from_package(file));
        let own: BTreeSet<String> = own.map(|(file, _)| item_of(file).into()).collect();
        files.retain(|(file, _)| !is_from_package(file) || !own.contains(item_of(file)));
        let (scripts, mistakes) = ItemScripts::new(files, languages, actions, Default::default());
        (scripts, left_out_scripts(errors, mistakes))
    }

    /// Says so, also in the log, if the project has files in a folder that Isotope no longer
    /// reads. Ask once for each start.
    pub fn unread_folder(&self) -> Option<Error> {
        let error = self.project.as_ref()?.unread_folder()?;
        tracing::warn!(folder = error.file, "{}", error.message);
        Some(error)
    }

    /// What a window that plays them is called.
    pub fn title(&self) -> &str {
        match &self.project {
            Some(project) => &project.settings.name,
            None => "Isotope",
        }
    }

    /// The name of the map that opens first.
    pub fn start(&self) -> &str {
        match &self.project {
            Some(project) => project.settings.start_map.get_ref(),
            None => START,
        }
    }

    /// Reads a map, checks its spawns, and returns it with its
    /// `game_shared::checksum`. The name can come from a server.
    pub fn load(
        &self,
        format: Format,
        physics: physics_api::Backend,
        name: &str,
    ) -> Result<(Map, u64), Error> {
        let file = self.read(name)?;
        let map = parse(format, physics, name, &file)?;
        Ok((map, game_shared::checksum(&file)))
    }

    /// The contents of a map.
    pub fn read(&self, name: &str) -> Result<Vec<u8>, Error> {
        match &self.project {
            Some(project) => project.read_map(name),
            None => Ok(built_in(name)?.to_vec()),
        }
    }
}

/// Adds the mistakes in scripts to those with their files, and writes all to the log.
pub fn left_out_scripts(mut errors: Vec<Error>, mistakes: Vec<script_api::Error>) -> Vec<Error> {
    errors.extend(mistakes.into_iter().map(|error| Error {
        message: error.problem.to_string(),
        file: error.file,
        line: error.line,
        fix: None,
    }));
    for Error {
        file,
        line,
        message,
        ..
    } in &errors
    {
        tracing::warn!(script = file, line, error = message, "left out a script");
    }
    errors
}

/// Reads the contents of a map and checks its spawns. `name` is for errors.
pub fn parse(
    format: Format,
    physics: physics_api::Backend,
    name: &str,
    file: &[u8],
) -> Result<Map, Error> {
    let in_file = |error: MapError| Error {
        file: name.into(),
        line: error.line,
        message: error.message,
        fix: error.fix,
    };
    let map = (format.parse)(file).map_err(in_file)?;
    physics_api::check_spawns(&map, (physics.create)(&map).as_ref()).map_err(in_file)?;
    Ok(map)
}

fn built_in(name: &str) -> Result<&'static [u8], Error> {
    crate::map(name).ok_or_else(|| Error {
        file: name.chars().take(60).collect(),
        line: None,
        message: "is not a map of this game".into(),
        fix: Some(format!(
            "use {}",
            crate::map_names().collect::<Vec<_>>().join(" or ")
        )),
    })
}
