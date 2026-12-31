// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Commands that say what maps can be built from.

use crate::library::materials;
use crate::maps::load_parts;
use crate::small_pictures::show;
use assets::Transparency;
use commands::{Command, Context, Error};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use world::{Role, Value};

pub fn commands() -> [Command; 3] {
    [
        Command::read_only(
            "list-entity-types",
            "Lists the types of entities that a map can use, such as doors and lifts, with their \
             properties. Includes those that the scripts of the project define.",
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
            "Explains how to write maps, materials, scripts, view scripts, menus, controls, \
             settings or translations, how games are saved, or lists all functions that scripts can call. The texts are long.",
            |_, input: ShowGuide| {
                let text = match input.topic {
                    Topic::Maps => include_str!("../../../docs/maps.md"),
                    Topic::Materials => include_str!("../../../docs/materials.md"),
                    Topic::Scripts => include_str!("../../../docs/scripts.md"),
                    Topic::ScriptFunctions => include_str!("../../../docs/script-functions.md"),
                    Topic::ViewScripts => include_str!("../../../docs/view-scripts.md"),
                    Topic::ViewFunctions => include_str!("../../../docs/view-functions.md"),
                    Topic::Menus => include_str!("../../../docs/menus.md"),
                    Topic::Controls => include_str!("../../../docs/controls.md"),
                    Topic::Settings => include_str!("../../../docs/settings.md"),
                    Topic::Translations => include_str!("../../../docs/translations.md"),
                    Topic::Projects => include_str!("../../../docs/projects.md"),
                    Topic::Saves => include_str!("../../../docs/saves.md"),
                    Topic::Weapons => include_str!("../../../docs/weapons.md"),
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
    Maps,
    Materials,
    Scripts,
    ScriptFunctions,
    ViewScripts,
    ViewFunctions,
    Menus,
    Controls,
    Settings,
    Translations,
    Projects,
    Saves,
    Weapons,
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
    /// What a map can choose.
    properties: Vec<Property>,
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
}

/// As a map writes it.
pub fn written(value: &Value) -> String {
    match value {
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => value.to_string(),
        Value::Text(value) => value.clone(),
        Value::Vector(value) => format!("{} {} {}", value.x, value.y, value.z),
        Value::Entity(_) => String::new(),
    }
}

fn list_entity_types(context: &Context, input: Of) -> Result<TypeList, Error> {
    let (maps, mut registry) = load_parts(context, input.folder.as_deref())?;
    let (types, mistakes) = maps.entity_types(&mut registry);
    let property = |property: &world::Property| Property {
        name: property.name.clone(),
        description: property.description.clone(),
        kind: match property.role {
            Role::Links => "names of entities, separated by spaces",
            _ => property.default.kind(),
        },
        default: written(&property.default),
    };
    let types = types.iter().map(|found| Type {
        name: found.name().into(),
        description: found.description().into(),
        needs_shapes: found.does_need_shapes(),
        can_be_activated: found.is_activatable(),
        properties: {
            let settings = found.properties().iter().filter(|p| p.role != Role::State);
            settings.map(property).collect()
        },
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
