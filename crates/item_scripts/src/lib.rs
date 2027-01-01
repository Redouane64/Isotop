// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Scripts that say what an item does in the hand of a player, in whatever language.
//!
//! A script runs once for each command of the player who holds its item: on the server,
//! which decides, and ahead of it on the client of that player, which goes back to the
//! state of the server and runs the commands again that it has not confirmed yet. So all
//! that a script remembers is in an [`ItemState`], and all that it does in an [`Outcome`].
//! `docs/item-scripts.md` describes them for people who write scripts.

mod functions;
mod state;

pub use functions::{Host, MAX_NAME, functions};
pub use state::{Input, ItemState, MAX_ACTIONS, MAX_VALUES, Turn};

use functions::Defined;
use script_api::{Error, Functions, Languages, Limits, Problem, Script, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::mem;
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::Item;

/// The function of a script that the engine calls.
const STEP: &str = "step";
/// Bytes for each script. They have nothing to remember.
const MEMORY: usize = 1 << 20;
/// To load all scripts, before the game starts. Each gets an equal part.
const LOAD_TIME: Duration = Duration::from_secs(2);
/// The same for those that changed while the game runs, which waits for them.
const RELOAD_TIME: Duration = Duration::from_millis(250);
/// A script that reaches limits rests before it goes on, about twice as long each time. It
/// is never turned off for good, because the computer may just have been busy. That is also
/// why the first time costs no more than the call. This many doublings make about a minute.
/// Mistakes cost no rest: otherwise one player could turn an item off for all.
const SHORTEST_REST: Duration = Duration::from_millis(33);
const MAX_DOUBLINGS: u32 = 11;
/// After so many calls in a row without a limit, the next time is like the first again. Any pause of the
/// system can end a call this short. If that counted for long, an item that many players
/// use would rest most of the time on a busy computer.
const FORGOTTEN_AFTER: u32 = 1000;

/// How long a game waits for scripts.
#[derive(Clone, Copy, Debug)]
pub struct Times {
    /// For everything between two calls of [`ItemScripts::begin`]. The last call that
    /// begins within this time may still take as long as `call`.
    pub step: Duration,
    /// For one call of a script.
    pub call: Duration,
    /// To load a script again after it reached a limit. One can do so in a step.
    pub load: Duration,
}

impl Default for Times {
    fn default() -> Self {
        Self {
            step: Duration::from_millis(4),
            call: Duration::from_millis(1),
            load: Duration::from_millis(4),
        }
    }
}

/// What a script did in one call, beside changing its state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    /// At most 4.
    pub sounds: Vec<ItemSound>,
    pub act: Option<Act>,
    pub kick: Option<Kick>,
    /// For the scripts on the server. At most 8.
    pub messages: Vec<Message>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ItemSound {
    /// A valid name for [`world::Sound`].
    pub name: String,
    /// How many metres away it becomes silent.
    pub distance: f32,
}

/// What the player does for others to see.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Begin(String),
    /// Ends the last one early.
    End,
}

/// Turns the item in the player's own view for a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kick {
    pub turn: Turn,
    pub seconds: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub name: String,
    /// At most 8 numbers, short texts, vectors, and yes or no. What the script left out
    /// between others is [`Value::Nothing`].
    pub values: Vec<Value>,
}

/// The item scripts of a project.
#[derive(Default)]
pub struct ItemScripts {
    shared: Shared,
    host: Host,
    /// By the name of the item.
    scripts: BTreeMap<String, Running>,
    /// How each file was tried last, also if that failed.
    tried: BTreeMap<String, Tried>,
    now: Duration,
    /// Since the last [`Self::begin`].
    spent: Duration,
    /// Whether a script had to be left out since then, and how often that happened.
    is_late: bool,
    late: u64,
}

/// What all scripts have in common.
#[derive(Default)]
struct Shared {
    languages: Languages,
    functions: Functions<Host>,
    times: Times,
}

#[derive(PartialEq)]
struct Tried {
    source: String,
    /// Whether another file before it in the list had the script of its item.
    is_second: bool,
}

struct Running {
    file: String,
    source: String,
    /// `None` after a limit, until it is loaded again.
    script: Option<Script>,
    defined: Arc<Defined>,
    /// How often it had to rest lately, and since it was loaded first.
    stops: u32,
    all_stops: u64,
    /// Calls that ended with a mistake since it was loaded first.
    mistakes: u64,
    /// Calls since the last rest.
    calls: u32,
    /// When its last rest ends.
    rests_until: Duration,
}

impl ItemScripts {
    /// `files` have the name and the text of each script. Without folders, the name is that
    /// of its item, and the ending says which language it is in. `actions` are the names of the project's
    /// actions, at most [`MAX_ACTIONS`]: the first one is the lowest bit of
    /// [`Input::held`]. A script with a mistake is left out, which the errors explain.
    pub fn new(
        files: Vec<(String, String)>,
        languages: &Languages,
        actions: &[String],
        times: Times,
    ) -> (Self, Vec<Error>) {
        let mut new = Self {
            shared: Shared {
                languages: languages.clone(),
                functions: functions(),
                times,
            },
            host: Host::new(actions),
            ..Default::default()
        };
        let errors = new.load_changed(files, LOAD_TIME);
        (new, errors)
    }

    /// Takes over what changed in the files while the game runs. `files` are all that there
    /// are now, as in [`Self::new`]. After a mistake in one, which the errors explain once,
    /// the script from before goes on. So does one whose file is missing, because many
    /// programs delete a file for a moment to save it, unless another file has its item now.
    ///
    /// If this changes [`Self::state_names`], every [`ItemState`] of that item has to be
    /// made anew.
    pub fn reload(&mut self, files: Vec<(String, String)>) -> Vec<Error> {
        self.load_changed(files, RELOAD_TIME)
    }

    /// `time` is for all of them together.
    fn load_changed(&mut self, files: Vec<(String, String)>, time: Duration) -> Vec<Error> {
        let changed = files.iter().filter(|(file, source)| {
            let tried = self.tried.get(file);
            tried.is_none_or(|tried| tried.is_second || tried.source != *source)
        });
        let time = time / changed.count().max(1) as u32;
        let mut errors = Vec::new();
        let mut earlier = BTreeSet::new();
        for (file, source) in files {
            let item = item_of(&file);
            let other = self.scripts.get(item).map(|running| &running.file);
            let other = other.filter(|other| earlier.contains(*other));
            let tried = Tried {
                source,
                is_second: other.is_some(),
            };
            earlier.insert(file.clone());
            if self.tried.get(&file) == Some(&tried) {
                continue;
            }
            let loaded = match other {
                Some(other) => {
                    let why = format!("`{item}` already has the script {other}");
                    Err(mistake(&file, why))
                }
                None => self.load(&file, &tried.source, time),
            };
            match loaded {
                Ok(running) => {
                    // If the file from before comes back, it has to be tried again.
                    if let Some(old) = self.scripts.insert(item.into(), running) {
                        self.tried.remove(&old.file);
                    }
                }
                Err(error) => {
                    // The computer may just have been busy, so the next change tries it again.
                    let is_late = error.problem == Problem::TimeLimit;
                    errors.push(error);
                    if is_late {
                        self.tried.remove(&file);
                        continue;
                    }
                }
            }
            self.tried.insert(file, tried);
        }
        errors
    }

    /// Gives the bits of [`Input::held`] and of every [`ItemState`] other names, as in
    /// [`Self::new`]. A client calls it once it knows how its server numbers the actions,
    /// whatever its own files say, so nobody has to translate the bits.
    pub fn set_actions(&mut self, names: &[String]) {
        self.host.set_actions(names);
    }

    fn load(&mut self, file: &str, source: &str, time: Duration) -> Result<Running, Error> {
        Item::new(item_of(file)).map_err(|why| mistake(file, why))?;
        let (script, defined) = self.shared.load(file, source, time, &mut self.host)?;
        Ok(Running {
            file: file.into(),
            source: source.into(),
            script: Some(script),
            defined: Arc::new(defined),
            stops: 0,
            all_stops: 0,
            mistakes: 0,
            calls: 0,
            rests_until: Duration::ZERO,
        })
    }

    /// The state for a player who takes this item, whose next command runs in this tick.
    /// `held` are the actions that are held already, so they don't count as pressed.
    /// `None` if the item has no script.
    pub fn start(&self, item: &str, tick: u32, held: u16) -> Option<ItemState> {
        let running = self.scripts.get(item)?;
        Some(ItemState {
            start: tick,
            tick: tick.wrapping_sub(1),
            values: running.defined.values,
            tilt: Turn::default(),
            held,
            blocked: 0,
        })
    }

    /// The names of [`ItemState::values`]. None for an item without a script.
    pub fn state_names(&self, item: &str) -> &[String] {
        let running = self.scripts.get(item);
        running.map_or(&[], |running| &running.defined.names)
    }

    /// Gives scripts time again. Call it once before the commands of a step of the server,
    /// and once before those that a client runs at a time. `now` only decides how long
    /// scripts rest.
    pub fn begin(&mut self, now: Duration) {
        let _time = measurements::time("item_scripts");
        self.now = now;
        self.spent = Duration::ZERO;
        self.is_late = false;
        let mut stopped = self.scripts.values_mut();
        let due = stopped.find(|r| r.script.is_none() && now >= r.rests_until);
        let Some(running) = due else {
            return;
        };
        let start = Instant::now();
        let time = self.shared.times.load;
        let loaded = (self.shared).load(&running.file, &running.source, time, &mut self.host);
        self.spent = start.elapsed();
        match loaded {
            // The values at the start stay as they were, even if chance would change them.
            Ok((script, defined)) if defined.names == running.defined.names => {
                running.script = Some(script);
            }
            // Players already have the numbers from before, in their order.
            Ok(_) => {
                let why = "it has other states than when it was loaded first".into();
                running.rest(&mistake(&running.file, why), now);
            }
            Err(error) => running.rest(&error, now),
        }
    }

    /// Runs the script of an item for one command. If it fails, rests or has no time left,
    /// this call has no effect: only the time goes on, and a press waits as long as it is held.
    pub fn step(&mut self, item: &str, state: &mut ItemState, input: Input) -> Outcome {
        let _time = measurements::time("item_scripts");
        let held = state.advance(input);
        match self.run(item, *state, held) {
            Some((new, outcome)) => {
                *state = ItemState { held, ..new };
                outcome
            }
            None => {
                state.held &= held;
                Outcome::default()
            }
        }
    }

    fn run(&mut self, item: &str, state: ItemState, held: u16) -> Option<(ItemState, Outcome)> {
        let running = self.scripts.get_mut(item)?;
        let script = running.script.as_mut()?;
        if self.now < running.rests_until {
            return None;
        }
        if self.spent >= self.shared.times.step {
            if !self.is_late {
                self.is_late = true;
                self.late += 1;
                // Ever more rarely, so that it does not fill the log.
                if self.late.is_power_of_two() {
                    let times = self.late;
                    tracing::warn!(times, "item scripts are too slow, so some were left out");
                }
            }
            return None;
        }
        self.host.begin_call(state, held, &running.defined);
        let start = Instant::now();
        let inputs = [Value::Number(state.age().into())];
        let mut engine = self.shared.functions.on(&mut self.host);
        let result = script.call(STEP, &inputs, &mut engine);
        drop(engine);
        self.spent += start.elapsed();
        match result {
            Ok(_) => {
                running.calls = running.calls.saturating_add(1);
                Some((self.host.state, mem::take(&mut self.host.outcome)))
            }
            Err(error) => {
                if script.defines(STEP) {
                    running.calls = running.calls.saturating_add(1);
                    running.mistakes += 1;
                    warn(&error, running.mistakes);
                } else {
                    // A limit has ended it, or it threw its own function away. Loading it
                    // again takes time from the others, so both cost a rest.
                    running.script = None;
                    running.rest(&error, self.now);
                }
                None
            }
        }
    }
}

impl Shared {
    fn load(
        &self,
        file: &str,
        source: &str,
        time: Duration,
        host: &mut Host,
    ) -> Result<(Script, Defined), Error> {
        let limits = Limits {
            time,
            memory: MEMORY,
        };
        host.loading = Some(Defined::default());
        let loaded = (self.languages).load(file, source, limits, &mut self.functions.on(host));
        let defined = host.loading.take().unwrap_or_default();
        let mut script = loaded?;
        if !script.defines(STEP) {
            return Err(mistake(file, format!("it needs a function `{STEP}`")));
        }
        script.set_time_limit(self.times.call);
        Ok((script, defined))
    }
}

impl Running {
    fn rest(&mut self, error: &Error, now: Duration) {
        if self.calls >= FORGOTTEN_AFTER {
            self.stops = 0;
        }
        self.calls = 0;
        self.rests_until = now + SHORTEST_REST * ((1 << self.stops.min(MAX_DOUBLINGS)) - 1);
        self.stops += 1;
        self.all_stops += 1;
        warn(error, self.all_stops);
    }
}

/// Ever more rarely, so that it does not fill the log.
fn warn(error: &Error, times: u64) {
    if times.is_power_of_two() {
        tracing::warn!(%error, times, "a call of an item script failed");
    }
}

/// The item that a script with this name belongs to: the name without folders and ending.
pub fn item_of(file: &str) -> &str {
    let (_, name) = file.rsplit_once('/').unwrap_or(("", file));
    name.rsplit_once('.').map_or(name, |(item, _)| item)
}

fn mistake(file: &str, why: String) -> Error {
    Error {
        file: file.into(),
        line: None,
        problem: Problem::Failed(why),
    }
}
