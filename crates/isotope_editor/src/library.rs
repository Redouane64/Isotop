// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the maps of a project can use, and the command that lists it.

use crate::names::{MAX_FILES, Word, find_uses, find_words};
use assets::{Material, Name, Source};
use commands::{Command, Context, Error};
use content::OWN_TEXTURES;
use project::{Project, Uses, Warning, Workspace};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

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
         whether anything uses it, and which files are named but missing.",
        list_assets,
    )]
}

#[derive(Deserialize, JsonSchema)]
struct ListAssets {
    /// Name of the project's folder.
    folder: String,
    /// Lists only this kind. All unless given.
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
        let files = project.files_in(folder, MAX_FILES);
        let files = files.map_err(|message| project::Error {
            file: folder.into(),
            line: None,
            message,
            fix: None,
        })?;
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
    /// What maps, weapons and other files call it.
    name: String,
    /// The file that it comes from, or nothing if it is the engine's own.
    file: Option<String>,
    /// The package that the file is in, or nothing if it is the project's own.
    package: Option<String>,
    /// Whether a map, a group, a material, a model, a weapon, a script or the game
    /// itself uses it. Scripts can put names together, which is not noticed.
    used: bool,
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

    let Uses { uses, mistakes } = find_uses(project.clone())?;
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
    let assets = assets.map(|(kind, (name, origin))| Asset {
        used: used.contains(&kind.file(&name)),
        kind,
        name,
        file: origin.file,
        package: origin.package,
    });
    let mistakes = mistakes.into_iter().take(MAX_PROBLEMS);
    Ok(AssetList {
        assets: assets.collect(),
        count,
        missing: missing.into_values().take(MAX_PROBLEMS).collect(),
        mistakes: mistakes.map(|error| error.inside(folder).into()).collect(),
    })
}

/// A file that is there never counts as missing, however little of it may be read.
fn exists(project: &Project, file: &str) -> bool {
    let read = |name| project.files().read(&name, 0) != Err(assets::Error::Missing);
    Name::new(file).is_ok_and(read)
}
