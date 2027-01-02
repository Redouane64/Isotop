// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Commands for maps and models, and the one that compiles them.

use crate::models::screenshot_model;
use crate::play::{TICK, run_game};
use crate::reduce::reduce_model;
use crate::rides;
use crate::screenshot::screenshot;
use crate::script_names;
use assets::Assets;
use commands::{Command, Context, Error};
use content::Maps;
use controls::Controls;
use game_client::loading::{Contents, TOO_MANY_TEXTURES};
use glam::Vec3;
use item_scripts::ItemScripts;
use map_api::{Entity, Map, PlacedModel};
use map_build::Settings;
use modules::Registry;
use project::{Warning, Workspace};
use schemars::JsonSchema;
use script_api::Languages;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashSet};
use std::time::Instant;
use texts::Texts;
use view_scripts::ViewScripts;
use world::{EntityTypes, Meaning, Role, World};

pub fn commands() -> [Command; 5] {
    [
        Command::read_only(
            "compile-map",
            "Compiles a map with its light, as the game does when it opens one, and says what is \
             in it. Writes no file to the project, but keeps the light on this computer, so \
             that the game opens the map faster.",
            compile_map,
        ),
        Command::read_only(
            "run-game",
            "Plays a map without a window, faster than real time, and says where the player got \
             and what happened: which entities were activated, moved, came to rest, broke or were \
             removed, which lights went on or out, which scripts failed, what they wrote with \
             log and on the screens of the players, and what the use key reached. Several \
             players can play together, and wait for each other and for what happens. Moves \
             can wait for places and for values of entities and write into the chat, the \
             server can have rules, and the game follows scripts to other maps.",
            run_game,
        ),
        Command::changes_project(
            "screenshot",
            "Compiles a map and saves pictures of it as new PNG files, if wanted while a game \
             plays. Needs no graphics card.",
            screenshot,
        ),
        Command::changes_project(
            "screenshot-model",
            "Checks a model and saves a picture of it as a new PNG file, in a simple light. Needs \
             no graphics card.",
            screenshot_model,
        ),
        Command::changes_project(
            "reduce-model",
            "Makes a lighter copy of a model with too many triangles or too large textures, \
             within the limits of its type. Never changes the model itself.",
            reduce_model,
        ),
    ]
}

/// Lines that make several shapes.
const MAX_MANY: usize = 20;
/// Warnings about pairs of shapes that flicker. A last one counts the others.
const MAX_FLICKERS: usize = 20;

/// Warnings about actions that the controls don't have.
const MAX_ACTIONS: usize = 20;

/// Warnings about entities without a name. A last one counts the others.
const MAX_NAMELESS: usize = 20;

/// Of all models that a map places. With more, compiling it gives a warning. The game
/// has no limit, but draws all that are in view in every frame.
const MANY_TRIANGLES: usize = 2_000_000;

/// A map, wherever it comes from.
pub struct Loaded {
    /// The name that errors and results use.
    pub file: String,
    pub name: String,
    pub map: Map,
    pub checksum: u64,
    pub physics: physics_api::Backend,
    pub assets: Assets,
    pub entity_types: EntityTypes,
    /// Those for the server, and those for the player's own client.
    pub item_scripts: [ItemScripts; 2],
    pub view_scripts: ViewScripts,
    pub controls: Controls,
    /// As the game chose them, whatever the person at this computer did.
    pub settings: settings::Settings,
    pub texts: Texts,
    /// The scripts and models that were left out, and what is wrong with models.
    pub mistakes: Vec<project::Error>,
    /// What the scripts do with paths.
    pub scripted: rides::Scripted,
    pub registry: Registry,
    maps: Maps,
    languages: Languages,
}

impl Loaded {
    /// `None` for the engine's own maps.
    pub fn project(&self) -> Option<&project::Project> {
        self.maps.project.as_ref()
    }

    /// The scripts of items for one more player. They remember things, so nobody can share
    /// them.
    pub fn more_item_scripts(&self) -> ItemScripts {
        let actions: Vec<_> = self.controls.own().map(|name| name.to_string()).collect();
        self.maps.item_scripts(&self.languages, &actions).0
    }

    /// The same for what runs beside the picture.
    pub fn more_view_scripts(&self) -> ViewScripts {
        view_scripts::load(&self.maps, Some(&self.name), &self.languages).0
    }
}

/// The maps of a project, or the engine's own, and the modules. These start afresh
/// for each command, so that none sees what another left behind.
pub fn load_parts(context: &Context, folder: Option<&str>) -> Result<(Maps, Registry), Error> {
    let registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
    Ok((maps_of(context, folder)?, registry))
}

pub fn maps_of(context: &Context, folder: Option<&str>) -> Result<Maps, Error> {
    let workspace = context.get::<Workspace>()?;
    let project = folder.map(|folder| workspace.open(folder)).transpose()?;
    Ok(Maps { project })
}

pub fn load(
    context: &Context,
    folder: Option<String>,
    map: Option<String>,
) -> Result<Loaded, Error> {
    let (maps, mut registry) = load_parts(context, folder.as_deref())?;
    let name = map.unwrap_or_else(|| maps.start().into());
    let format = registry.take().map_err(Error::failed)?;
    let physics = registry.take().map_err(Error::failed)?;
    // A program may have no importers.
    let assets = maps.assets(registry.take().unwrap_or_default());
    let loaded = maps.load(format, physics, &assets, &name);
    let (file, loaded) = match folder {
        Some(folder) => (
            format!("{folder}/{name}"),
            loaded.map_err(|error| error.inside(&folder)),
        ),
        None => (name.clone(), loaded),
    };
    let content::Loaded {
        map,
        checksum,
        problems,
    } = loaded?;
    let (_, controls, mistake) = controls::load(maps.project.as_ref(), Some(&name));
    let actions: Vec<_> = controls.own().map(|name| name.to_string()).collect();
    let (for_server, in_items) = maps.item_scripts(registry.slot(), &actions);
    let (for_client, _) = maps.item_scripts(registry.slot(), &actions);
    let (view_scripts, more) = view_scripts::load(&maps, Some(&name), registry.slot());
    let languages = registry.slot::<Languages>().clone();
    // It takes the languages.
    let (entity_types, mut mistakes) = maps.entity_types(&mut registry);
    let scripted = rides::Scripted::read(&maps, &languages, &entity_types);
    mistakes.extend(more);
    mistakes.extend(in_items);
    mistakes.extend(maps.unread_folder());
    mistakes.extend(problems);
    mistakes.extend(mistake);
    let settings = settings::Settings::open(None, maps.project.as_ref());
    let mut settings = settings.unwrap_or_else(|mistake| {
        mistakes.push(mistake);
        settings::Settings::default()
    });
    let (texts, more) = texts::load(maps.project.as_ref(), None);
    mistakes.extend(more);
    settings.offer_languages(&texts);
    Ok(Loaded {
        file,
        name,
        map,
        checksum,
        physics,
        assets,
        entity_types,
        item_scripts: [for_server, for_client],
        view_scripts,
        controls,
        settings,
        texts,
        mistakes,
        scripted,
        registry,
        maps,
        languages,
    })
}

#[derive(Deserialize, JsonSchema)]
struct CompileMap {
    /// Name of the project's folder. The engine's own maps unless given.
    #[serde(default)]
    folder: Option<String>,
    /// The map, such as maps/start.map. The one that opens first unless given.
    #[serde(default)]
    map: Option<String>,
    /// How to calculate the light: full, as the game shows it, or preview, which
    /// is coarse and much faster.
    #[serde(default)]
    quality: Quality,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Quality {
    Preview,
    #[default]
    Full,
}

impl From<Quality> for Settings {
    fn from(quality: Quality) -> Self {
        Self::new(match quality {
            Quality::Preview => map_build::Quality::Preview,
            Quality::Full => map_build::Quality::Full,
        })
    }
}

#[derive(Serialize, JsonSchema)]
struct Compiled {
    /// The map that was compiled.
    map: String,
    /// Boxes and wedges.
    shapes: usize,
    /// Models that it places. Those with a missing or broken file count too.
    models: usize,
    /// The lines that make several shapes or models, those that make the most first. At
    /// most 20.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    many: Vec<Many>,
    /// Lights.
    lights: usize,
    /// Places where players appear.
    spawns: usize,
    /// Entities that this program knows.
    entities: usize,
    /// Triangles that can be seen.
    triangles: usize,
    /// Pictures that hold the light.
    lightmaps: usize,
    /// How long it took, mostly for the light. Much less if this computer has
    /// kept the light from before.
    seconds: f64,
    /// Areas that the map was split into, along its walls. From each of them,
    /// the game only draws those that may be visible.
    areas: usize,
    /// Parts of the map that don't work, though the rest does. At most 20
    /// about entities, about shapes that flicker, and about wrong names in scripts.
    warnings: Vec<Warning>,
}

/// How many shapes and models a line of the map makes.
#[derive(Serialize, JsonSchema)]
struct Many {
    /// The line.
    line: usize,
    /// How many shapes it makes.
    shapes: usize,
    /// How many models it places.
    models: usize,
}

/// See [`Compiled::many`].
fn many(map: &Map) -> Vec<Many> {
    let mut lines: BTreeMap<usize, [usize; 2]> = BTreeMap::new();
    let movers = map.movers.iter().flat_map(|mover| &mover.brushes);
    let shapes = map.brushes.iter().chain(movers).map(|brush| brush.line);
    let models = map.models.iter().map(|model| model.line);
    for (line, kind) in shapes.map(|line| (line, 0)).chain(models.map(|l| (l, 1))) {
        if let Some(line) = line {
            lines.entry(line).or_default()[kind] += 1;
        }
    }
    let many = lines.into_iter().map(|(line, [shapes, models])| Many {
        line,
        shapes,
        models,
    });
    let mut many: Vec<Many> = many.filter(|many| many.shapes + many.models > 1).collect();
    many.sort_by_key(|many| Reverse(many.shapes + many.models));
    many.truncate(MAX_MANY);
    many
}

fn compile_map(context: &Context, input: CompileMap) -> Result<Compiled, Error> {
    let folder = input.folder.clone();
    let loaded = load(context, input.folder, input.map)?;
    let map = &loaded.map;
    let refused = |message: &str, fix: Option<&str>| Error::Failed {
        message: message.into(),
        file: Some(loaded.file.clone()),
        line: None,
        fix: fix.map(String::from),
    };
    let start = Instant::now();
    let settings = input.quality.into();
    let contents = Contents::load(map, &loaded.assets, settings, |_| true).map_err(|error| {
        let fix = "use fewer textures, or make them smaller";
        refused(&error, (error == TOO_MANY_TEXTURES).then_some(fix))
    })?;
    let seconds = (start.elapsed().as_secs_f64() * 1000.0).round() / 1000.0;
    let (maps, mut registry) = load_parts(context, folder.as_deref())?;
    let wrong_names = script_names::check(
        &maps,
        Some((&loaded.name, map)),
        registry.slot(),
        &loaded.entity_types,
        &loaded.mistakes,
    );
    let actions = unknown_actions(&loaded.file, map, &loaded.entity_types, &loaded.controls);
    let mut world = World::new(loaded.entity_types, TICK);
    let skipped = game_server::create_entities(&mut world, map);
    let in_folder = |file: &str| match &folder {
        Some(folder) => format!("{folder}/{file}"),
        None => file.into(),
    };
    let mistakes = loaded.mistakes.into_iter().chain(wrong_names);
    let mistakes = mistakes.map(|error| Warning {
        file: in_folder(&error.file),
        ..error.into()
    });
    let mut warnings: Vec<Warning> = mistakes.collect();
    for (file, error) in other_problems(map, &contents) {
        let (line, message, fix) = match error {
            assets::Error::Other(mistake) => (mistake.line, mistake.message, mistake.fix),
            assets::Error::Missing => {
                let fix = "add the file, or use another name where it is used";
                (None, error.to_string(), Some(fix.into()))
            }
            assets::Error::Unreadable(_) => (None, error.to_string(), None),
        };
        warnings.push(Warning {
            file: in_folder(file),
            line,
            message,
            fix,
        });
    }
    warnings.extend(map_visibility::find_leak(map).map(|leak| {
        let [x, y, z] = leak.to_array().map(|n| (n * 10.0).round() / 10.0);
        Warning {
            file: loaded.file.clone(),
            line: None,
            message: format!("the map is open to the outside at {x} {y} {z}"),
            fix: Some(
                "close the hole there with a shape, or ignore this if it is meant to be open"
                    .into(),
            ),
        }
    }));
    warnings.extend(flickers(&loaded.file, map, &contents));
    let hits = rides::hits(map, &rides::rides(&world, map, &loaded.scripted));
    warnings.extend(hits.warnings(&loaded.file, map));
    warnings.extend(actions);
    warnings.extend(nameless(&loaded.file, map, world.types()));
    let triangles = contents.model_triangles();
    warnings.extend(many_triangles(&loaded.file, &map.models, &triangles));
    warnings.extend(skipped.first.iter().map(|warning| Warning {
        file: loaded.file.clone(),
        line: map.entities[warning.entity].line,
        message: warning.error.to_string(),
        fix: None,
    }));
    let movers = map.movers.iter();
    let level = &contents.level;
    Ok(Compiled {
        shapes: map.brushes.len() + movers.map(|m| m.brushes.len()).sum::<usize>(),
        models: map.models.len(),
        many: many(map),
        lights: map.lights.len(),
        spawns: map.spawns.len(),
        entities: world.ids().count(),
        triangles: level.parts.iter().map(|p| p.indices.len() / 3).sum(),
        lightmaps: level.pages.len(),
        seconds,
        areas: level.visibility.areas(),
        warnings,
        map: loaded.file,
    })
}

/// The files of a map that have a problem, without those of models that `load` could not
/// use, because it has said so with their lines.
pub fn other_problems<'a>(map: &Map, contents: &'a Contents) -> Vec<(&'a str, assets::Error)> {
    let placed = map.models.iter();
    let (used, unused): (Vec<_>, Vec<_>) = placed.partition(|model| model.shape.is_some());
    let files = |models: Vec<&PlacedModel>| -> HashSet<String> {
        models.into_iter().map(PlacedModel::file).collect()
    };
    let (used, unused) = (files(used), files(unused));
    let mut problems = contents.problems();
    problems.retain(|(file, _)| used.contains(*file) || !unused.contains(*file));
    problems
}

/// Says which entities name an action that the controls of the game don't have, in a
/// property that [`Meaning::Action`] marks. Only what the map itself writes counts, so a
/// game without the action of a default gets no warning.
fn unknown_actions(
    file: &str,
    map: &Map,
    types: &EntityTypes,
    controls: &Controls,
) -> Vec<Warning> {
    let own: Vec<&str> = controls.own().map(|name| &**name).collect();
    let mut warnings = Vec::new();
    for entity in &map.entities {
        let Some(entity_type) = types.get(&entity.type_name) else {
            continue;
        };
        let names_action = |name: &str| {
            let mut properties = entity_type.properties().iter();
            properties.any(|p| p.name == name && p.allows.meaning == Some(Meaning::Action))
        };
        let written = entity.properties.iter();
        let wrong = written.filter(|(name, action)| {
            names_action(name) && !action.is_empty() && !own.contains(&&**action)
        });
        for (name, action) in wrong {
            if warnings.len() == MAX_ACTIONS {
                return warnings;
            }
            let fix = match own.is_empty() {
                true => format!("add [{action}] with its keys to a file in controls"),
                false => format!(
                    "use one of {}, or add [{action}] with its keys to a file in controls",
                    own.join(", ")
                ),
            };
            warnings.push(Warning {
                file: file.into(),
                line: entity.line,
                message: format!(
                    "the {} names the action {action:?} as its {name}, and the controls of \
                     the game have no such action, so it never happens",
                    entity.type_name
                ),
                fix: Some(fix),
            });
        }
    }
    warnings
}

/// Says which entities remember something but have no name, by which a saved game would
/// recognize them after a change of the map. Only for a map with a number for saves, or
/// every small one would get warnings.
pub fn nameless(file: &str, map: &Map, types: &EntityTypes) -> Vec<Warning> {
    if map.saves == 0 {
        return Vec::new();
    }
    let remembers = |type_name: &str| {
        let mut properties = types
            .get(type_name)
            .into_iter()
            .flat_map(|t| t.properties());
        properties.any(|property| property.role == Role::State)
    };
    let has_name = |entity: &Entity| {
        let mut properties = entity.properties.iter();
        properties.any(|(property, value)| property == "name" && !value.is_empty())
    };
    let found = map.entities.iter();
    let mut found = found.filter(|entity| !has_name(entity) && remembers(&entity.type_name));
    let warning = |line, message| Warning {
        file: file.into(),
        line,
        message,
        fix: Some("give each of them a name of its own".into()),
    };
    let first = found.by_ref().take(MAX_NAMELESS).map(|entity| {
        let message = format!(
            "this {} has no name, so saved games don't recognize it after a change of it",
            entity.type_name
        );
        Warning {
            fix: Some("give it a name of its own".into()),
            ..warning(entity.line, message)
        }
    });
    let mut warnings: Vec<Warning> = first.collect();
    let more = found.count();
    if more > 0 {
        let message = format!("{more} more entities that remember something have no name");
        warnings.push(warning(None, message));
    }
    warnings
}

/// Says if models have too many triangles together, and which one adds the most.
/// `triangles` are those of each model.
fn many_triangles(file: &str, models: &[PlacedModel], triangles: &[usize]) -> Option<Warning> {
    let all: usize = triangles.iter().sum();
    if all <= MANY_TRIANGLES {
        return None;
    }
    // By name: the first place, how many there are, and their triangles.
    let mut files: BTreeMap<&str, (&PlacedModel, usize, usize)> = BTreeMap::new();
    for (model, count) in models.iter().zip(triangles) {
        let (_, places, sum) = files.entry(&model.name).or_insert((model, 0, 0));
        *places += 1;
        *sum += count;
    }
    let (first, places, sum) = files.into_values().max_by_key(|(.., sum)| *sum)?;
    let times = if places == 1 { "place" } else { "places" };
    Some(Warning {
        file: file.into(),
        line: first.line,
        message: format!(
            "the models of this map have {all} triangles together, and more than \
             {MANY_TRIANGLES} can make the game slow. {} adds the most: {sum} in {places} {times}",
            first.file()
        ),
        fix: Some("place fewer, or make a lighter one with reduce-model".into()),
    })
}

/// Says which shapes flicker, the worst first.
pub fn flickers(file: &str, map: &Map, contents: &Contents) -> Vec<Warning> {
    let found = map_build::flickers(map, &contents.see_through(), &contents.level.visibility);
    let warning = |line, message| Warning {
        file: file.into(),
        line,
        message,
        fix: Some("cut one of the shapes back, or move it by 1 cm".into()),
    };
    let first = found.iter().take(MAX_FLICKERS).map(|flicker| {
        let [x, y, z] = rounded(flicker.place);
        let line = |i: usize| map.brushes[i].line;
        let shapes = match flicker.brushes.map(line) {
            [Some(a), Some(b)] if a == b => format!("two parts of the shape on line {a}"),
            [Some(a), Some(b)] => format!("the shapes on lines {a} and {b}"),
            _ => "two shapes".into(),
        };
        let size = match flicker.area {
            area if area < 0.1 => format!("{:.0} cm\u{b2}", area * 10_000.0),
            area => format!("{area:.1} m\u{b2}"),
        };
        let message = format!(
            "{shapes} flicker at {x} {y} {z}: {size} of their faces are in the same place, with \
             different pictures"
        );
        warning(line(flicker.brushes[1]), message)
    });
    let mut warnings: Vec<Warning> = first.collect();
    if found.len() > MAX_FLICKERS {
        let more = found.len() - MAX_FLICKERS;
        warnings.push(warning(
            None,
            format!("{more} more pairs of shapes flicker"),
        ));
    }
    warnings
}

/// To the millimetre.
pub fn rounded(position: Vec3) -> [f64; 3] {
    let round = |n: f32| (f64::from(n) * 1000.0).round() / 1000.0;
    position.to_array().map(round)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn too_many_triangles_name_the_model_that_adds_the_most() {
        let map = "isotope-map 1\nspawn at 0 0 0\nmodel tree at 0 0 0\nmodel grass at 1 0 0\n\
                   model grass at 2 0 0\nmodel gone at 3 0 0";
        let models = map_text::parse(map.as_bytes()).unwrap().models;
        let warning = |triangles: &[usize]| many_triangles("maps/a.map", &models, triangles);
        assert!(warning(&[900_000, 550_000, 550_000, 0]).is_none());

        let found = warning(&[900_000, 550_001, 550_000, 0]).unwrap();
        assert_eq!((&*found.file, found.line), ("maps/a.map", Some(4)));
        assert_eq!(
            found.message,
            "the models of this map have 2000001 triangles together, and more than 2000000 can \
             make the game slow. models/grass.glb adds the most: 1100001 in 2 places"
        );
        let fix = "place fewer, or make a lighter one with reduce-model";
        assert_eq!(found.fix.as_deref(), Some(fix));

        // The game leaves out what comes after too many files.
        let found = warning(&[2_000_001]).unwrap();
        assert_eq!(found.line, Some(3));
        assert!(found.message.ends_with("2000001 in 1 place"));
    }
}
