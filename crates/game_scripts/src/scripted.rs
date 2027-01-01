// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::definition::{Definition, NEVER, TIMER, USE};
use crate::functions::{Host, Log, functions, to_script};
use crate::turns::Turns;
use crate::{File, Times, failed};
use script_api::{Error, Functions, Languages, Limits, Problem, Script, Value};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use world::{Detail, EntityId, EntityType, PlayerId, World};

/// A script that reaches a limit rests before it starts again, and twice as long
/// each time. It is never stopped for good, because the computer may just have
/// been busy. This many doublings make 4096 steps, about a minute.
const MAX_DOUBLINGS: u32 = 12;
/// Steps without reaching a limit after which the next rest is short again.
const FORGOTTEN_AFTER: u64 = 3600;
/// How often a call is made that reaches a limit each time.
const MAX_TRIES: u32 = 3;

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

/// Names of functions that a script defines.
pub type Hears = BTreeSet<&'static str>;

/// The script behind an entity type.
pub struct Scripted {
    shared: Arc<Shared>,
    file: File,
    type_name: String,
    running: Mutex<Running>,
}

struct Running {
    /// `None` while it rests.
    script: Option<Script>,
    /// Since the script was loaded.
    is_seeded: bool,
    /// How often it reached a limit lately.
    stops: u32,
    /// The step in which its last rest ends.
    rests_until: u64,
    /// Calls that reached a limit and are made again after the rest, at most one
    /// for each entity.
    unfinished: Vec<Call>,
}

struct Call {
    function: &'static str,
    entity: EntityId,
    /// After the entity.
    inputs: Vec<Value>,
    tries: u32,
}

impl Scripted {
    /// Also returns which of [`EVENTS`] the script hears of.
    pub fn load(
        shared: Arc<Shared>,
        file: &File,
        time: Duration,
    ) -> Result<(EntityType, Hears), Error> {
        let (script, definition) = shared.load(file, time)?;
        let entity_type = definition.finish(|function| script.defines(function));
        let entity_type = entity_type.map_err(|why| failed(&file.name, why))?;
        let hears = EVENTS.iter().map(|(function, _)| *function);
        let hears = hears.filter(|function| script.defines(function)).collect();
        let scripted = Self {
            shared,
            file: file.clone(),
            type_name: entity_type.name().into(),
            running: Mutex::new(Running {
                script: Some(script),
                is_seeded: false,
                stops: 0,
                rests_until: 0,
                unfinished: Vec::new(),
            }),
        };
        let entity_type = entity_type.logic(move |world, id| scripted.run(world, id));
        Ok((entity_type, hears))
    }

    /// One step of one entity. What happened to it is only taken from the world
    /// when there is time to tell the script.
    fn run(&self, world: &mut World, id: EntityId) -> Result<(), world::Error> {
        let mut state = lock(&self.shared.state);
        let mut running = lock(&self.running);
        if !state.turns.next(world.steps()) {
            return Ok(());
        }
        if running.script.is_none() {
            self.start_again(world.steps(), &mut state.turns, &mut running);
        }
        let mut unfinished = running.unfinished.iter();
        if running.script.is_some()
            && let Some(place) = unfinished.position(|call| call.entity == id)
        {
            let call = running.unfinished.remove(place);
            self.call(call, world, &mut state, &mut running)?;
        }
        for (function, happened) in EVENTS {
            if !(running.script.as_ref()).is_some_and(|script| script.defines(function)) {
                continue;
            }
            // An earlier call may have removed the entity.
            let Ok(waiting) = waiting(world, id, function) else {
                break;
            };
            for _ in 0..waiting {
                let can_run = running.script.is_some() && world.contains(id);
                if !can_run || !state.turns.has_time() {
                    break;
                }
                // To find out can take long too, such as who stands on it.
                let start = Instant::now();
                let inputs = happened(world, id);
                state.turns.spend(start.elapsed());
                let Some(inputs) = inputs? else { break };
                let call = Call {
                    function,
                    entity: id,
                    inputs,
                    tries: 0,
                };
                self.call(call, world, &mut state, &mut running)?;
            }
        }
        Ok(())
    }

    fn call(
        &self,
        mut call: Call,
        world: &mut World,
        state: &mut State,
        running: &mut Running,
    ) -> Result<(), world::Error> {
        let Some(script) = &mut running.script else {
            return Ok(());
        };
        let start = Instant::now();
        if !std::mem::replace(&mut running.is_seeded, true) {
            // Not the same numbers as another script.
            let name = self.type_name.bytes();
            let seed = name.fold(world.random_state(), |seed, byte| {
                (seed ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
            });
            script.seed_random(seed ^ seed >> 32);
        }
        let mut host = Host::running(
            world,
            &mut state.log,
            call.entity,
            &self.type_name,
            &self.file.name,
        );
        let mut engine = self.shared.functions.on(&mut host);
        let mut inputs = vec![Value::Entity(call.entity)];
        inputs.extend(call.inputs.iter().cloned());
        let result = script.call(call.function, &inputs, &mut engine);
        drop(engine);
        host.give_back(world, &mut state.log);
        let result = match result {
            Ok(_) => Ok(()),
            Err(error) => match error.problem {
                Problem::TimeLimit | Problem::MemoryLimit => {
                    self.rest(running, &error, world.steps());
                    world.add_failure(call.entity, error.to_string());
                    call.tries += 1;
                    // The next step has a `tick` of its own.
                    if call.tries < MAX_TRIES && call.function != TICK {
                        running
                            .unfinished
                            .retain(|call| world.contains(call.entity));
                        running.unfinished.push(call);
                    }
                    Ok(())
                }
                // The world logs these, and not every time.
                _ => Err(world::Error::Logic(error.to_string())),
            },
        };
        state.turns.spend(start.elapsed());
        result
    }

    /// After the script reached a limit. Its entities keep their state, and what
    /// happens to them meanwhile waits.
    fn rest(&self, running: &mut Running, error: &Error, step: u64) {
        let forgotten = step > running.rests_until + FORGOTTEN_AFTER;
        running.stops = if forgotten { 1 } else { running.stops + 1 };
        running.rests_until = step + (1 << running.stops.min(MAX_DOUBLINGS));
        running.script = None;
        // Ever more rarely, so that it does not fill the log.
        if running.stops.is_power_of_two() {
            let (entity_type, times) = (&self.type_name, running.stops);
            tracing::warn!(%error, entity_type, times, "a script reached a limit and rests for a while");
        }
    }

    fn start_again(&self, step: u64, turns: &mut Turns, running: &mut Running) {
        if step < running.rests_until {
            return;
        }
        let start = Instant::now();
        match self.shared.load(&self.file, self.shared.call_time) {
            Ok((script, _)) => {
                running.script = Some(script);
                running.is_seeded = false;
            }
            Err(error) => self.rest(running, &error, step),
        }
        turns.spend(start.elapsed());
    }
}

const TICK: &str = "tick";
/// These can happen more often than there are steps, so all of a step are told at once.
const STRUCK: &str = "struck";
const TOLD: &str = "told";
const SAID: &str = "said";
const FLIGHT_HIT: &str = "flight_hit";
const FLIGHT_ENDED: &str = "flight_ended";

/// How often to ask in one step whether this happened. A script can strike its own entity
/// when that is struck, tell something when it is told something, or end a flight by
/// launching another when one has ended. That waits for the next step, or this one would
/// never end.
fn waiting(world: &World, id: EntityId, function: &str) -> Result<usize, world::Error> {
    match function {
        STRUCK => world.strikes_waiting(id),
        TOLD => world.messages_waiting(id),
        SAID => world.said_waiting(id),
        FLIGHT_ENDED => world.flight_ends_waiting(id),
        FLIGHT_HIT => Ok(usize::MAX),
        _ => Ok(1),
    }
}

/// `None` if it did not happen, or else what the function gets after the entity.
type Happened = fn(&mut World, EntityId) -> Result<Option<Vec<Value>>, world::Error>;

/// The functions that a script can define, and when they are called. Of several
/// players who touch something in one step, each gets a step of their own.
const EVENTS: [(&str, Happened); 16] = [
    ("started", |world, id| Ok(alone(world.take_start(id)?))),
    ("changed", |world, id| Ok(alone(world.take_change(id)?))),
    ("arrived", |world, id| Ok(alone(world.take_arrival(id)?))),
    ("activated", |world, id| {
        Ok(alone(world.take_activation(id)?))
    }),
    ("blocked", |world, id| Ok(alone(world.take_blocked(id)?))),
    ("touched", |world, id| Ok(with(world.take_touch(id)?))),
    ("stepped_on", |world, id| Ok(with(world.take_rider(id)?))),
    (STRUCK, |world, id| {
        let strike = world.take_strike(id)?;
        Ok(strike
            .map(|(player, strength)| vec![or_nothing(player), Value::Number(strength.into())]))
    }),
    (FLIGHT_HIT, |world, id| {
        let hit = world.take_flight_hit(id)?;
        Ok(hit.map(|hit| {
            vec![
                Value::Number(hit.flight.0.into()),
                Value::Vector(hit.place),
                hit.entity.map_or(Value::Nothing, Value::Entity),
                or_nothing(hit.player),
            ]
        }))
    }),
    // After the hits, one of which may be why it ended.
    (FLIGHT_ENDED, |world, id| {
        let end = world.take_flight_end(id)?;
        Ok(end.map(|(flight, place)| vec![Value::Number(flight.0.into()), Value::Vector(place)]))
    }),
    (TOLD, |world, id| {
        let message = world.take_message(id)?;
        Ok(message.map(|message| {
            let values = message.values().iter().map(|value| match value {
                Detail::Value(value) => to_script(value),
                Detail::Player(player) => Value::Player(*player),
            });
            let name = Value::Text(message.name().into());
            [name].into_iter().chain(values).collect()
        }))
    }),
    (SAID, |world, id| {
        let said = world.take_said(id)?;
        Ok(said.map(|said| {
            let (channel, text) = (said.channel.as_str(), said.text.as_str());
            vec![
                Value::Player(said.player),
                Value::Text(channel.into()),
                Value::Text(text.into()),
            ]
        }))
    }),
    ("used", |world, id| {
        if !world.take_press(id)? {
            return Ok(None);
        }
        // Whoever controls it must be able to leave, also where maps let nobody use it.
        let controller = world.controller(id);
        let controls = controller.is_some() && world.user(id)? == controller;
        Ok(alone(controls || world.get(id, USE)?))
    }),
    ("released", |world, id| Ok(alone(world.take_release(id)?))),
    ("timer", |world, id| {
        let due: f64 = world.get(id, TIMER)?;
        let over = due != NEVER && world.steps() as f64 >= due;
        if over {
            world.set(id, TIMER, NEVER)?;
        }
        Ok(alone(over))
    }),
    (TICK, |_, _| Ok(alone(true))),
];

fn alone(happened: bool) -> Option<Vec<Value>> {
    happened.then(Vec::new)
}

fn with(player: Option<PlayerId>) -> Option<Vec<Value>> {
    player.map(|player| vec![Value::Player(player)])
}

fn or_nothing(player: Option<PlayerId>) -> Value {
    player.map_or(Value::Nothing, Value::Player)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
