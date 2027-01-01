// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::models::{place_models, solid_text};
use crate::{LiveScripts, ScriptWatch};
use assets::{Assets, Cache, Importers, Source};
use game_scripts::{File, Scripts};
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
        let languages = registry.take().unwrap_or_default();
        let (types, _, errors) = self.load_scripts(types, languages);
        (types, errors)
    }

    /// The same for a server that follows changes of the scripts, if it has a watch.
    pub fn with_live_scripts(
        &self,
        types: EntityTypes,
        languages: Languages,
        watch: Option<ScriptWatch>,
    ) -> (EntityTypes, Option<LiveScripts>) {
        let (types, scripts, _) = self.load_scripts(types, languages);
        let live = self.project.clone().zip(watch);
        let live = live.map(|(project, watch)| LiveScripts::new(project, watch, scripts));
        (types, live)
    }

    fn load_scripts(
        &self,
        mut types: EntityTypes,
        languages: Languages,
    ) -> (EntityTypes, Scripts, Vec<Error>) {
        let (files, errors) = self.script_files();
        let (scripts, mistakes) = Scripts::load(files, languages, Default::default(), &mut types);
        (types, scripts, left_out_scripts(errors, mistakes))
    }

    /// The scripts that define entity types, as they are now.
    pub(crate) fn script_files(&self) -> (Vec<File>, Vec<Error>) {
        let Some(project) = &self.project else {
            return Default::default();
        };
        let (scripts, errors) = project.read_scripts(MAX_SOURCE_BYTES);
        let files = scripts.into_iter().map(|(name, source)| File {
            is_replaceable: is_from_package(&name),
            name,
            source,
        });
        (files.collect(), errors)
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
        let (files, errors) = self.item_files();
        let (scripts, mistakes) = ItemScripts::new(files, languages, actions, Default::default());
        (scripts, left_out_scripts(errors, mistakes))
    }

    /// The names and texts of those scripts, as they are now.
    pub fn item_files(&self) -> (Vec<(String, String)>, Vec<Error>) {
        let Some(project) = &self.project else {
            return Default::default();
        };
        let (mut files, errors) = project.read_item_scripts(MAX_SOURCE_BYTES);
        // The project's own take the place of those in packages, whatever their language.
        let own = files.iter().filter(|(file, _)| !is_from_package(file));
        let own: BTreeSet<String> = own.map(|(file, _)| item_of(file).into()).collect();
        files.retain(|(file, _)| !is_from_package(file) || !own.contains(item_of(file)));
        (files, errors)
    }

    /// Of everything besides the map that decides how a game goes on: the scripts of the
    /// server and of items, and the names of the actions that they know.
    pub fn rules_checksum(&self, actions: &[String]) -> u64 {
        let (types, _) = self.script_files();
        let types = types.into_iter().map(|file| (file.name, file.source));
        let actions = actions.iter().map(|name| (name.clone(), String::new()));
        let mut text = String::new();
        for (name, source) in types.chain(self.item_files().0).chain(actions) {
            // So that nothing can move from one to the next.
            text += &format!("{name}\n{}\n{source}", source.len());
        }
        game_shared::checksum(text.as_bytes())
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
    errors.extend(as_errors(mistakes));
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

pub(crate) fn as_errors(mistakes: Vec<script_api::Error>) -> Vec<Error> {
    let errors = mistakes.into_iter().map(|error| Error {
        message: error.problem.to_string(),
        file: error.file,
        line: error.line,
        fix: None,
    });
    errors.collect()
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
