// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::values::{Refused, to_engine, to_script};
use crate::{reading, sandbox};
use mlua::chunk::ChunkMode;
use mlua::{Function, Lua, MultiValue, Table, VmState, ffi};
use script_api::{Engine, Fault, Limits, Problem, Program, Value};
use std::any::Any;
use std::cell::Cell;
use std::ffi::c_int;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// How Luau names the script in its messages.
const SCRIPT: &str = "script";
const PRELUDE: &str = "engine";
/// The text of every memory error of Luau.
const NO_MEMORY: &str = "not enough memory";
/// Bytes of an error message that are looked at.
const MAX_MESSAGE: usize = 4000;

/// Luau asks far more often than this whether a script may go on. What takes longer
/// was a pause that the system gave to other programs, or one long step, and only
/// counts this much of it.
const MOST_FOR_A_STEP: Duration = Duration::from_millis(1);
/// The end comes this long after the time limit, whatever the reason. The longest
/// step does not count here, because nothing could have ended it anyway.
const MAX_PAUSES: Duration = Duration::from_millis(40);

pub struct Running {
    lua: Lua,
    limits: Limits,
    state: Arc<Mutex<State>>,
    /// Calls its second input, while the first one stands for the engine.
    run: Function,
    /// The `xpcall` of Luau, and what it does with an error.
    protect: Function,
    explain: Function,
    /// Of Luau, whatever the script made of `math`.
    randomseed: Function,
    /// The script has chosen its own numbers.
    has_seed: Arc<AtomicBool>,
}

/// What a call leaves behind for its end.
struct State {
    clock: Clock,
    /// Bytes in use at which dropped values are freed. Luau by itself waits until
    /// twice as much is in use as before, which can be more than the limit.
    clean_up_at: usize,
    /// Ends the script, even if it catches its errors.
    end: Option<End>,
    /// The error that the script did not catch.
    mistake: Option<Fault>,
}

/// How much of its time a call has used. The time of the thread alone would be
/// fairer, but Windows only measures it to 16 milliseconds.
struct Clock {
    limit: Duration,
    start: Instant,
    checked: Instant,
    /// Without the pauses.
    worked: Duration,
    longest: Duration,
}

impl Clock {
    fn start(limit: Duration) -> Self {
        let now = Instant::now();
        Self {
            limit,
            start: now,
            checked: now,
            worked: Duration::ZERO,
            longest: Duration::ZERO,
        }
    }

    fn is_over(&mut self) -> bool {
        let now = Instant::now();
        let step = now - self.checked;
        self.checked = now;
        self.worked += step.min(MOST_FOR_A_STEP);
        self.longest = self.longest.max(step);
        let steps = now - self.start - self.longest;
        self.worked >= self.limit || steps >= self.limit + MAX_PAUSES
    }
}

enum End {
    Limit(Fault),
    /// A function of the engine panicked.
    Panic(Box<dyn Any + Send>),
}

fn read(source: &str) -> Result<Vec<u8>, Fault> {
    reading::read(source).map_err(|mistake| {
        let (line, message) = split_line(&mistake);
        failed(line, message)
    })
}

impl Running {
    pub fn load(source: &str, limits: Limits, engine: &mut dyn Engine) -> Result<Self, Fault> {
        let mut running = Self::new(limits, engine).map_err(without_line)?;
        let code = read(source)?;
        // Compiled code is trusted by Luau and could do anything, so only `reading` makes it.
        let chunk = running.lua.load(code).set_name(format!("={SCRIPT}"));
        let outside = chunk.set_mode(ChunkMode::Binary).into_function();
        let outside = outside.map_err(without_line)?;
        running.run(&outside, &[], engine)?;
        Ok(running)
    }

    fn new(limits: Limits, engine: &dyn Engine) -> mlua::Result<Self> {
        let state = Arc::new(Mutex::new(State {
            clock: Clock::start(limits.time),
            clean_up_at: limits.memory / 2,
            end: None,
            mistake: None,
        }));
        let lua = sandbox::create()?;
        let protect = lua.globals().get("xpcall")?;
        let throw: Function = lua.globals().get("error")?;
        let math: Table = lua.globals().get("math")?;
        let randomseed: Function = math.get("randomseed")?;
        let has_seed = Arc::new(AtomicBool::new(false));
        let (chosen, seed) = (has_seed.clone(), randomseed.clone());
        let choose = lua.create_function(move |_, inputs: MultiValue| {
            chosen.store(true, Relaxed);
            seed.call::<()>(inputs)
        })?;
        math.set("randomseed", choose)?;

        let shared = state.clone();
        let explain = lua.create_function(move |lua, error: mlua::Value| {
            let mistake = explain(lua, &error, &throw);
            lock(&shared).mistake = Some(mistake);
            Ok(())
        })?;

        let names: Vec<_> = engine.functions().iter().map(|f| f.name).collect();
        let prelude = lua.load(include_str!("prelude.luau"));
        let run = prelude.set_name(format!("={PRELUDE}"));
        let run = run.call((names, lua.globals()))?;

        let shared = state.clone();
        lua.set_interrupt(move |lua| {
            let mut state = lock(&shared);
            if state.end.is_none() && state.clock.is_over() {
                state.end = Some(End::Limit(Fault {
                    line: line(lua),
                    problem: Problem::TimeLimit,
                }));
            }
            if state.end.is_some() {
                LOOKED.set(None);
                return Err(stopped());
            }
            if lua.used_memory() >= state.clean_up_at {
                lua.gc_collect()?;
                let used = lua.used_memory();
                // Not too often, because it takes time.
                let more = limits.memory.saturating_sub(used).max(limits.memory / 16) / 2;
                state.clean_up_at = used + more;
            }
            LOOKED.set(Some(Look {
                at: state.clock.checked,
                room: state.clean_up_at.saturating_sub(lua.used_memory()),
                bytes: 0,
            }));
            Ok(VmState::Continue)
        });
        look_less_often(&lua)?;
        lua.sandbox(true)?;
        // Zero would mean no limit.
        lua.set_memory_limit(limits.memory.max(1))?;
        Ok(Self {
            lua,
            limits,
            state,
            run,
            protect,
            explain,
            randomseed,
            has_seed,
        })
    }

    fn run(
        &mut self,
        function: &Function,
        inputs: &[Value],
        engine: &mut dyn Engine,
    ) -> Result<Vec<Value>, Fault> {
        lock(&self.state).mistake = None;
        LOOKED.set(None);

        let result = self.lua.scope(|scope| {
            let call = scope.create_function_mut(|lua, (place, inputs): (usize, MultiValue)| {
                self.call_engine(lua, engine, place, inputs)
            })?;
            let inputs = inputs.iter().map(|value| to_script(&self.lua, value));
            let inputs: MultiValue = inputs.collect::<mlua::Result<_>>()?;
            let explain = &self.explain;
            let run = (&self.run, explain, call, function, inputs);
            self.protect.call::<(bool, MultiValue)>(run)
        });

        LOOKED.set(None);
        let mut state = lock(&self.state);
        match state.end.take() {
            Some(End::Limit(fault)) => return Err(fault),
            Some(End::Panic(panic)) => {
                drop(state);
                resume_unwind(panic)
            }
            None => {}
        }
        match result.map_err(without_line)? {
            (true, results) => to_engine(results, self.room()).map_err(|refused| match refused {
                Refused::TooMuch => fault(None, Problem::MemoryLimit),
                Refused::Mistake(why) => failed(None, why),
            }),
            // Without an explanation, there was no memory left for one.
            (false, _) => Err(state
                .mistake
                .take()
                .unwrap_or_else(|| fault(None, Problem::MemoryLimit))),
        }
    }

    /// Returns `true` and the results, or `false` and what is wrong. An error of
    /// Rust would show scripts more than they should see, and take memory that
    /// is not counted.
    fn call_engine(
        &self,
        lua: &Lua,
        engine: &mut dyn Engine,
        place: usize,
        inputs: MultiValue,
    ) -> mlua::Result<MultiValue> {
        let end = |end| {
            lock(&self.state).end = Some(end);
            LOOKED.set(None);
            Err(stopped())
        };
        let too_much = || End::Limit(fault(line(lua), Problem::MemoryLimit));

        // Luau counts from 1.
        let name = place.checked_sub(1).and_then(|i| engine.functions().get(i));
        let name = name.map_or("", |function| function.name);
        let result = match to_engine(inputs, self.room()) {
            Ok(inputs) => match catch_unwind(AssertUnwindSafe(|| {
                engine.call(name, &inputs, &|| line(lua))
            })) {
                Ok(result) => result,
                Err(panic) => return end(End::Panic(panic)),
            },
            Err(Refused::TooMuch) => return end(too_much()),
            Err(Refused::Mistake(why)) => Err(format!("`{name}`: {why}")),
        };
        let answer = match result {
            Ok(mut results) => {
                results.insert(0, Value::Bool(true));
                results
            }
            Err(why) => vec![Value::Bool(false), Value::Text(why)],
        };
        let answer = answer.iter().map(|value| to_script(lua, value));
        match answer.collect() {
            Ok(answer) => Ok(answer),
            Err(_) => end(too_much()),
        }
    }

    /// What is left of the memory for copies.
    fn room(&self) -> usize {
        self.limits.memory.saturating_sub(self.lua.used_memory())
    }
}

impl Program for Running {
    fn defines(&self, function: &str) -> bool {
        let found = self.lua.globals().raw_get(function);
        matches!(found, Ok(mlua::Value::Function(_)))
    }

    fn set_time_limit(&mut self, time: Duration) {
        self.limits.time = time;
    }

    fn seed_random(&mut self, seed: u64) {
        if self.has_seed.load(Relaxed) {
            return;
        }
        // It only sets a number, which can't fail.
        let _ = self.randomseed.call::<()>(seed as i32);
    }

    fn call(
        &mut self,
        name: &str,
        inputs: &[Value],
        engine: &mut dyn Engine,
    ) -> Result<Vec<Value>, Fault> {
        lock(&self.state).clock = Clock::start(self.limits.time);
        // The engine's functions and the library are behind another table.
        let found = self.lua.globals().raw_get(name).map_err(without_line)?;
        let mlua::Value::Function(function) = found else {
            let problem = Problem::UnknownFunction(name.into());
            return Err(fault(None, problem));
        };
        self.run(&function, inputs, engine)
    }
}

/// Luau asks up to a million times in the time of a call, and the full answer takes
/// longer than most steps. It doesn't change this soon.
const BETWEEN_LOOKS: Duration = Duration::from_micros(10);

thread_local! {
    /// The last full answer to the script on this thread. `None` for one that was
    /// stopped, which must notice it at every step.
    static LOOKED: Cell<Option<Look>> = const { Cell::new(None) };
}

#[derive(Clone, Copy)]
struct Look {
    at: Instant,
    /// Bytes until dropped values are freed.
    room: usize,
    /// Bytes in use as Luau counts them, which [`quick_answer`] fills in.
    bytes: usize,
}

static FULL_ANSWER: OnceLock<ffi::lua_InterruptFunction> = OnceLock::new();

/// Puts [`quick_answer`] before the function of `Lua::set_interrupt`.
fn look_less_often(lua: &Lua) -> mlua::Result<()> {
    // SAFETY: `state` is valid during the call, which only changes a function that
    // Luau calls. It neither unwinds nor touches the stack.
    unsafe {
        lua.exec_raw::<()>((), |state| {
            let callbacks = ffi::lua_callbacks(state);
            if let Some(full) = (*callbacks).interrupt {
                // The same function for every script.
                FULL_ANSWER.get_or_init(|| full);
                (*callbacks).interrupt = Some(quick_answer);
            }
        })
    }
}

unsafe extern "C-unwind" fn quick_answer(state: *mut ffi::lua_State, collecting: c_int) {
    // Luau also says when it frees memory, which nobody here needs to know.
    if collecting >= 0 {
        return;
    }
    // SAFETY: `state` is Luau's own, and this only reads a number.
    let bytes = || unsafe { ffi::lua_totalbytes(state, -1) };
    if let Some(look) = LOOKED.get()
        && bytes().saturating_sub(look.bytes) < look.room
        && look.at.elapsed() < BETWEEN_LOOKS
    {
        return;
    }
    if let Some(full) = FULL_ANSWER.get() {
        // SAFETY: Luau's own inputs, for the function that it would have called. An
        // error goes through here, where nothing has to be dropped.
        unsafe { full(state, collecting) }
    }
    if let Some(look) = LOOKED.get() {
        let bytes = bytes();
        LOOKED.set(Some(Look { bytes, ..look }));
    }
}

/// Turns the value of an error into a message, while the stack still shows where
/// it happened. `throw` is the function `error`.
fn explain(lua: &Lua, error: &mlua::Value, throw: &Function) -> Fault {
    let line = line(lua);
    let message = match error {
        mlua::Value::String(text) => {
            let bytes = text.as_bytes();
            // The first level is this function, and the next one what failed.
            let thrown = lua.inspect_stack(1, |level| level.function() == *throw);
            if *bytes == *NO_MEMORY.as_bytes() && thrown != Some(true) {
                return fault(line, Problem::MemoryLimit);
            }
            String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_MESSAGE)]).into_owned()
        }
        mlua::Value::Integer(number) => number.to_string(),
        mlua::Value::Number(number) => number.to_string(),
        // Only the library makes these, when it can't get more memory.
        mlua::Value::Error(_) => return fault(line, Problem::MemoryLimit),
        other => format!("the script failed with a {}", other.type_name()),
    };
    failed(line, split_line(&message).1)
}

/// The line of the script that runs. Messages have one too, but scripts can write
/// any other into them.
fn line(lua: &Lua) -> Option<usize> {
    let mut level = 0;
    loop {
        let line = lua.inspect_stack(level, |level| {
            let source = level.source();
            let in_script = source.short_src.as_deref() == Some(SCRIPT);
            level.current_line().filter(|_| in_script)
        })?;
        if line.is_some() {
            return line;
        }
        level += 1;
    }
}

/// Takes the place, such as `script:5: `, from the start of a message.
fn split_line(message: &str) -> (Option<usize>, &str) {
    let split = || {
        let (place, rest) = message.split_once(": ")?;
        let (chunk, line) = place.split_once(':')?;
        let line = line.parse().ok()?;
        (chunk == SCRIPT || chunk == PRELUDE).then_some((Some(line), rest))
    };
    split().unwrap_or((None, message))
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Scripts never see it, because the next step of theirs fails as well.
fn stopped() -> mlua::Error {
    mlua::Error::runtime("stopped")
}

fn fault(line: Option<usize>, problem: Problem) -> Fault {
    Fault { line, problem }
}

fn failed(line: Option<usize>, message: impl Into<String>) -> Fault {
    fault(line, Problem::Failed(message.into()))
}

/// For errors that did not happen in a line of the script.
fn without_line(error: mlua::Error) -> Fault {
    match error {
        mlua::Error::MemoryError(_) => fault(None, Problem::MemoryLimit),
        other => failed(None, other.to_string()),
    }
}
