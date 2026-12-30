// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::definition::{Definition, NEVER, TIMER, USE};
use crate::functions::{Host, Log, functions};
use crate::turns::Turns;
use crate::{File, Times, failed};
use script_api::{Error, Functions, Languages, Limits, Problem, Script, Value};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use world::{EntityId, EntityType, World};

/// A script that reaches a limit starts again, because the computer may just have
/// been busy. After this many times, each within [`FORGOTTEN_AFTER`] of the last,
/// it does not.
const MAX_STOPS: u32 = 10;
/// In steps of the world: about a minute.
const FORGOTTEN_AFTER: u64 = 3600;

/// What all scripts have in common.
pub struct Shared {
    languages: Languages,
    functions: Functions<Host>,
    /// Bytes for each script.
    memory: usize,
    call_time: Duration,
    state: Mutex<State>,
}

struct State {
    turns: Turns,
    log: Log,
}

impl Shared {
    pub fn new(languages: Languages, memory: usize, times: Times) -> Self {
        Self {
            languages,
            functions: functions(),
            memory,
            call_time: times.call,
            state: Mutex::new(State {
                turns: Turns::new(times.step),
                log: Log::default(),
            }),
        }
    }

    fn load(&self, file: &File, time: Duration) -> Result<(Script, Definition), Error> {
        let limits = Limits {
            time,
            memory: self.memory,
        };
        let mut host = Host::loading();
        let mut engine = self.functions.on(&mut host);
        let script = self
            .languages
            .load(&file.name, &file.source, limits, &mut engine);
        drop(engine);
        let mut script = script?;
        script.set_time_limit(self.call_time);
        Ok((script, host.definition.unwrap_or_default()))
    }
}

/// The script behind an entity type.
pub struct Scripted {
    shared: Arc<Shared>,
    file: File,
    type_name: String,
    running: Mutex<Running>,
}

struct Running {
    /// `None` after it was stopped for good.
    script: Option<Script>,
    /// How often it reached a limit lately, and in which step it last did.
    stops: u32,
    stopped_at: u64,
}

impl Scripted {
    pub fn load(shared: Arc<Shared>, file: File, time: Duration) -> Result<EntityType, Error> {
        let (script, definition) = shared.load(&file, time)?;
        let entity_type = definition.finish(|function| script.defines(function));
        let entity_type = entity_type.map_err(|why| failed(&file.name, why))?;
        let scripted = Self {
            shared,
            file,
            type_name: entity_type.name().into(),
            running: Mutex::new(Running {
                script: Some(script),
                stops: 0,
                stopped_at: 0,
            }),
        };
        Ok(entity_type.logic(move |world, id| scripted.run(world, id)))
    }

    /// One step of one entity. What happened to it is only taken from the world
    /// when there is time to tell the script.
    fn run(&self, world: &mut World, id: EntityId) -> Result<(), world::Error> {
        let mut state = lock(&self.shared.state);
        let mut running = lock(&self.running);
        if !state.turns.next(world.steps()) {
            return Ok(());
        }
        for (function, happened) in EVENTS {
            let script = running.script.as_ref();
            if !script.is_some_and(|script| script.defines(function)) {
                continue;
            }
            // An earlier call may have removed the entity.
            if !world.contains(id) || !state.turns.has_time() {
                break;
            }
            if happened(world, id)? {
                self.call(function, world, id, &mut state, &mut running)?;
            }
        }
        Ok(())
    }

    fn call(
        &self,
        function: &str,
        world: &mut World,
        id: EntityId,
        state: &mut State,
        running: &mut Running,
    ) -> Result<(), world::Error> {
        let Some(script) = &mut running.script else {
            return Ok(());
        };
        let start = Instant::now();
        let mut host = Host::running(world, &mut state.log, &self.type_name, &self.file.name);
        let mut engine = self.shared.functions.on(&mut host);
        let result = script.call(function, &[Value::Entity(id)], &mut engine);
        drop(engine);
        host.give_back(world, &mut state.log);
        let result = match result {
            Ok(_) => Ok(()),
            Err(error) => match error.problem {
                Problem::TimeLimit | Problem::MemoryLimit => {
                    self.restart(running, &error, world.steps());
                    Ok(())
                }
                // The world logs these, and not every time.
                _ => Err(world::Error::Logic(error.to_string())),
            },
        };
        state.turns.spend(start.elapsed());
        result
    }

    /// After the script reached a limit. It loses nothing, because the entities
    /// keep their state in properties.
    fn restart(&self, running: &mut Running, error: &Error, step: u64) {
        let forgotten = step - running.stopped_at > FORGOTTEN_AFTER;
        running.stops = if forgotten { 1 } else { running.stops + 1 };
        running.stopped_at = step;
        running.script = None;
        let entity_type = &self.type_name;
        if running.stops == MAX_STOPS {
            tracing::error!(%error, entity_type, "a script reached its limits too often, so its entities do nothing from now on");
            return;
        }
        tracing::warn!(%error, entity_type, "a script reached a limit and starts again");
        match self.shared.load(&self.file, self.shared.call_time) {
            Ok((script, _)) => running.script = Some(script),
            Err(error) => {
                tracing::error!(%error, entity_type, "a script can't start again, so its entities do nothing from now on");
            }
        }
    }
}

type Happened = fn(&mut World, EntityId) -> Result<bool, world::Error>;

/// The functions that a script can define, and when they are called.
const EVENTS: [(&str, Happened); 4] = [
    ("activated", |world, id| world.take_activation(id)),
    ("used", |world, id| {
        Ok(world.take_press(id)? && world.get(id, USE)?)
    }),
    ("timer", |world, id| {
        let due: f64 = world.get(id, TIMER)?;
        let over = due != NEVER && world.steps() as f64 >= due;
        if over {
            world.set(id, TIMER, NEVER)?;
        }
        Ok(over)
    }),
    ("tick", |_, _| Ok(true)),
];

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
