// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the maps of a project can use, and the command that lists it.

use crate::maps::rounded;
use crate::names::{MAX_FILES, Word, find_uses, find_words};
use crate::packs::mistake_in;
use crate::reduce::Limits;
use assets::{Assets, EntryKind, Material, Model, Name, Source};
use commands::{Command, Context, Error};
use content::{Maps, OWN_TEXTURES};
use project::{Project, Uses, Warning, Workspace};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// So that an answer stays readable.
const MAX_SHOWN: usize = 1000;
/// Of the names that are missing, and of the files that can't be read.
const MAX_PROBLEMS: usize = 100;

/// Where something that a map can name comes from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Origin {
    /// `None` if it is the engine's own.
    pub file: Option<String>,
    /// The package that the file is in.
    pub package: Option<String>,
}

/// Everything that can follow `texture` in a map. A material hides the texture with
/// its name.
pub fn materials(project: Option<&Project>) -> Result<BTreeMap<String, Origin>, project::Error> {
    let mut found = own_textures();
    if let Some(project) = project {
        for kind in [Kind::Texture, Kind::Material] {
            found.extend(kind.files(project)?);
        }
    }
    Ok(found)
}

/// Every model that a map can place.
pub fn models(project: Option<&Project>) -> Result<BTreeMap<String, Origin>, project::Error> {
    let mut found = project.map_or(Ok(BTreeMap::new()), |project| Kind::Model.files(project))?;
    found.retain(|name, _| map_text::is_model_name(name));
    Ok(found)
}

fn own_textures() -> BTreeMap<String, Origin> {
    OWN_TEXTURES
        .map(|name| (name.into(), Origin::default()))
        .into()
}

pub fn commands() -> [Command; 1] {
    [Command::read_only(
        "list-assets",
        "Lists the materials, textures, models, sounds and music that a project can use: its \
         own, those of its packages and those of the engine. Says where each comes from and \
         whether anything uses it, and which files are named but missing. With the kind \
         model, it also says how large each is and how it compares with the limits of its type. A map places one with a line such as: model \
         NAME at 1 2 0.",
        list_assets,
    )]
}

#[derive(Deserialize, JsonSchema)]
struct ListAssets {
    /// Name of the project's folder.
    folder: String,
    /// Lists only this kind. All unless given. Only model gives the size and limits of
    /// models, because all of them have to be read for it.
    #[serde(default)]
    kind: Option<Kind>,
    /// Lists only what has this text in its name, in upper or lower case.
    #[serde(default)]
    contains: String,
    /// How many to leave out at the start, to see more than the first 1000.
    #[serde(default)]
    skip: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Material,
    Texture,
    Model,
    Sound,
    Music,
}

impl Kind {
    const ALL: [Self; 5] = [
        Self::Material,
        Self::Texture,
        Self::Model,
        Self::Sound,
        Self::Music,
    ];

    fn folder_and_ending(self) -> (&'static str, &'static str) {
        match self {
            Self::Material => ("materials", ".toml"),
            Self::Texture => ("textures", ".png"),
            Self::Model => ("models", ".glb"),
            Self::Sound => ("sounds", ".wav"),
            Self::Music => ("music", ".ogg"),
        }
    }

    fn file(self, name: &str) -> String {
        let (folder, ending) = self.folder_and_ending();
        format!("{folder}/{name}{ending}")
    }

    /// What `file` makes a file of.
    fn name(self, file: &str) -> Option<&str> {
        let (folder, ending) = self.folder_and_ending();
        let name = file.strip_prefix(folder)?.strip_prefix('/')?;
        name.strip_suffix(ending)
    }

    /// Those of a project and its packages, by name. Maps can't name others.
    fn files(self, project: &Project) -> Result<BTreeMap<String, Origin>, project::Error> {
        let (folder, _) = self.folder_and_ending();
        let failed = |message| project::Error {
            file: folder.into(),
            line: None,
            message,
            fix: None,
        };
        let folders = match self {
            Self::Model => model_folders(project).map_err(failed)?,
            _ => vec![folder.into()],
        };
        let mut files = BTreeMap::new();
        for folder in folders {
            files.extend(project.files_in(&folder, MAX_FILES).map_err(failed)?);
        }
        let files = files.into_iter().filter_map(|(file, package)| {
            let name = self.name(&file)?;
            let is_map_name = matches!(self, Self::Material | Self::Texture);
            if is_map_name && !Material::is_name(name) {
                return None;
            }
            let origin = Origin {
                package: package.map(|name| name.to_string()),
                file: Some(file.clone()),
            };
            Some((name.to_owned(), origin))
        });
        Ok(files.collect())
    }
}

#[derive(Serialize, JsonSchema)]
struct AssetList {
    /// At most 1000, sorted by kind and name.
    assets: Vec<Asset>,
    /// How many there are, with those that are not shown.
    count: usize,
    /// Files that something names, but that are not there. At most 100.
    missing: Vec<Missing>,
    /// Files with mistakes. What only they use counts as not used. At most 100.
    mistakes: Vec<Warning>,
}

#[derive(Serialize, JsonSchema)]
struct Asset {
    /// Its kind.
    kind: Kind,
    /// What maps, materials and other files call it.
    name: String,
    /// The file that it comes from, or nothing if it is the engine's own.
    file: Option<String>,
    /// The package that the file is in, or nothing if it is the project's own.
    package: Option<String>,
    /// Whether a map, a group, a material, a model, a script or the game
    /// itself uses it. Scripts can put names together, which is not noticed.
    used: bool,
    /// Only with the kind model, and not if the file is broken: how large it is.
    #[serde(flatten)]
    size: Option<Size>,
}

/// How large a model is in a map that places it without scale.
#[derive(Serialize, JsonSchema)]
struct Size {
    /// The smallest corner of the box around the model, seen from its origin, in
    /// metres. The origin is where a map puts it.
    min: [f64; 3],
    /// The largest corner of that box.
    max: [f64; 3],
    /// Triangles of the model.
    triangles: usize,
    /// How it compares with what the project's settings allow.
    limits: Limits,
}

#[derive(Serialize, JsonSchema)]
struct Missing {
    /// The kind of file.
    kind: Kind,
    /// The file that is not there.
    file: String,
    /// What names it first.
    used_by: String,
    /// The line there, if it is known.
    line: Option<usize>,
}

fn list_assets(context: &Context, input: ListAssets) -> Result<AssetList, Error> {
    let folder = &input.folder;
    let project = context.get::<Workspace>()?.open(folder)?;
    let contains = input.contains.to_lowercase();
    let is_wanted = |kind: Kind, name: &str| {
        input.kind.is_none_or(|wanted| wanted == kind) && name.to_lowercase().contains(&contains)
    };
    let mut files = Vec::new();
    for kind in Kind::ALL {
        let mut found = match kind {
            Kind::Texture => own_textures(),
            _ => BTreeMap::new(),
        };
        found.extend(kind.files(&project).map_err(|error| error.inside(folder))?);
        files.push((kind, found));
    }

    let Uses { uses, mut mistakes } = find_uses(project.clone())?;
    let own_sounds = game_client::own_sounds().map(|name| Kind::Sound.file(&name));
    let mut missing = BTreeMap::new();
    for found in &uses {
        // `find_uses` also names the texture that a map means if it has no material.
        let kinds = Kind::ALL.into_iter().filter(|kind| *kind != Kind::Material);
        let named = kinds.filter_map(|kind| Some((kind, kind.name(&found.name)?)));
        for (kind, name) in named {
            let is_own = kind == Kind::Texture && OWN_TEXTURES.contains(&name);
            if is_wanted(kind, name)
                && !is_own
                && !own_sounds.contains(&found.name)
                && !exists(&project, &found.name)
            {
                missing.entry(&found.name).or_insert(Missing {
                    kind,
                    file: found.name.clone(),
                    used_by: found.file.clone(),
                    line: found.line,
                });
            }
        }
    }
    let mut used: BTreeSet<String> = uses.iter().map(|found| found.name.clone()).collect();
    used.insert(animations::PLAYER_MODEL.into());
    used.extend(own_sounds);
    find_words(&project, &mut |_, _, word| {
        if let Word::Any(word) = word {
            let has = files.iter().filter(|(_, files)| files.contains_key(word));
            used.extend(has.map(|(kind, _)| kind.file(word)));
        }
    })?;

    let files = files.into_iter();
    let assets = files.flat_map(|(kind, files)| files.into_iter().map(move |file| (kind, file)));
    let assets: Vec<_> = assets
        .filter(|(kind, (name, _))| is_wanted(*kind, name))
        .collect();
    let count = assets.len();
    let assets = assets.into_iter().skip(input.skip).take(MAX_SHOWN);
    let models = match input.kind {
        Some(Kind::Model) => Some(models_of(&project)?),
        _ => None,
    };
    let assets = assets.map(|(kind, (name, origin))| {
        let file = kind.file(&name);
        let size = models.as_ref().map(|models| size(&project, models, &file));
        Asset {
            used: used.contains(&file),
            size: size.and_then(|size| size.map_err(|error| mistakes.push(error)).ok()),
            kind,
            name,
            file: origin.file,
            package: origin.package,
        }
    });
    let assets: Vec<_> = assets.collect();
    let mistakes = mistakes.into_iter().take(MAX_PROBLEMS);
    Ok(AssetList {
        assets,
        count,
        missing: missing.into_values().take(MAX_PROBLEMS).collect(),
        mistakes: mistakes.map(|error| error.inside(folder).into()).collect(),
    })
}

fn models_of(project: &Project) -> Result<Assets, Error> {
    let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
    let maps = Maps {
        project: Some(project.clone()),
    };
    Ok(maps.assets(registry.take().unwrap_or_default()))
}

fn size(project: &Project, assets: &Assets, file: &str) -> Result<Size, project::Error> {
    let handle = assets.load::<Model>(file);
    let model = handle.get();
    // Without a warning, a problem means that this is only the placeholder.
    if let (Some(problem), None) = (handle.problem(), assets::Asset::warning(&*model)) {
        return Err(mistake_in(file, problem));
    }
    let read = |name| {
        project
            .files()
            .read(&name, <Model as assets::Asset>::MAX_FILE_BYTES)
    };
    let bytes = Name::new(file).and_then(read);
    let bytes = bytes.map_err(|error| mistake_in(file, error))?;
    let limits = Limits::new(project, file, &bytes, &model);
    let model = match model.skeleton {
        // The others would only copy its pictures.
        Some(_) => Arc::new(model.at_rest()),
        None => model,
    };
    let [min, max] = model.bounds().map(|corner| rounded(corner.into()));
    let triangles = model.triangles();
    Ok(Size {
        min,
        max,
        triangles,
        limits,
    })
}

/// The folders for models, as deep as they go, because maps can name those inside too.
fn model_folders(project: &Project) -> Result<Vec<String>, String> {
    let mut folders = vec!["models".to_owned()];
    let (mut done, mut count) = (0, 0);
    while let Some(folder) = folders.get(done) {
        let entries = Name::new(folder).and_then(|name| project.files().list(&name, MAX_FILES));
        let entries = match entries {
            Err(assets::Error::Missing) => Vec::new(),
            entries => entries.map_err(|error| error.to_string())?,
        };
        count += entries.len();
        if count > MAX_FILES {
            return Err(format!("has more than {MAX_FILES} files"));
        }
        let inside = entries.iter().filter(|e| e.kind == EntryKind::Folder);
        let inside: Vec<_> = inside.map(|e| format!("{folder}/{}", e.name)).collect();
        folders.extend(inside);
        done += 1;
    }
    Ok(folders)
}

/// A file that is there never counts as missing, however little of it may be read.
fn exists(project: &Project, file: &str) -> bool {
    let read = |name| project.files().read(&name, 0) != Err(assets::Error::Missing);
    Name::new(file).is_ok_and(read)
}
