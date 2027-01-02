// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the maps of a project can use, and the command that lists it.

use crate::maps::rounded;
use crate::names::{MAX_FILES, Word, find_uses, find_words};
use crate::packs::mistake_in;
use crate::reduce::Limits;
use crate::sound_details::{music_details, sound_details};
use assets::{
    Assets, EntryKind, Lighter, Material, Model, Name, Source, heavier_file, lighter_files,
};
use audio_api::MusicFormats;
use commands::{Command, Context, Error};
use content::{Maps, OWN_TEXTURES};
use editor_api::{AssetKind, SoundDetails};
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

/// All that a project can use, by kind and name.
pub type Files = [(Kind, BTreeMap<String, Origin>); 5];

/// Reads only the names of files.
pub fn files(project: &Project) -> Result<Files, project::Error> {
    let mut files = Kind::ALL.map(|kind| match kind {
        Kind::Texture => (kind, own_textures()),
        _ => (kind, BTreeMap::new()),
    });
    for (kind, found) in &mut files {
        found.extend(kind.files(project)?);
    }
    Ok(files)
}

/// What the project does with its files.
pub struct Known {
    /// The files that something uses. Not all of them have to be there.
    pub used: BTreeSet<String>,
    /// Files that something names, but that are not there, sorted.
    pub missing: Vec<Missing>,
    /// What only these files use is not in `used`.
    mistakes: Vec<project::Error>,
}

/// Reads all maps, materials and scripts for it, which can take long.
pub fn find_used(project: &Project, files: &Files) -> Result<Known, Error> {
    let Uses { uses, mistakes } = find_uses(project.clone())?;
    let own_sounds = game_client::own_sounds().map(|name| Kind::Sound.file(&name));
    let mut missing = BTreeMap::new();
    for found in &uses {
        // `find_uses` also names the texture that a map means if it has no material.
        let kinds = Kind::ALL.into_iter().filter(|kind| *kind != Kind::Material);
        let named = kinds.filter_map(|kind| Some((kind, kind.name(&found.name)?)));
        for (kind, name) in named {
            let is_own = kind == Kind::Texture && OWN_TEXTURES.contains(&name);
            if !is_own
                && !own_sounds.contains(&found.name)
                && !missing.contains_key(&found.name)
                && !exists(project, &found.name)
            {
                let what = Missing {
                    kind,
                    file: found.name.clone(),
                    used_by: found.file.clone(),
                    line: found.line,
                };
                missing.insert(&found.name, what);
            }
        }
    }
    let missing = missing.into_values().collect();
    let mut used: BTreeSet<String> = uses.into_iter().map(|found| found.name).collect();
    used.insert(animations::PLAYER_MODEL.into());
    used.extend(own_sounds);
    find_words(project, &mut |_, _, word| {
        let Word::Any(text) = word else { return };
        // A list of names too, such as the sounds of a `random_sound`.
        for word in [text].into_iter().chain(text.split_whitespace()) {
            let has = files.iter().filter(|(_, files)| files.contains_key(word));
            used.extend(has.map(|(kind, _)| kind.file(word)));
        }
    })?;
    // Marks of scripts choose another picture for each surface by themselves: `scorch_metal`
    // instead of `scorch`.
    for (kind, files) in files {
        if matches!(kind, Kind::Material | Kind::Texture) {
            let is_used = |name: &str| {
                let mut ends = name.match_indices('_').map(|(end, _)| &name[..end]);
                ends.any(|name| used.contains(&kind.file(name)))
            };
            let versions = files.keys().filter(|name| is_used(name));
            let versions: Vec<_> = versions.map(|name| kind.file(name)).collect();
            used.extend(versions);
        }
    }
    // Nothing names the lighter versions that an artist made, but their models need them.
    for (kind, files) in files.iter().filter(|(kind, _)| *kind == Kind::Model) {
        let versions = files.keys().map(|name| kind.file(name));
        let versions =
            versions.filter(|file| heavier_file(file).is_some_and(|f| used.contains(&f)));
        let versions: Vec<_> = versions.collect();
        used.extend(versions);
    }
    Ok(Known {
        used,
        missing,
        mistakes,
    })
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
         model, it also says how large each is and how it compares with the limits of its \
         type, and with sound or music how long. A map places one with a line such as: model \
         NAME at 1 2 0.",
        list_assets,
    )]
}

#[derive(Deserialize, JsonSchema)]
struct ListAssets {
    /// Name of the project's folder.
    folder: String,
    /// Lists only this kind. All unless given. Only model gives the size and limits of
    /// models, and only sound and music the length of those, because all of them have to be
    /// read for it.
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
pub enum Kind {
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

    /// Maps don't say which of a material and a texture they mean.
    pub fn in_panel(self) -> AssetKind {
        match self {
            Self::Material | Self::Texture => AssetKind::Material,
            Self::Model => AssetKind::Model,
            Self::Sound => AssetKind::Sound,
            Self::Music => AssetKind::Music,
        }
    }

    pub fn file(self, name: &str) -> String {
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
    /// Only with the kind sound or music, and not if the file is broken: how long it
    /// lasts.
    #[serde(skip_serializing_if = "Option::is_none")]
    seconds: Option<f64>,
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
    /// What games show instead where it is far away, the less light one first. Left out if
    /// there is none that looks the same, and for a file that is such a version itself.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    lighter: Vec<LighterSize>,
}

/// How large a lighter version of a model is.
#[derive(Serialize, JsonSchema)]
struct LighterSize {
    /// How many triangles it has.
    triangles: usize,
    /// The file, if an artist made it. Otherwise the game makes it from the model.
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct Missing {
    /// The kind of file.
    pub kind: Kind,
    /// The file that is not there.
    pub file: String,
    /// What names it first.
    pub used_by: String,
    /// The line there, if it is known.
    pub line: Option<usize>,
}

fn list_assets(context: &Context, input: ListAssets) -> Result<AssetList, Error> {
    let folder = &input.folder;
    let project = context.get::<Workspace>()?.open(folder)?;
    let contains = input.contains.to_lowercase();
    let is_wanted = |kind: Kind, name: &str| {
        input.kind.is_none_or(|wanted| wanted == kind) && name.to_lowercase().contains(&contains)
    };
    let files = files(&project).map_err(|error| error.inside(folder))?;
    let known = find_used(&project, &files)?;
    let Known { used, mistakes, .. } = known;
    let mut mistakes = mistakes;
    let missing = known.missing.into_iter().filter(|missing| {
        let name = missing.kind.name(&missing.file);
        name.is_some_and(|name| is_wanted(missing.kind, name))
    });

    let files = files.into_iter();
    let assets = files.flat_map(|(kind, files)| files.into_iter().map(move |file| (kind, file)));
    let assets: Vec<_> = assets
        .filter(|(kind, (name, _))| is_wanted(*kind, name))
        .collect();
    let count = assets.len();
    let assets = assets.into_iter().skip(input.skip).take(MAX_SHOWN);
    let contents = match input.kind {
        Some(Kind::Model | Kind::Sound | Kind::Music) => Some(contents_of(&project)?),
        _ => None,
    };
    let assets = assets.map(|(kind, (name, origin))| {
        let file = kind.file(&name);
        let (mut size, mut seconds) = (None, None);
        if let Some((assets, music)) = &contents {
            let read = match kind {
                Kind::Sound => length(sound_details(assets, &file)).map(|n| seconds = n),
                Kind::Music => length(music_details(assets, music, &file)).map(|n| seconds = n),
                _ => self::size(&project, assets, &file).map(|found| size = Some(found)),
            };
            mistakes.extend(read.err());
        }
        Asset {
            used: used.contains(&file),
            size,
            seconds,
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
        missing: missing.take(MAX_PROBLEMS).collect(),
        mistakes: mistakes.map(|error| error.inside(folder).into()).collect(),
    })
}

/// What reads the files of a project.
fn contents_of(project: &Project) -> Result<(Assets, MusicFormats), Error> {
    let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
    let maps = Maps {
        project: Some(project.clone()),
    };
    let assets = maps.assets(registry.take().unwrap_or_default());
    Ok((assets, registry.take().unwrap_or_default()))
}

/// In seconds. `None` if the file doesn't say it.
fn length(read: Result<SoundDetails, project::Error>) -> Result<Option<f64>, project::Error> {
    let seconds = f64::from(read?.seconds);
    Ok((seconds > 0.0).then(|| (seconds * 1000.0).round() / 1000.0))
}

fn size(project: &Project, assets: &Assets, file: &str) -> Result<Size, project::Error> {
    let model = read_model(assets, file)?;
    let read = |name| {
        project
            .files()
            .read(&name, <Model as assets::Asset>::MAX_FILE_BYTES)
    };
    let bytes = Name::new(file).and_then(read);
    let bytes = bytes.map_err(|error| mistake_in(file, error))?;
    let limits = Limits::new(project, file, &bytes, &model);
    let lighter = lighter_sizes(project, assets, file, &model);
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
        lighter,
    })
}

fn read_model(assets: &Assets, file: &str) -> Result<Arc<Model>, project::Error> {
    let handle = assets.load::<Model>(file);
    let model = handle.get();
    // Without a warning, a problem means that this is only the placeholder.
    match (handle.problem(), assets::Asset::warning(&*model)) {
        (Some(problem), None) => Err(mistake_in(file, problem)),
        _ => Ok(model),
    }
}

fn lighter_sizes(
    project: &Project,
    assets: &Assets,
    file: &str,
    model: &Model,
) -> Vec<LighterSize> {
    let Some(files) = lighter_files(file) else {
        return Vec::new();
    };
    let made = assets.load::<Lighter>(file).get();
    let mut sizes: Vec<LighterSize> = Vec::new();
    for (file, made) in files.into_iter().zip(made.of(model)) {
        // The list also has this file, with what is wrong with it.
        let own = exists(project, &file).then(|| read_model(assets, &file).ok());
        let size = match (own.flatten(), made) {
            (Some(own), _) => LighterSize {
                triangles: own.triangles(),
                file: Some(file),
            },
            (None, Some(made)) => LighterSize {
                triangles: made.triangles(),
                file: None,
            },
            (None, None) => continue,
        };
        // Games use one that they make only if it is lighter than what comes before it.
        let before = sizes
            .last()
            .map_or(model.triangles(), |last| last.triangles);
        if size.file.is_some() || size.triangles < before {
            sizes.push(size);
        }
    }
    sizes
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
