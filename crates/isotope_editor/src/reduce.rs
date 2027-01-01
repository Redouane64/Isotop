// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes a heavy model fit its limits, for the commands `reduce-model` and
//! `import-models`.

use crate::command_line::wrong;
use assets::{Asset, Importers, Mistake, Model, Name, Source};
use commands::{Context, Error};
use model_gltf::Mark;
use project::{Budget, ModelType, NewFile, Project, Workspace};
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
    limit: Weight,
    /// The model that was read.
    before: Detail,
    /// The new file, or the same as before without one.
    after: Detail,
    /// What its author should know, although it works.
    warning: Option<String>,
}

/// How heavy a model is, or may be.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
pub struct Weight {
    /// How many triangles.
    pub triangles: u32,
    /// Width and height of the largest texture, in pixels.
    pub texture_size: u32,
    /// How many bones.
    pub bones: u32,
}

impl Weight {
    pub fn new(model: &Model) -> Self {
        let Detail {
            triangles,
            textures,
            bones,
            ..
        } = Detail::new(model, 0);
        Self {
            triangles: triangles as u32,
            texture_size: textures.into_iter().flatten().max().unwrap_or_default(),
            bones: bones as u32,
        }
    }

    fn is_within(&self, limit: &Self) -> bool {
        self.triangles <= limit.triangles
            && self.texture_size <= limit.texture_size
            && self.bones <= limit.bones
    }
}

impl From<model_gltf::Weight> for Weight {
    fn from(weight: model_gltf::Weight) -> Self {
        Self {
            triangles: weight.triangles,
            texture_size: weight.texture_size,
            bones: weight.bones,
        }
    }
}

impl From<Weight> for model_gltf::Weight {
    fn from(weight: Weight) -> Self {
        Self {
            triangles: weight.triangles,
            texture_size: weight.texture_size,
            bones: weight.bones,
        }
    }
}

impl From<Budget> for Weight {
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

/// How a model compares with what the settings of the project allow.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Limits {
    /// What the model is for: what the project's settings say, or else small_prop.
    pub model_type: ModelType,
    /// Whether the settings say so.
    #[serde(skip)]
    pub is_named: bool,
    /// The most that a model of this type may have.
    pub limit: Weight,
    /// The file as it is.
    pub now: Weight,
    /// What Blender gave, if import-models made the file lighter than that.
    pub before: Option<Weight>,
    /// Whether the file is over the limit. reduce-model makes a lighter copy, except of
    /// a model with too many bones.
    pub over: bool,
}

impl Limits {
    /// `file` is the name of the model, and `bytes` is what is in it.
    pub fn new(project: &Project, file: &str, bytes: &[u8], model: &Model) -> Self {
        let settings = &project.settings;
        let named_type = settings.model_type(file);
        let model_type = named_type.unwrap_or_default();
        let limit = settings.models.of(model_type).into();
        let now = Weight::new(model);
        let mark = model_gltf::mark(bytes);
        Self {
            model_type,
            is_named: named_type.is_some(),
            limit,
            now,
            before: mark.and_then(|mark| mark.before).map(Weight::from),
            over: !now.is_within(&limit),
        }
    }
}

/// A model that was read to make it lighter.
pub struct Heavy {
    pub limits: Limits,
    source: Model,
    budget: Budget,
    importers: Importers,
}

impl Heavy {
    /// `file` is such as `models/furniture/chair.glb`.
    pub fn read(project: &Project, file: &str) -> Result<Self, String> {
        let mut registry = modules::assemble(crate::MODULES).map_err(|e| e.to_string())?;
        let importers = registry.take().map_err(|e| e.to_string())?;
        let read = |name| project.files().read(&name, Model::MAX_FILE_BYTES);
        let bytes = Name::new(file).and_then(read).map_err(|e| e.to_string())?;
        let model_type = project.settings.model_type(file).unwrap_or_default();
        let budget = project.settings.models.of(model_type);
        let source = model_gltf::import_source(&bytes, &importers, budget.texture_size);
        let source = source.map_err(explain)?;
        Ok(Self {
            limits: Limits::new(project, file, &bytes, &source),
            source,
            budget,
            importers,
        })
    }

    /// What `reduce-model` would write. Takes long for a heavy model.
    pub fn lighter(&self) -> Result<Model, String> {
        let lighter = lighter_of(&self.source, self.limits.model_type, &self.budget);
        let lighter = lighter.map_err(explain)?;
        let lighter = lighter.ok_or("the model is within its limits")?;
        let (_, model) = write(&lighter, None, &self.importers).map_err(explain)?;
        Ok(model)
    }
}

/// The lighter copy of a model such as `furniture/chair`, or why there can't be one.
#[allow(dead_code)] // Until window/model_view.rs draws it.
pub fn lighter(files: &Project, name: &str) -> Result<Model, String> {
    Heavy::read(files, &format!("models/{name}.glb"))?.lighter()
}

fn explain(mistake: Mistake) -> String {
    let fix = mistake.fix.map(|fix| format!(". To fix it: {fix}"));
    format!("the model {}{}", mistake.message, fix.unwrap_or_default())
}

/// The model in a .glb file, and a lighter one if it is over its limits.
pub fn fit(
    file: &[u8],
    importers: &Importers,
    model_type: ModelType,
    limit: &Budget,
) -> Result<(Model, Option<Model>), Mistake> {
    let source = model_gltf::import_source(file, importers, limit.texture_size)?;
    let lighter = lighter_of(&source, model_type, limit)?;
    Ok((source, lighter))
}

/// `None` if the model is within its limits. Its textures already are.
fn lighter_of(
    source: &Model,
    model_type: ModelType,
    limit: &Budget,
) -> Result<Option<Model>, Mistake> {
    let weight = Weight::new(source);
    if weight.bones > limit.bones {
        return Err(too_many_bones(weight.bones, model_type, limit));
    }
    let is_heavy = !weight.is_within(&(*limit).into());
    let lighter = is_heavy.then(|| model_reduce::reduce(source, limit.triangles as usize));
    lighter.transpose()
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

/// As the settings call it.
pub fn type_name(model_type: ModelType) -> String {
    let name = serde_json::to_value(model_type).unwrap_or_default();
    name.as_str().unwrap_or_default().into()
}

fn too_many_bones(bones: u32, model_type: ModelType, limit: &Budget) -> Mistake {
    let name = type_name(model_type);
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
