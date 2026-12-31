// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::models::{place_models, solid_text};
use assets::{Assets, Cache, Importers, Source};
use map_api::{Format, Map, MapError};
use modules::Registry;
use project::{Error, Project, is_from_package};
use script_api::{Languages, MAX_SOURCE_BYTES};
use std::collections::BTreeMap;
use weapons::Weapon;
use world::{EntityTypes, is_name};

const START: &str = "room";
/// Far more than the text file about a weapon needs.
const MAX_WEAPON_BYTES: usize = 64 * 1024;

/// The maps that a program plays: those of a project, or else the engine's own.
#[derive(Debug, Default)]
pub struct Maps {
    pub project: Option<Project>,
}

/// A map that a program can play.
#[derive(Debug)]
pub struct Loaded {
    pub map: Map,
    /// The `game_shared::checksum` of its file. If models are in it, it also counts
    /// what players bump into there, because their files can differ too.
    pub checksum: u64,
    /// Why some of its models are left out, which is in the log too.
    pub problems: Vec<Error>,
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

    /// The weapons of the project, by name. One with a mistake is left out, which the
    /// errors and the log explain.
    pub fn weapons(&self) -> (BTreeMap<String, Weapon>, Vec<Error>) {
        let Some(project) = &self.project else {
            return Default::default();
        };
        let (files, mut errors) = project.read_weapons(MAX_WEAPON_BYTES);
        let mut weapons = BTreeMap::new();
        for (file, bytes) in files {
            match weapon(&file, &bytes) {
                Ok((name, weapon)) => {
                    weapons.insert(name, weapon);
                }
                Err(error) => errors.push(Error { file, ..error }),
            }
        }
        for Error {
            file,
            line,
            message,
            ..
        } in &errors
        {
            tracing::warn!(weapon = file, line, error = message, "left out a weapon");
        }
        (weapons, errors)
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

    /// Reads a map with its models, and checks its spawns. The name can come from a
    /// server. `assets` are those of `Maps::assets`.
    pub fn load(
        &self,
        format: Format,
        physics: physics_api::Backend,
        assets: &Assets,
        name: &str,
    ) -> Result<Loaded, Error> {
        let file = self.read(name)?;
        let (map, problems) = parse(format, physics, assets, name, &file)?;
        let mut checksum = game_shared::checksum(&file);
        if !map.models.is_empty() {
            let text = format!("{checksum}\n{}", solid_text(&map));
            checksum = game_shared::checksum(text.as_bytes());
        }
        Ok(Loaded {
            map,
            checksum,
            problems,
        })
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

/// Reads `weapons/<name>.toml`, of the project or in a package.
pub fn weapon(file: &str, bytes: &[u8]) -> Result<(String, Weapon), Error> {
    let (_, name) = file.rsplit_once('/').unwrap_or(("", file));
    let name = name.strip_suffix(".toml");
    let name = name.filter(|name| is_name(name, weapons::MAX_NAME));
    let name = name.ok_or_else(|| Error {
        file: file.into(),
        line: None,
        message: format!(
            "the name of a weapon needs small letters, digits, `-` and `_`, at most {}, and \
             then `.toml`",
            weapons::MAX_NAME
        ),
        fix: None,
    })?;
    let weapon = Weapon::read(bytes, game_shared::TICKS_PER_SECOND)?;
    Ok((name.into(), weapon))
}

/// Reads the contents of a map, finds its models and checks its spawns. `name` is for
/// errors. Also returns why some of its models are left out.
pub fn parse(
    format: Format,
    physics: physics_api::Backend,
    assets: &Assets,
    name: &str,
    file: &[u8],
) -> Result<(Map, Vec<Error>), Error> {
    let in_file = |error: MapError| Error {
        file: name.into(),
        line: error.line,
        message: error.message,
        fix: error.fix,
    };
    let mut map = (format.parse)(file).map_err(in_file)?;
    // Someone can stand on a model, or be stuck in it.
    let problems = place_models(&mut map, assets, name);
    physics_api::check_spawns(&map, (physics.create)(&map).as_ref()).map_err(in_file)?;
    Ok((map, problems))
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
