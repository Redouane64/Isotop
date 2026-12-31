// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Scripts that run in the game of each player and add to what that player sees
//! and hears, in whatever language. They get a copy of what the client knows, and
//! return what to show, so they can't change the game or send anything.
//! `docs/view-scripts.md` describes them for people who write scripts.

mod functions;

pub use functions::{Host, functions};

use content::Maps;
use glam::{Vec2, Vec3};
use modules::Registry;
use script_api::{Error, Functions, Languages, Limits, MAX_SOURCE_BYTES, Problem, Script};
use std::mem;
use std::time::{Duration, Instant};
use world::{ScreenPlace, ScreenText};

/// The function of a script that the engine calls.
const DRAW: &str = "draw";
/// From one call to the next. Faster screens show the same things again.
const STEP: Duration = Duration::from_nanos(1_000_000_000 / 60);
/// Bytes for each script.
const MEMORY: usize = 4 << 20;
/// To load all scripts, before the game starts.
const LOAD_TIME: Duration = Duration::from_secs(2);
/// Texts and boxes of all scripts together. Each gets an equal part.
const MAX_SHAPES: usize = 256;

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

/// What the player's own client knows and scripts can read.
#[derive(Clone, Debug, Default)]
pub struct Known {
    /// The middle of the feet.
    pub place: Vec3,
    /// In metres a second.
    pub speed: Vec3,
    /// The name of the weapon.
    pub weapon: Option<String>,
    /// What is left in it, if it needs any.
    pub ammunition: Option<Ammunition>,
    /// What the server keeps on the screen.
    pub texts: Vec<(ScreenPlace, ScreenText)>,
}

#[derive(Clone, Copy, Debug)]
pub struct Ammunition {
    pub magazine: u16,
    pub spare: u16,
    pub is_reloading: bool,
}

/// Something that a script draws.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// `None` for the middle of the screen.
    pub place: Option<ScreenPlace>,
    /// To the right and down from there, in units of the interface.
    pub offset: Vec2,
    /// Red, green, blue and alpha.
    pub color: [u8; 4],
    pub form: Form,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Form {
    Text { text: ScreenText, size: f32 },
    Box { size: Vec2 },
}

/// The scripts of a project that run beside the picture.
#[derive(Default)]
pub struct ViewScripts {
    functions: Functions<Host>,
    times: Times,
    host: Host,
    scripts: Vec<Running>,
    /// The script that comes first in the next step.
    turn: usize,
    /// When the next step begins.
    next: Duration,
}

struct Running {
    file: String,
    /// `None` after a mistake or a limit.
    script: Option<Script>,
    /// What it drew last.
    shapes: Vec<Shape>,
}

/// Loads the view scripts of a project. A script with a mistake is left out, which
/// the errors and the log explain. Call it before anything takes the languages.
pub fn load(maps: &Maps, registry: &mut Registry) -> (ViewScripts, Vec<project::Error>) {
    let Some(project) = &maps.project else {
        return Default::default();
    };
    let (files, errors) = project.read_view_scripts(MAX_SOURCE_BYTES);
    let (scripts, mistakes) = ViewScripts::new(files, registry.slot(), Times::default());
    (scripts, content::left_out_scripts(errors, mistakes))
}

impl ViewScripts {
    /// `files` have the name and the text of each script. The ending of the name
    /// says which language it is in.
    pub fn new(
        files: Vec<(String, String)>,
        languages: &Languages,
        times: Times,
    ) -> (Self, Vec<Error>) {
        let mut new = Self {
            functions: functions(),
            times,
            ..Default::default()
        };
        let start = Instant::now();
        let mut errors = Vec::new();
        for (file, source) in files {
            let limits = Limits {
                time: LOAD_TIME.saturating_sub(start.elapsed()),
                memory: MEMORY,
            };
            let mut engine = new.functions.on(&mut new.host);
            let loaded = languages.load(&file, &source, limits, &mut engine);
            drop(engine);
            match loaded {
                Ok(mut script) if script.defines(DRAW) => {
                    script.set_time_limit(times.call);
                    new.scripts.push(Running {
                        file,
                        script: Some(script),
                        shapes: Vec::new(),
                    });
                }
                Ok(_) => errors.push(Error {
                    file,
                    line: None,
                    problem: Problem::Failed(format!("it needs a function `{DRAW}`")),
                }),
                Err(error) => errors.push(error),
            }
        }
        (new, errors)
    }

    /// Lets the scripts draw anew if it is time for that. Call it for every picture.
    /// Whoever finds no time left comes first in the next step.
    pub fn run(&mut self, known: Known, now: Duration) {
        if now < self.next {
            return;
        }
        self.next = (self.next + STEP).max(now);
        self.host.begin(known, now);
        let start = Instant::now();
        let count = self.scripts.len();
        for place in 0..count {
            if place > 0 && start.elapsed() >= self.times.step {
                break;
            }
            let running = &mut self.scripts[self.turn];
            self.turn = (self.turn + 1) % count;
            let Some(script) = &mut running.script else {
                continue;
            };
            self.host.begin_script(&running.file, MAX_SHAPES / count);
            let result = script.call(DRAW, &[], &mut self.functions.on(&mut self.host));
            running.shapes = mem::take(&mut self.host.shapes);
            if let Err(error) = result {
                tracing::warn!(%error, "a view script is turned off until the game starts again");
                running.script = None;
                running.shapes.clear();
            }
        }
    }

    /// What is on the screen now, from back to front.
    pub fn shapes(&self) -> impl Iterator<Item = &Shape> {
        self.scripts.iter().flat_map(|running| &running.shapes)
    }

    /// The names of the sounds that scripts have played since the last call.
    pub fn take_sounds(&mut self) -> Vec<String> {
        mem::take(&mut self.host.sounds)
    }
}
