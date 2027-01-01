// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Commands that say what maps can be built from.

use crate::library::materials;
use crate::maps::load_parts;
use crate::small_pictures::show;
use assets::Transparency;
use commands::{Command, Context, Error};
use project::split_package;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use world::{Meaning, Role};

pub fn commands() -> [Command; 3] {
    [
        Command::read_only(
            "list-entity-types",
            "Lists the types of entities that a map can use, such as doors and lifts, with their \
             properties and what each of them allows. Includes those that the scripts of the \
             project and its packages define, and names these scripts.",
            list_entity_types,
        ),
        Command::read_only(
            "list-materials",
            "Lists the names that can follow texture in a map: materials and textures of the \
             project, and those of the engine. An agent that connected can also get small \
             pictures of some with pictures.",
            list_materials,
        ),
        Command::read_only(
            "show-guide",
            "Explains how to make a whole small game (getting-started, the best one to begin \
             with), how to write maps, materials, scripts, item scripts, view scripts, menus, \
             controls, settings or translations, how games are saved and exported, what the \
             commands do, or lists all functions that scripts can call. The texts are long. A \
             link in them to scripts.md, for example, means the topic scripts.",
            |_, input: ShowGuide| {
                let text = match input.topic {
                    Topic::GettingStarted => include_str!("../../../docs/getting-started.md"),
                    Topic::Commands => include_str!("../../../docs/commands.md"),
                    Topic::Maps => include_str!("../../../docs/maps.md"),
                    Topic::MapStatements => include_str!("../../../docs/map-statements.md"),
                    Topic::EntityTypes => include_str!("../../../docs/entity-types.md"),
                    Topic::Materials => include_str!("../../../docs/materials.md"),
                    Topic::Scripts => include_str!("../../../docs/scripts.md"),
                    Topic::ScriptFunctions => include_str!("../../../docs/script-functions.md"),
                    Topic::ItemScripts => include_str!("../../../docs/item-scripts.md"),
                    Topic::ItemFunctions => include_str!("../../../docs/item-functions.md"),
                    Topic::ViewScripts => include_str!("../../../docs/view-scripts.md"),
                    Topic::ViewFunctions => include_str!("../../../docs/view-functions.md"),
                    Topic::Menus => include_str!("../../../docs/menus.md"),
                    Topic::Controls => include_str!("../../../docs/controls.md"),
                    Topic::Settings => include_str!("../../../docs/settings.md"),
                    Topic::Translations => include_str!("../../../docs/translations.md"),
                    Topic::Projects => include_str!("../../../docs/projects.md"),
                    Topic::Saves => include_str!("../../../docs/saves.md"),
                    Topic::Export => include_str!("../../../docs/export.md"),
                };
                Ok(Guide { text })
            },
        ),
    ]
}

#[derive(Deserialize, JsonSchema)]
struct ShowGuide {
    /// What to explain. The guide projects describes the file isotope.toml.
    topic: Topic,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
enum Topic {
    GettingStarted,
    Commands,
    Maps,
    MapStatements,
    EntityTypes,
    Materials,
    Scripts,
    ScriptFunctions,
    ItemScripts,
    ItemFunctions,
    ViewScripts,
    ViewFunctions,
    Menus,
    Controls,
    Settings,
    Translations,
    Projects,
    Saves,
    Export,
}

#[derive(Serialize, JsonSchema)]
struct Guide {
    /// The guide, in Markdown.
    text: &'static str,
}

#[derive(Deserialize, JsonSchema)]
struct Of {
    /// Name of the project's folder. Only what the engine has unless given.
    #[serde(default)]
    folder: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct TypeList {
    /// Every type, sorted by name. Besides its properties, every entity can have
    /// a name.
    types: Vec<Type>,
    /// Scripts that were left out because of a mistake.
    mistakes: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
struct Type {
    /// What follows the word entity in a map.
    name: String,
    /// What it does.
    description: String,
    /// Whether it does nothing without shapes that name it.
    needs_shapes: bool,
    /// Whether others can activate it, by its name.
    can_be_activated: bool,
    /// The file of the script that defines it, for read-file. Left out if a module of the
    /// engine does.
    #[serde(skip_serializing_if = "Option::is_none")]
    script: Option<String>,
    /// The package that this script comes from, if it is not the project's own.
    #[serde(skip_serializing_if = "Option::is_none")]
    package: Option<String>,
    /// What the editor marks it with.
    #[serde(skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    /// What a map can choose.
    properties: Vec<Property>,
    /// The properties that view scripts can read with shared_value, also those that a map
    /// can't choose.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    shared: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
struct Property {
    /// Its name.
    name: String,
    /// What it means.
    description: String,
    /// The kind of value.
    kind: &'static str,
    /// The value unless a map gives another, as a map writes it.
    default: String,
    /// Whether it names entities that this one activates.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    is_links: bool,
    /// The only texts that a map can write, if there are any.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    choices: Vec<Choice>,
    /// What the number counts, such as m, m/s, s or degrees.
    #[serde(skip_serializing_if = "Option::is_none")]
    unit: Option<String>,
    /// The smallest number that makes sense, also for each part of a vector.
    #[serde(skip_serializing_if = "Option::is_none")]
    min: Option<f64>,
    /// The largest one.
    #[serde(skip_serializing_if = "Option::is_none")]
    max: Option<f64>,
    /// By how much the number usually changes.
    #[serde(skip_serializing_if = "Option::is_none")]
    step: Option<f64>,
    /// What it stands for: a material, a sound, music, a color from 0 to 255, a place in
    /// the map, a way from the entity to somewhere else, or facing, which is a direction
    /// in degrees.
    #[serde(skip_serializing_if = "Option::is_none")]
    meaning: Option<&'static str>,
}

#[derive(Serialize, JsonSchema)]
struct Choice {
    /// As a map writes it.
    name: String,
    /// What it means.
    #[serde(skip_serializing_if = "String::is_empty")]
    description: String,
}

impl From<&world::Property> for Property {
    fn from(property: &world::Property) -> Self {
        let allows = &property.allows;
        let choices = allows.choices.iter().map(|choice| Choice {
            name: choice.name.clone(),
            description: choice.description.clone(),
        });
        let is_links = property.role == Role::Links;
        Self {
            name: property.name.clone(),
            description: property.description.clone(),
            kind: match is_links {
                true => "names of entities, separated by spaces",
                false => property.default.kind(),
            },
            default: property.default.written(),
            is_links,
            choices: choices.collect(),
            unit: allows.unit.clone(),
            min: allows.min,
            max: allows.max,
            step: allows.step,
            meaning: allows.meaning.map(Meaning::name),
        }
    }
}

fn list_entity_types(context: &Context, input: Of) -> Result<TypeList, Error> {
    let (maps, mut registry) = load_parts(context, input.folder.as_deref())?;
    let (types, mistakes) = maps.entity_types(&mut registry);
    let types = types.iter().map(|found| {
        let settings = found.properties().iter().filter(|p| p.role != Role::State);
        let shared = found.properties().iter().filter(|p| p.shared);
        let script = found.script().map(split_package);
        Type {
            name: found.name().into(),
            description: found.description().into(),
            needs_shapes: found.does_need_shapes(),
            can_be_activated: found.is_activatable(),
            script: script.map(|(_, file)| file.into()),
            package: script.and_then(|(package, _)| package).map(String::from),
            icon: found.icon().map(String::from),
            properties: settings.map(Property::from).collect(),
            shared: shared.map(|p| p.name.clone()).collect(),
        }
    });
    Ok(TypeList {
        types: types.collect(),
        mistakes: mistakes.iter().map(ToString::to_string).collect(),
    })
}

#[derive(Deserialize, JsonSchema)]
struct ListMaterials {
    #[serde(flatten)]
    of: Of,
    /// Shows small pictures of the materials with these names, such as crate. Only for
    /// agents that connect.
    #[serde(default)]
    #[schemars(length(max = 16))]
    pictures: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
struct MaterialList {
    /// Every name, sorted.
    materials: Vec<Material>,
}

#[derive(Serialize, JsonSchema)]
struct Material {
    /// What follows the word texture in a map.
    name: String,
    /// The file that it comes from, or nothing if it is the engine's own.
    file: Option<String>,
    /// What it is made of, for sounds and pieces, if that is known.
    surface: Option<String>,
    /// Whether players can see through it or parts of it.
    see_through: bool,
    /// Whether it lights up what is around it.
    gives_light: bool,
    /// What is wrong with it.
    problem: Option<String>,
}

fn list_materials(context: &Context, input: ListMaterials) -> Result<MaterialList, Error> {
    let ListMaterials { of, pictures } = input;
    let (maps, mut registry) = load_parts(context, of.folder.as_deref())?;
    let names = materials(maps.project.as_ref()).map_err(|error| match &of.folder {
        Some(folder) => error.inside(folder),
        None => error,
    })?;
    let assets = maps.assets(registry.take().unwrap_or_default());
    show(context, &assets, &pictures, &names)?;
    let materials = names.into_iter().map(|(name, origin)| {
        let found = content::material(&assets, &name);
        let material = found.get();
        Material {
            surface: material.surface.clone(),
            see_through: material.transparency != Transparency::None,
            gives_light: material.light > 0.0,
            problem: found.problem().map(|(_, error)| error.to_string()),
            name,
            file: origin.file,
        }
    });
    Ok(MaterialList {
        materials: materials.collect(),
    })
}
