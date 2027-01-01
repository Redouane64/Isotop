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
    FolderName, Line, MapPath, ModelPath, Number, PicturePath, ProgramPath, ShortName, ShortText,
    Version, number_within,
};
use crate::{Error, in_file, revision};

/// Far more than any settings need.
pub const MAX_BYTES: usize = 64 * 1024;
const MAX_MESSAGE: usize = 500;

/// One kind of settings. Each has its own file, so that sharing a project
/// shares nothing about the person or their computer.
pub trait SettingsFile: DeserializeOwned {
    const FILE: &str;
    /// Larger files are refused.
    const MAX_BYTES: usize = MAX_BYTES;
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
    /// The icon of the exported game and of its window.
    pub icon: Option<PicturePath>,
    /// The oldest version of Isotope that can use the project. Packages need it.
    pub engine: Option<Version>,
    /// The packages that the project needs, with their exact versions.
    #[serde(default)]
    pub packages: BTreeMap<FolderName, Version>,
    pub start_map: Spanned<MapPath>,
    #[serde(default)]
    pub modules: Vec<Spanned<Line>>,
    pub(crate) cameras: Option<Spanned<Vec<Spanned<Line>>>>,
    /// The one that its texts are written in, such as `en`. The game may have others.
    pub language: Option<ShortName>,
    /// The menu to show before any game runs. Without it, the first map opens.
    pub start_menu: Option<ShortName>,
    /// Whether the engine tells players that the game crashed earlier, and asks
    /// whether to show the report, as it does unless given.
    pub crash_question: Option<bool>,
    /// Without it, players of the exported game have no console.
    pub console: Option<ConsoleSettings>,
    #[serde(default)]
    play: Play,
    #[serde(default)]
    maps: BTreeMap<MapPath, Play>,
    texture_size: Option<Number<1, { HARD_LIMIT.texture_size }>>,
    #[serde(default)]
    pub models: ModelBudgets,
    #[serde(default)]
    model_types: BTreeMap<ModelPath, ModelType>,
}

/// What players of an exported game can do with the console. Whoever makes the game has
/// all of it.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields, expecting = "a table")]
pub struct ConsoleSettings {
    /// Shows the messages of the log.
    pub messages: bool,
    /// The only commands that there are. Without it, all of them.
    pub commands: Option<Vec<ShortName>>,
    /// Players can cheat while they play alone.
    pub cheats: bool,
}

impl Default for ConsoleSettings {
    fn default() -> Self {
        Self {
            messages: true,
            commands: None,
            cheats: false,
        }
    }
}

/// What a game chooses for the time while a map is open. A setting that is missing means
/// that the engine does less, not that it chooses something.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields, expecting = "a table")]
pub struct Play {
    /// The menu that Escape opens, or the controller's button for it.
    pub pause_menu: Option<ShortName>,
    /// The menu to show while the map loads, instead of a plain bar.
    pub loading_menu: Option<ShortName>,
    /// The actions of the game and their keys: a file in the folder `controls`,
    /// without its ending.
    pub controls: Option<ShortName>,
    /// The only view scripts to run: files in `view-scripts`, without their endings.
    pub view_scripts: Option<Vec<ShortName>>,
    /// Whether the engine shows its crosshair, as it does unless given. A view script
    /// can draw another one.
    pub crosshair: Option<bool>,
    /// Whether the engine shows the use key when it reaches something, as it does unless
    /// given. Players can also turn that off.
    pub use_hint: Option<bool>,
    /// Whether F3 shows frame times and more, as it does unless given.
    pub debug_view: Option<bool>,
}

impl ProjectSettings {
    /// What holds in this map: what the game chose for it, and else for all maps.
    pub fn play(&self, map: &str) -> Play {
        let own = self.maps.iter().find(|(name, _)| ***name == *map);
        let (own, all) = (own.map(|(_, play)| play.clone()), self.play.clone());
        let own = own.unwrap_or_default();
        Play {
            pause_menu: own.pause_menu.or(all.pause_menu),
            loading_menu: own.loading_menu.or(all.loading_menu),
            controls: own.controls.or(all.controls),
            view_scripts: own.view_scripts.or(all.view_scripts),
            crosshair: own.crosshair.or(all.crosshair),
            use_hint: own.use_hint.or(all.use_hint),
            debug_view: own.debug_view.or(all.debug_view),
        }
    }

    /// What the game chose for all maps, and then for single ones.
    pub fn all_play(&self) -> impl Iterator<Item = &Play> {
        [&self.play].into_iter().chain(self.maps.values())
    }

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
    HeldItem,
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
    pub held_item: Budget,
    pub large_object: Budget,
}

impl ModelBudgets {
    pub fn of(&self, kind: ModelType) -> Budget {
        match kind {
            ModelType::SmallProp => self.small_prop,
            ModelType::Character => self.character,
            ModelType::HeldItem => self.held_item,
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
            held_item: budget(5_000, 1024, 64),
            large_object: budget(10_000, 1024, 64),
        }
    }
}

#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields, expecting = "a table")]
struct ModelChanges {
    small_prop: BudgetChanges,
    character: BudgetChanges,
    held_item: BudgetChanges,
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
            held_item: apply(changes.held_item, engine.held_item),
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
    /// Moving the mouse up looks down.
    pub invert_mouse: bool,
    /// How fast the stick of a controller turns the view.
    #[serde(deserialize_with = "controller_sensitivity")]
    pub controller_sensitivity: f64,
    /// Pushing that stick up looks down.
    pub invert_controller: bool,
    /// How much larger texts and buttons are than the system asks for.
    #[serde(deserialize_with = "text_size")]
    pub text_size: f64,
    /// From the top of the picture to the bottom, in degrees.
    #[serde(deserialize_with = "field_of_view")]
    pub field_of_view: f64,
    /// The name of a file with translations, or empty for the language of the system. Not
    /// every game has it.
    pub language: ShortText,
    /// What others should call them. If it is empty, the server chooses.
    pub player_name: ShortText,
    /// Shows the use key below the crosshair when it reaches something.
    pub use_hint: bool,
    pub volume: Volume,
}

/// How loud everything is, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Volume {
    /// Changes all of the others.
    #[serde(deserialize_with = "volume")]
    pub all: f64,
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
            all: 1.0,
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
            invert_mouse: false,
            controller_sensitivity: 3.0,
            invert_controller: false,
            text_size: 1.0,
            field_of_view: 69.0,
            language: ShortText::new("").expect("it may be empty"),
            player_name: ShortText::new("").expect("it may be empty"),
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

fn controller_sensitivity<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    number_within(deserializer, 0.1..=10.0)
}

fn text_size<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    number_within(deserializer, 0.75..=2.0)
}

fn field_of_view<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    number_within(deserializer, 50.0..=90.0)
}

/// What suits one computer. These can name a program to run, so they are never
/// read from a project, which could come from a stranger.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MachineSettings {
    /// The only renderer to use. Otherwise it is the first that works.
    pub renderer: Option<Line>,
    pub full_screen: bool,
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

/// Where a person's own files for one game are: what they chose, and their saved games.
/// `name` is that of the project, and every other name has another folder. Projects with the
/// same name share one, so that a game finds its files after an update.
pub fn game_folder(user_folder: &Path, name: &Line) -> PathBuf {
    // Not every system can have a folder with any name, and some mix up `Hall` and
    // `hall`. So a part of the name is only there for people to read.
    let words: Vec<String> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let mut folder: String = words.join("-").chars().take(32).collect();
    if !folder.is_empty() {
        folder.push('-');
    }
    folder.push_str(&revision(name.as_bytes()));
    user_folder.join("games").join(folder)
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
    if bytes.len() > S::MAX_BYTES {
        let max = S::MAX_BYTES;
        return Err(fail(None, &format!("is larger than {max} bytes")));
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
pub fn line_at(bytes: &[u8], position: usize) -> usize {
    let before = &bytes[..position.min(bytes.len())];
    1 + before.iter().filter(|b| **b == b'\n').count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn a_map_can_choose_something_else() {
        let start = "format = 1\nname = 'a'\nversion = '1.0.0'\nauthor = 'a'\nlicense = 'a'\n\
            start_map = 'maps/a.map'\n";
        let choices = "start_menu = 'main'\n[play]\npause_menu = 'pause'\ncontrols = 'usual'\n\
            debug_view = false\n[maps.'maps/b.map']\npause_menu = 'other'\nview_scripts = []\n";
        let settings: ProjectSettings = parse(format!("{start}{choices}").as_bytes()).unwrap();
        let (a, b) = (settings.play("maps/a.map"), settings.play("maps/b.map"));
        assert_eq!(a.pause_menu.as_deref(), Some("pause"));
        assert_eq!(a.view_scripts, None);
        assert_eq!(b.pause_menu.as_deref(), Some("other"));
        assert_eq!(b.controls.as_deref(), Some("usual"));
        assert_eq!(b.view_scripts, Some(vec![]));
        assert_eq!(b.debug_view, Some(false));
        let settings: ProjectSettings = parse(start.as_bytes()).unwrap();
        assert_eq!(settings.play("maps/a.map"), Play::default());
        for wrong in ["start_menu = 'Main'", "[play]\nmenu = 'a'", "[maps.a]"] {
            let text = format!("{start}{wrong}");
            assert!(
                parse::<ProjectSettings>(text.as_bytes()).is_err(),
                "{wrong}"
            );
        }
    }

    #[test]
    fn every_game_has_a_folder_of_its_own() {
        let folder = |name: &str| {
            let path = game_folder(Path::new("u"), &Line::new(name).unwrap());
            assert_eq!(path.parent(), Some(Path::new("u/games")), "{name}");
            path.file_name().unwrap().to_str().unwrap().to_string()
        };
        // It must stay the same forever, or players lose what is in it.
        assert_eq!(folder("Hall 2: Exit"), "hall-2-exit-4af3cdd5cfecb735");
        let long = "x".repeat(100);
        let names = [
            "a",
            "A",
            "a.",
            "a b",
            "a/b",
            "../a",
            "aux",
            "AUX",
            "é",
            "e\u{301}",
            "日本",
            "日",
            "?",
            "a:b",
            &long,
            &long[1..],
        ];
        let folders: BTreeSet<String> = names.iter().map(|name| folder(name)).collect();
        assert_eq!(folders.len(), names.len());
        assert!(
            folders
                .iter()
                .all(|folder| assets::is_portable_name(folder))
        );
    }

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
