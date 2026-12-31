// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes a heavy model fit its limits, for the commands `reduce-model` and
//! `import-models`.

use crate::command_line::wrong;
use assets::{Asset, Importers, Mistake, Model, Name, Source};
use commands::{Context, Error};
use model_gltf::Mark;
use project::{Budget, ModelType, NewFile, Workspace};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, JsonSchema)]
pub struct ReduceModel {
    /// Name of the project's folder.
    folder: String,
    /// The model, such as models/guard-full.glb. It stays as it is.
    model: String,
    /// The new file, such as my-game/models/guard.glb. Never replaces one. It has
    /// only what the engine reads, so no normal maps, for example.
    output: String,
}

#[derive(Serialize, JsonSchema)]
pub struct Reduced {
    /// The model that was read.
    model: String,
    /// The new file. None if the model is within its limits, because then it can
    /// be used as it is.
    output: Option<String>,
    /// What the model is for: what the project's settings say about the new file
    /// or else about the model, or else small_prop.
    model_type: ModelType,
    /// The most that a model of this type may have.
    limit: Limit,
    /// The model that was read.
    before: Detail,
    /// The new file, or the same as before without one.
    after: Detail,
    /// What its author should know, although it works.
    warning: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Limit {
    /// How many triangles.
    triangles: u32,
    /// Width and height of the largest texture, in pixels.
    texture_size: u32,
    /// How many bones.
    bones: u32,
}

impl From<Budget> for Limit {
    fn from(budget: Budget) -> Self {
        Self {
            triangles: budget.triangles,
            texture_size: budget.texture_size,
            bones: budget.bones,
        }
    }
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Detail {
    /// How many triangles.
    pub triangles: usize,
    /// Points of all triangles. One counts several times where its material, its
    /// normal or its place on the texture changes.
    points: usize,
    /// Width and height of each texture, in pixels.
    pub textures: Vec<[u32; 2]>,
    /// How many bones. They are never removed.
    bones: usize,
    /// How many animations.
    animations: usize,
    /// Size of the file.
    bytes: usize,
}

impl Detail {
    pub fn new(model: &Model, bytes: usize) -> Self {
        let skeleton = model.skeleton.as_ref();
        let textures = model.textures.iter();
        let size = |t: &assets::Texture| t.reduced_from.unwrap_or((t.width, t.height)).into();
        Self {
            triangles: model.triangles(),
            points: model.meshes.iter().map(|mesh| mesh.points.len()).sum(),
            textures: textures.map(size).collect(),
            bones: skeleton.map_or(0, |skeleton| skeleton.bones.len()),
            animations: skeleton.map_or(0, |skeleton| skeleton.animations.len()),
            bytes,
        }
    }
}

/// Said about a model whose type the settings don't name.
pub const NO_TYPE: &str = "the project does not say what this model is for, so it counts as a \
    small_prop. If it is something else, name its type under [model_types] in isotope.toml";

/// The model in a .glb file, and a lighter one if it is over its limits.
pub fn fit(
    file: &[u8],
    importers: &Importers,
    model_type: ModelType,
    limit: &Budget,
) -> Result<(Model, Option<Model>), Mistake> {
    let source = model_gltf::import_source(file, importers, limit.texture_size)?;
    let bones = source.skeleton.as_ref().map_or(0, |s| s.bones.len());
    if bones > limit.bones as usize {
        return Err(too_many_bones(bones, model_type, limit));
    }
    let smaller_textures = source.textures.iter().any(|t| t.reduced_from.is_some());
    let heavy = smaller_textures || source.triangles() > limit.triangles as usize;
    let lighter = heavy.then(|| model_reduce::reduce(&source, limit.triangles as usize));
    let lighter = lighter.transpose()?;
    Ok((source, lighter))
}

/// The new file, and what a game will get from it.
pub fn write(
    model: &Model,
    mark: Option<&Mark>,
    importers: &Importers,
) -> Result<(Vec<u8>, Model), Mistake> {
    let bytes = model_gltf::write(model, mark);
    let model = model_gltf::import(&bytes, importers)?;
    Ok((bytes, model))
}

pub fn reduce_model(context: &mut Context, input: ReduceModel) -> Result<Reduced, Error> {
    if !input.output.ends_with(".glb") {
        let expected = "a file name that ends in .glb";
        return Err(wrong("output", expected, "another name"));
    }
    let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
    let importers: Importers = registry.take().map_err(Error::failed)?;
    let workspace = context.get::<Workspace>()?;
    let project = workspace.open(&input.folder)?;
    let settings = &project.settings;
    let inside = input.output.strip_prefix(&format!("{}/", input.folder));
    let model_type = inside.and_then(|name| settings.model_type(name));
    let model_type = model_type.or_else(|| settings.model_type(&input.model));
    let warning = model_type.is_none().then(|| NO_TYPE.to_owned());
    let model_type = model_type.unwrap_or_default();
    let limit = settings.models.of(model_type);

    let file = format!("{}/{}", input.folder, input.model);
    let refused = |mistake: Mistake| Error::Failed {
        message: format!("the model {}", mistake.message),
        file: Some(file.clone()),
        line: None,
        fix: mistake.fix,
    };
    let read = || {
        let name = Name::new(&input.model)?;
        project.files().read(&name, Model::MAX_FILE_BYTES)
    };
    let bytes = read().map_err(|error| Error::Failed {
        message: error.to_string(),
        file: Some(file.clone()),
        line: None,
        fix: None,
    })?;
    let (source, lighter) = fit(&bytes, &importers, model_type, &limit).map_err(refused)?;
    let before = Detail::new(&source, bytes.len());
    let (output, after) = match lighter {
        None => (None, Detail::new(&source, bytes.len())),
        Some(lighter) => {
            let (bytes, reduced) = write(&lighter, None, &importers).map_err(refused)?;
            let after = Detail::new(&reduced, bytes.len());
            workspace.write_new(&[NewFile {
                input: "output".into(),
                path: input.output.clone(),
                bytes,
            }])?;
            (Some(input.output), after)
        }
    };
    Ok(Reduced {
        model: file,
        output,
        model_type,
        limit: limit.into(),
        before,
        after,
        warning,
    })
}

fn too_many_bones(bones: usize, model_type: ModelType, limit: &Budget) -> Mistake {
    let name = serde_json::to_value(model_type).unwrap_or_default();
    let name = name.as_str().unwrap_or_default();
    Mistake::with_fix(
        format!(
            "has {bones} bones, but a {name} may have at most {}. Bones are never removed \
             automatically, because its animations could break",
            limit.bones
        ),
        format!(
            "use a simpler rig in Blender, and export only the bones that deform it. If it is \
             not a {name}, name its type under [model_types] in isotope.toml. A project can also \
             raise the limit, up to {}, with bones under [models.{name}]",
            project::HARD_LIMIT.bones
        ),
    )
}

/// TEMPORARY stub.
pub fn lighter(_project: &project::Project, _name: &str) -> Result<Model, String> {
    Err("not there yet".into())
}
