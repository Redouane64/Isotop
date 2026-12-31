// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::de::{DeserializeOwned, Deserializer};
use serde::{Deserialize, Serialize};
use serde_spanned::Spanned;

use crate::values::{
    FolderName, Line, MapPath, ModelPath, Number, ProgramPath, Version, number_within,
};
use crate::{Error, in_file};

/// Far more than any settings need.
pub const MAX_BYTES: usize = 64 * 1024;
const MAX_MESSAGE: usize = 500;

/// One kind of settings. Each has its own file, so that sharing a project
/// shares nothing about the person or their computer.
pub trait SettingsFile: DeserializeOwned {
    const FILE: &str;
    /// The settings that must be there, and what belongs in them.
    const REQUIRED: &[(&str, &str)] = &[];
}

/// What the game is. Everybody who works on it shares these.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectSettings {
    /// Raised when old files can't be read any more.
    #[serde(rename = "format")]
    _format: Number<1, 1>,
    pub name: Line,
    pub version: Version,
    pub author: Line,
    pub license: Line,
    /// The oldest version of Isotope that can use the project. Packages need it.
    pub engine: Option<Version>,
    /// The packages that the project needs, with their exact versions.
    #[serde(default)]
    pub packages: BTreeMap<FolderName, Version>,
    pub start_map: Spanned<MapPath>,
    #[serde(default)]
    pub modules: Vec<Spanned<Line>>,
    pub(crate) cameras: Option<Spanned<Vec<Spanned<Line>>>>,
    texture_size: Option<Number<1, { HARD_LIMIT.texture_size }>>,
    #[serde(default)]
    pub models: ModelBudgets,
    #[serde(default)]
    model_types: BTreeMap<ModelPath, ModelType>,
}

impl ProjectSettings {
    /// Largest width and height of a texture in a map. Larger ones are reduced.
    pub fn texture_size(&self) -> u32 {
        self.texture_size
            .map_or(HARD_LIMIT.texture_size, |size| size.0)
    }

    /// The models that it names.
    pub(crate) fn model_names(&self) -> impl Iterator<Item = &str> {
        self.model_types.keys().map(|name| &**name)
    }

    /// Which budget the model with this name has, unless the project leaves it open.
    pub fn model_type(&self, name: &str) -> Option<ModelType> {
        let mut types = self.model_types.iter();
        let named = types.find(|(model, _)| ***model == *name);
        // The one that shows the players.
        let player = || (name == "models/player.glb").then_some(ModelType::Character);
        named.map(|(_, kind)| *kind).or_else(player)
    }
}

impl SettingsFile for ProjectSettings {
    const FILE: &str = "isotope.toml";
    const REQUIRED: &[(&str, &str)] = &[
        ("format", "1"),
        ("name", Line::EXPECTED),
        ("version", Version::EXPECTED),
        ("author", Line::EXPECTED),
        ("license", Line::EXPECTED),
        ("start_map", MapPath::EXPECTED),
    ];
}

/// What a model is for. That decides how detailed it may be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ModelType {
    #[default]
    SmallProp,
    Character,
    HeldWeapon,
    LargeObject,
}

/// The most detail a type of model may have.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Budget {
    pub triangles: u32,
    /// Width and height of the largest texture, in pixels.
    pub texture_size: u32,
    pub bones: u32,
}

/// Part of the engine, because it protects players from harmful downloads. No
/// setting can raise it.
pub const HARD_LIMIT: Budget = Budget {
    triangles: assets::Model::MAX_TRIANGLES as u32,
    texture_size: assets::Texture::MAX_SIZE,
    bones: assets::Skeleton::MAX_BONES as u32,
};

/// The default holds the engine's own budgets.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(from = "ModelChanges")]
pub struct ModelBudgets {
    pub small_prop: Budget,
    pub character: Budget,
    pub held_weapon: Budget,
    pub large_object: Budget,
}

impl ModelBudgets {
    pub fn of(&self, kind: ModelType) -> Budget {
        match kind {
            ModelType::SmallProp => self.small_prop,
            ModelType::Character => self.character,
            ModelType::HeldWeapon => self.held_weapon,
            ModelType::LargeObject => self.large_object,
        }
    }
}

impl Default for ModelBudgets {
    fn default() -> Self {
        let budget = |triangles, texture_size, bones| Budget {
            triangles,
            texture_size,
            bones,
        };
        Self {
            small_prop: budget(1_500, 512, 16),
            character: budget(5_000, 1024, 64),
            held_weapon: budget(5_000, 1024, 64),
            large_object: budget(10_000, 1024, 64),
        }
    }
}

#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields, expecting = "a table")]
struct ModelChanges {
    small_prop: BudgetChanges,
    character: BudgetChanges,
    held_weapon: BudgetChanges,
    large_object: BudgetChanges,
}

#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields, expecting = "a table")]
struct BudgetChanges {
    triangles: Option<Number<1, { HARD_LIMIT.triangles }>>,
    texture_size: Option<Number<1, { HARD_LIMIT.texture_size }>>,
    bones: Option<Number<0, { HARD_LIMIT.bones }>>,
}

impl From<ModelChanges> for ModelBudgets {
    fn from(changes: ModelChanges) -> Self {
        let apply = |changes: BudgetChanges, budget: Budget| Budget {
            triangles: changes.triangles.map_or(budget.triangles, |n| n.0),
            texture_size: changes.texture_size.map_or(budget.texture_size, |n| n.0),
            bones: changes.bones.map_or(budget.bones, |n| n.0),
        };
        let engine = Self::default();
        Self {
            small_prop: apply(changes.small_prop, engine.small_prop),
            character: apply(changes.character, engine.character),
            held_weapon: apply(changes.held_weapon, engine.held_weapon),
            large_object: apply(changes.large_object, engine.large_object),
        }
    }
}

/// What a person likes, on any computer and in any game.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlayerSettings {
    /// On the scale that Half-Life uses.
    #[serde(deserialize_with = "sensitivity")]
    pub mouse_sensitivity: f64,
    /// Shows the use key below the crosshair when it reaches something.
    pub use_hint: bool,
    pub volume: Volume,
}

/// How loud everything is, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Volume {
    /// Everything in the world.
    #[serde(deserialize_with = "volume")]
    pub effects: f64,
    #[serde(deserialize_with = "volume")]
    pub music: f64,
    /// Such as the click of the use key.
    #[serde(deserialize_with = "volume")]
    pub interface: f64,
}

impl Default for Volume {
    fn default() -> Self {
        Self {
            effects: 1.0,
            music: 0.5,
            interface: 1.0,
        }
    }
}

impl Default for PlayerSettings {
    fn default() -> Self {
        Self {
            mouse_sensitivity: 3.0,
            use_hint: true,
            volume: Volume::default(),
        }
    }
}

impl SettingsFile for PlayerSettings {
    const FILE: &str = "player.toml";
}

fn volume<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    number_within(deserializer, 0.0..=1.0)
}

fn sensitivity<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    number_within(deserializer, 0.1..=20.0)
}

/// What suits one computer. These can name a program to run, so they are never
/// read from a project, which could come from a stranger.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MachineSettings {
    /// The only renderer to use. Otherwise it is the first that works.
    pub renderer: Option<Line>,
    /// The Blender to use, or its folder. Otherwise it is searched for.
    pub blender: Option<ProgramPath>,
}

impl SettingsFile for MachineSettings {
    const FILE: &str = "machine.toml";
}

/// Reads the player's or the machine's settings from the [`user_folder`]. A
/// missing file means the defaults.
pub fn load<S: SettingsFile + Default>(folder: &Path) -> Result<S, Error> {
    let path = folder.join(S::FILE);
    match path.try_exists() {
        Ok(false) => Ok(S::default()),
        _ => {
            let bytes = assets::read_file(&path, MAX_BYTES);
            parse(&bytes.map_err(|error| in_file(S::FILE, error))?)
        }
    }
}

/// Where player and machine settings are kept. `None` if the system does not
/// say where this person's files belong.
pub fn user_folder() -> Option<PathBuf> {
    user_folder_from(std::env::consts::OS, |name| std::env::var_os(name))
}

fn user_folder_from(os: &str, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let folder = |name| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
    match os {
        "windows" => Some(folder("APPDATA")?.join("Isotope")),
        "macos" => Some(folder("HOME")?.join("Library/Application Support/Isotope")),
        _ => {
            let config =
                folder("XDG_CONFIG_HOME").or_else(|| Some(folder("HOME")?.join(".config")));
            Some(config?.join("isotope"))
        }
    }
}

/// Where this person's programs keep what they can make again, outside any
/// project. `None` if the system does not say.
pub fn cache_folder() -> Option<PathBuf> {
    cache_folder_from(std::env::consts::OS, |name| std::env::var_os(name))
}

fn cache_folder_from(os: &str, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let folder = |name| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
    match os {
        "windows" => Some(folder("LOCALAPPDATA")?.join("Isotope/cache")),
        "macos" => Some(folder("HOME")?.join("Library/Caches/Isotope")),
        _ => {
            let cache = folder("XDG_CACHE_HOME").or_else(|| Some(folder("HOME")?.join(".cache")));
            Some(cache?.join("isotope"))
        }
    }
}

pub fn parse<S: SettingsFile>(bytes: &[u8]) -> Result<S, Error> {
    let fail = |at: Option<usize>, message: &str| {
        Error::new(S::FILE, at.map(|at| line_at(bytes, at)), message)
    };
    if bytes.len() > MAX_BYTES {
        return Err(fail(None, &format!("is larger than {MAX_BYTES} bytes")));
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|error| fail(Some(error.valid_up_to()), "this is not UTF-8 text"))?;
    toml_edit::de::from_str(text).map_err(|error| {
        // It can repeat text from the file, of any length and with control codes.
        let shown = |c: char| if c.is_control() { ' ' } else { c };
        let mut message: String = error
            .message()
            .chars()
            .map(shown)
            .take(MAX_MESSAGE)
            .collect();
        let mut fix = message
            .rsplit_once(", expected ")
            .map(|(_, expected)| format!("write {expected}"));
        for (name, expected) in S::REQUIRED {
            if message == format!("missing field `{name}`") {
                message += &format!(", expected {expected}");
                fix = Some(format!("add {name}: {expected}"));
            }
        }
        Error {
            fix,
            ..fail(error.span().map(|span| span.start), &message)
        }
    })
}

/// The line that holds the byte at this position.
pub(crate) fn line_at(bytes: &[u8], position: usize) -> usize {
    let before = &bytes[..position.min(bytes.len())];
    1 + before.iter().filter(|b| **b == b'\n').count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_settings_go_where_each_system_keeps_them() {
        let root = if cfg!(windows) { "C:/u" } else { "/u" };
        let find = |os, set: &'static [&str]| {
            let folder = user_folder_from(os, |name| {
                set.contains(&name).then(|| format!("{root}/{name}").into())
            });
            folder.map(|f| f.to_str().unwrap()[root.len()..].replace('\\', "/"))
        };
        let some = |path: &str| Some(path.to_string());
        assert_eq!(find("windows", &["APPDATA"]), some("/APPDATA/Isotope"));
        assert_eq!(
            find("macos", &["HOME"]),
            some("/HOME/Library/Application Support/Isotope")
        );
        assert_eq!(find("linux", &["HOME"]), some("/HOME/.config/isotope"));
        assert_eq!(
            find("linux", &["HOME", "XDG_CONFIG_HOME"]),
            some("/XDG_CONFIG_HOME/isotope")
        );
        assert_eq!(find("linux", &[]), None);

        let cache = |os| cache_folder_from(os, |name| Some(format!("{root}/{name}").into()));
        let cache = |os| cache(os).map(|f| f.to_str().unwrap()[root.len()..].replace('\\', "/"));
        assert_eq!(cache("windows"), some("/LOCALAPPDATA/Isotope/cache"));
        assert_eq!(cache("macos"), some("/HOME/Library/Caches/Isotope"));
        assert_eq!(cache("linux"), some("/XDG_CACHE_HOME/isotope"));
        let relative = user_folder_from("linux", |_| Some("somewhere".into()));
        assert_eq!(relative, None);
    }
}
