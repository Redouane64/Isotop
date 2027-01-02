// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Scripts that run in the game of each player and add to what that player sees
//! and hears, in whatever language. They get a copy of what the client knows, and
//! return what to show, and what to ask the program for, as a menu can.
//! `docs/view-scripts.md` describes them for people who write scripts.

mod blocks;
mod functions;
mod talk;

pub use blocks::{Back, BlockPart, BlockText, TextBlock};
pub use functions::{Host, functions};

use content::Maps;
use controls::Key;
use glam::{Vec2, Vec3};
use project::ShortName;
use requests::Request;
use script_api::{Error, Functions, Languages, Limits, MAX_SOURCE_BYTES, Problem, Script};
use settings::Value;
use std::collections::BTreeMap;
use std::mem;
use std::sync::Arc;
use std::time::{Duration, Instant};
use texts::Translation;
use world::{HeardText, ListedPlayer, ScreenPlace, ScreenText};

/// The function of a script that the engine calls.
const DRAW: &str = "draw";
/// From one call to the next. Faster screens show the same things again.
const STEP: Duration = Duration::from_nanos(1_000_000_000 / 60);
/// Bytes for each script.
const MEMORY: usize = 4 << 20;
/// To load all scripts, before the game starts. Each gets an equal part.
const LOAD_TIME: Duration = Duration::from_secs(2);
/// The same for those that changed while the game runs, which waits for them.
const RELOAD_TIME: Duration = Duration::from_millis(250);
/// Texts, their parts and boxes of all scripts together. Each gets an equal part.
const MAX_SHAPES: usize = 256;
/// 3D world sprites of all scripts together. Each gets an equal part.
const MAX_SPRITES: usize = 128;
/// Bytes of all texts together, in equal parts too. The time limits don't include
/// what it takes to draw them. Two scripts can each show 10 texts of players with names.
const MAX_TEXT: usize = 8192;
/// A script that makes a mistake or reaches a limit rests before it goes on, and twice
/// as long each time. It is never turned off for good, because the computer may just
/// have been busy. This many doublings make 4096 steps, about a minute.
const MAX_DOUBLINGS: u32 = 12;
/// Without a rest for this long, the next one is short again.
const FORGOTTEN_AFTER: Duration = Duration::from_secs(60);

/// How long a picture waits for scripts.
#[derive(Clone, Copy, Debug)]
pub struct Times {
    /// For all scripts together. The last call that begins within this time may
    /// still take as long as `call`.
    pub step: Duration,
    /// For one call of a script.
    pub call: Duration,
}

impl Default for Times {
    fn default() -> Self {
        Self {
            step: Duration::from_millis(2),
            call: Duration::from_millis(4),
        }
    }
}

/// Properties that the server shares, by the names of their entities and their own.
pub type SharedValues = BTreeMap<String, BTreeMap<String, world::Value>>;

/// What the player's own client knows and scripts can read.
#[derive(Clone, Debug, Default)]
pub struct Known {
    /// The middle of the feet.
    pub place: Vec3,
    /// In metres a second.
    pub speed: Vec3,
    /// The menu of the game that lies over the screen, by name.
    pub menu: Option<String>,
    /// What the player holds.
    pub item: Option<HeldItem>,
    /// What the server keeps on the screen.
    pub texts: Vec<(ScreenPlace, ScreenText)>,
    pub shared: Arc<SharedValues>,
    /// Everyone in the game.
    pub players: Arc<Vec<ListedPlayer>>,
    /// The last ones, the newest last.
    pub heard: Arc<Vec<HeardText>>,
    /// All actions of the game, by name.
    pub actions: BTreeMap<String, Action>,
    /// What the player chose, or else the game or the engine, by the names of the settings.
    pub settings: BTreeMap<String, Value>,
    /// What this player reads instead of the texts of the game.
    pub translation: Arc<Translation>,
    /// What the window shows, for `screen_size` and `text_width`.
    pub screen: Screen,
}

/// The window of the player, as it is in the picture that shows what the scripts draw.
#[derive(Clone, Debug)]
pub struct Screen {
    /// Of the whole window, in units of the interface.
    pub size: Vec2,
    /// How many pixels a unit has: `ui::Ui::scale`.
    pub scale: f32,
    /// The fonts of the game with their names, as `ui::Ui::set_fonts` got them. When they
    /// change, hand over another list.
    pub fonts: Fonts,
}

pub type Fonts = Arc<Vec<(String, Arc<ui::Font>)>>;

impl Default for Screen {
    /// The smallest window, with the engine's own fonts.
    fn default() -> Self {
        Self {
            size: ui::MIN_SCREEN,
            scale: 1.0,
            fonts: Fonts::default(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct HeldItem {
    pub name: String,
    /// What the script of the item keeps, by name. Empty without a script.
    pub values: Vec<(String, f32)>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Action {
    /// The first of its keys, as they are now.
    pub key: Option<Key>,
    /// `None` if the engine or the program does something for it, and not the game.
    pub own: Option<Pressed>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Pressed {
    /// Also if that was only for a moment since the last [`ViewScripts::run`].
    pub is_held: bool,
    /// Since then.
    pub was_pressed: bool,
}

/// How a 3D sprite drawn by a view script mixes with what is behind it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpriteBlend {
    #[default]
    Alpha,
    Add,
    Multiply,
}

/// A flat picture in the 3D world that always faces the camera, drawn by a view script.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldSprite {
    pub picture: String,
    pub position: Vec3,
    pub size: [f32; 2],
    /// Red, green, blue and alpha from 0 to 1.
    pub color: [f32; 4],
    pub brightness: f32,
    pub blend: SpriteBlend,
}

/// Something that a script draws.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// `None` for the middle of the screen.
    pub place: Option<ScreenPlace>,
    /// To the right and down from there, in units of the interface.
    pub offset: Vec2,
    /// Red, green, blue and alpha. Blocks have colors of their own.
    pub color: [u8; 4],
    pub form: Form,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Form {
    Text {
        text: ScreenText,
        size: f32,
        /// `None` for the normal one.
        font: Option<ShortName>,
    },
    Box {
        size: Vec2,
        /// The radius of its corners.
        corner: f32,
    },
    Block(TextBlock),
}

/// The scripts of a project that run beside the picture.
#[derive(Default)]
pub struct ViewScripts {
    shared: Shared,
    host: Host,
    scripts: Vec<Running>,
    /// The text of each file as it was tried last, also if that failed.
    tried: BTreeMap<String, String>,
    /// The script that comes first in the next step.
    turn: usize,
    /// When the next step begins.
    next: Duration,
}

/// What all scripts have in common.
#[derive(Default)]
struct Shared {
    languages: Languages,
    functions: Functions<Host>,
    times: Times,
}

struct Running {
    file: String,
    source: String,
    /// `None` after a limit, until it is loaded again.
    script: Option<Script>,
    /// How often it had to rest lately.
    stops: u32,
    /// When its last rest ends.
    rests_until: Duration,
    /// What it drew last.
    shapes: Vec<Shape>,
    sprites: Vec<WorldSprite>,
}

/// Loads the view scripts of a project: those that it chose for a map, or all without
/// one. A script with a mistake is left out, which the errors and the log explain.
pub fn load(
    maps: &Maps,
    map: Option<&str>,
    languages: &Languages,
) -> (ViewScripts, Vec<project::Error>) {
    let (files, errors) = files(maps, map);
    let (scripts, mistakes) = ViewScripts::new(files, languages, Times::default());
    (scripts, content::left_out_scripts(errors, mistakes))
}

/// The names and texts of the view scripts that [`load`] loads, as they are now, and what
/// is wrong with their files.
pub fn files(maps: &Maps, map: Option<&str>) -> (Vec<(String, String)>, Vec<project::Error>) {
    let Some(project) = &maps.project else {
        return Default::default();
    };
    let (mut files, mut errors) = project.read_view_scripts(MAX_SOURCE_BYTES);
    if let Some(chosen) = map.and_then(|map| project.settings.play(map).view_scripts) {
        for name in &chosen {
            if !files.iter().any(|(file, _)| name_of(file) == &**name) {
                errors.push(project::Error {
                    file: format!("view-scripts/{}", &**name),
                    line: None,
                    message: "isotope.toml names this view script, but there is no such file"
                        .into(),
                    fix: None,
                });
            }
        }
        files.retain(|(file, _)| chosen.iter().any(|name| name_of(file) == &**name));
    }
    (files, errors)
}

/// Without the folder and the ending.
fn name_of(file: &str) -> &str {
    let (_, name) = file.rsplit_once('/').unwrap_or(("", file));
    name.rsplit_once('.').map_or(name, |(name, _)| name)
}

impl ViewScripts {
    /// The file of each script that runs, sorted, with those of packages last.
    pub fn files(&self) -> impl Iterator<Item = &str> {
        self.scripts.iter().map(|script| &*script.file)
    }

    /// `files` have the name and the text of each script. The ending of the name
    /// says which language it is in.
    pub fn new(
        files: Vec<(String, String)>,
        languages: &Languages,
        times: Times,
    ) -> (Self, Vec<Error>) {
        let mut new = Self {
            shared: Shared {
                languages: languages.clone(),
                functions: functions(),
                times,
            },
            ..Default::default()
        };
        let errors = new.load_changed(files, LOAD_TIME);
        (new, errors)
    }

    /// Takes over what changed in the files while the game runs. `files` are all that there
    /// are now, as in [`Self::new`]. After a mistake in one, which the errors explain once,
    /// the script from before goes on. So does one whose file is missing, because many
    /// programs delete a file for a moment to save it, unless a new file has the same name
    /// in another folder or language.
    pub fn reload(&mut self, files: Vec<(String, String)>) -> Vec<Error> {
        self.load_changed(files, RELOAD_TIME)
    }

    /// `time` is for all of them together.
    fn load_changed(&mut self, files: Vec<(String, String)>, time: Duration) -> Vec<Error> {
        let order = files.iter().enumerate();
        let order: BTreeMap<_, _> = order.map(|(i, (file, _))| (file.clone(), i + 1)).collect();
        let turn = self.scripts.get(self.turn).map(|next| next.file.clone());
        let mut changed = files;
        changed.retain(|(file, source)| self.tried.get(file) != Some(source));
        let time = time / changed.len().max(1) as u32;
        let mut errors = Vec::new();
        for (file, source) in changed {
            self.tried.insert(file.clone(), source.clone());
            match self.shared.load(&file, &source, time, &mut self.host) {
                Ok(script) => self.replace(file, source, script, &order),
                Err(error) => {
                    // The computer may just have been busy, so the next change tries it again.
                    if error.problem == Problem::TimeLimit {
                        self.tried.remove(&file);
                    }
                    errors.push(error);
                }
            }
        }
        // Those whose files are missing stay behind the one that they were behind.
        let mut last = 0;
        self.scripts.sort_by_cached_key(|running| {
            let place = order.get(&running.file);
            last = place.copied().unwrap_or(last);
            (last, place.is_none())
        });
        let turn = turn.and_then(|turn| self.files().position(|file| file == turn));
        self.turn = turn.unwrap_or(0);
        errors
    }

    /// Lets a script run instead of the one from the same file, or from a missing one with
    /// the same name. `listed` has the files that are not missing.
    fn replace(
        &mut self,
        file: String,
        source: String,
        script: Script,
        listed: &BTreeMap<String, usize>,
    ) {
        let mut new = Running {
            file,
            source,
            script: Some(script),
            stops: 0,
            rests_until: Duration::ZERO,
            shapes: Vec::new(),
            sprites: Vec::new(),
        };
        let is_same = |old: &Running| old.file == new.file;
        let is_missing = |old: &Running| {
            !listed.contains_key(&old.file) && name_of(&old.file) == name_of(&new.file)
        };
        let place = self.scripts.iter().position(is_same);
        let place = place.or_else(|| self.scripts.iter().position(is_missing));
        let Some(old) = place.map(|place| &mut self.scripts[place]) else {
            self.scripts.push(new);
            return;
        };
        if old.file != new.file {
            // If that file comes back, it has to be tried again.
            self.tried.remove(&old.file);
        }
        new.shapes = mem::take(&mut old.shapes);
        new.sprites = mem::take(&mut old.sprites);
        *old = new;
    }

    /// Whether [`Self::run`] would do anything now.
    pub fn is_due(&self, now: Duration) -> bool {
        now >= self.next && !self.scripts.is_empty()
    }

    /// Lets the scripts draw anew if it is time for that. Call it for every picture.
    /// Whoever finds no time left comes first in the next step.
    pub fn run(&mut self, known: Known, now: Duration) {
        if !self.is_due(now) {
            return;
        }
        let _time = measurements::time("view_scripts");
        self.next = (self.next + STEP).max(now);
        self.host.begin(known, now);
        let Shared {
            functions, times, ..
        } = &self.shared;
        let start = Instant::now();
        let count = self.scripts.len();
        for place in 0..count {
            if place > 0 && start.elapsed() >= times.step {
                break;
            }
            let running = &mut self.scripts[self.turn];
            self.turn = (self.turn + 1) % count;
            if now < running.rests_until {
                continue;
            }
            let Some(script) = &mut running.script else {
                // It draws in the next step, so that this one doesn't take longer.
                let (file, source) = (&running.file, &running.source);
                match self.shared.load(file, source, times.call, &mut self.host) {
                    Ok(script) => running.script = Some(script),
                    Err(error) => running.rest(&error, now),
                }
                continue;
            };
            self.host.begin_script(
                &running.file,
                MAX_SHAPES / count,
                MAX_TEXT / count,
                MAX_SPRITES / count,
            );
            let result = script.call(DRAW, &[], &mut functions.on(&mut self.host));
            match result {
                Ok(_) => {
                    running.shapes = mem::take(&mut self.host.shapes);
                    running.sprites = mem::take(&mut self.host.sprites);
                }
                Err(error) => {
                    // A limit has ended it. After a mistake it still knows its variables.
                    if !script.defines(DRAW) {
                        running.script = None;
                    }
                    running.rest(&error, now);
                }
            }
        }
    }

    /// What is on the screen now, from back to front.
    pub fn shapes(&self) -> impl Iterator<Item = &Shape> {
        self.scripts.iter().flat_map(|running| &running.shapes)
    }

    /// 3D sprites that scripts placed in the world.
    pub fn sprites(&self) -> impl Iterator<Item = &WorldSprite> {
        self.scripts.iter().flat_map(|running| &running.sprites)
    }

    /// The names of the sounds that scripts have played since the last call.
    pub fn take_sounds(&mut self) -> Vec<String> {
        mem::take(&mut self.host.sounds)
    }

    /// What scripts asked the program for since the last call.
    pub fn take_requests(&mut self) -> Vec<Request> {
        mem::take(&mut self.host.requests)
    }
}

impl Shared {
    fn load(
        &self,
        file: &str,
        source: &str,
        time: Duration,
        host: &mut Host,
    ) -> Result<Script, Error> {
        let limits = Limits {
            time,
            memory: MEMORY,
        };
        let known = host.known.take();
        let loaded = (self.languages).load(file, source, limits, &mut self.functions.on(host));
        host.known = known;
        let mut script = loaded?;
        if !script.defines(DRAW) {
            return Err(Error {
                file: file.into(),
                line: None,
                problem: Problem::Failed(format!("it needs a function `{DRAW}`")),
            });
        }
        script.set_time_limit(self.times.call);
        Ok(script)
    }
}

impl Running {
    fn rest(&mut self, error: &Error, now: Duration) {
        let forgotten = now > self.rests_until + FORGOTTEN_AFTER;
        self.stops = if forgotten { 1 } else { self.stops + 1 };
        self.rests_until = now + STEP * (1 << self.stops.min(MAX_DOUBLINGS));
        // The first rest is too short to see, but later ones would show old news.
        if self.stops > 1 {
            self.shapes.clear();
            self.sprites.clear();
        }
        // Ever more rarely, so that it does not fill the log.
        if self.stops.is_power_of_two() {
            tracing::warn!(%error, times = self.stops, "a view script rests for a while");
        }
    }
}
