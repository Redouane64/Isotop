// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Languages whose scripts run in the restricted process.

use crate::message::{Answer, Ask};
use crate::process::Process;
use script_api::{Engine, Fault, Language, Languages, Limits, Problem, Program, Value};
use std::cell::RefCell;
use std::io;
use std::mem;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

/// The first process may take this long to start, and the game waits for it. Later ones
/// have only the time of the script that needs them, which tries again after a rest.
const FIRST_START: Duration = Duration::from_secs(30);
const HAS_ENDED: &str = "the restricted process of the scripts has ended";

/// The same languages, in one process for all of them. It starts with the first script.
pub fn restrict(languages: &Languages) -> Languages {
    let link = Arc::new(Link::default());
    languages.map(|language| {
        Box::new(Restricted {
            name: language.name(),
            file_ending: language.file_ending(),
            link: link.clone(),
        })
    })
}

#[derive(Default)]
struct Link {
    state: Mutex<State>,
    /// Scripts that the game no longer has, with their process. They are not in the state,
    /// because the engine may drop one while another script calls it.
    dropped: Mutex<Vec<(u32, u32)>>,
}

#[derive(Default)]
struct State {
    /// `None` also while a script uses it, so that it ends if the engine panics meanwhile.
    process: Option<Process>,
    starting: Option<Receiver<Result<Process, String>>>,
    has_started: bool,
    /// How many processes there were. Every script belongs to one.
    count: u32,
    scripts: u32,
}

impl State {
    fn prepare(&mut self, time: Duration) -> Result<(), Fault> {
        if self.process.is_some() {
            return Ok(());
        }
        let time = match self.has_started {
            true => time,
            false => FIRST_START,
        };
        let starting = self.starting.get_or_insert_with(|| {
            let (sender, receiver) = channel();
            // If nobody waits for it any more, it ends at once.
            thread::spawn(move || sender.send(Process::start()));
            receiver
        });
        let started = match starting.recv_timeout(time) {
            Ok(started) => started,
            Err(RecvTimeoutError::Timeout) => return Err(fault(Problem::TimeLimit)),
            Err(RecvTimeoutError::Disconnected) => Err("their process can't start".into()),
        };
        self.starting = None;
        self.has_started = true;
        match started {
            Ok(process) => {
                tracing::info!("the scripts of this game run in a restricted process");
                self.process = Some(process);
                self.count += 1;
                Ok(())
            }
            Err(why) => Err(fault(Problem::Failed(why))),
        }
    }

    /// Asks the process, and the engine whatever it asks meanwhile. Returns its last answer.
    fn ask(
        &mut self,
        ask: &Ask,
        time: Duration,
        engine: Option<&mut dyn Engine>,
        dropped: Vec<(u32, u32)>,
    ) -> Result<Answer, Fault> {
        let Some(mut process) = self.process.take() else {
            return Err(ended());
        };
        for (_, script) in dropped.iter().filter(|(count, _)| *count == self.count) {
            process.add(&Ask::Drop { script: *script });
        }
        process.work(time);
        let answer = converse(&mut process, ask, engine);
        process.rest();
        match answer {
            Ok(answer) => {
                self.process = Some(process);
                Ok(answer)
            }
            Err(error) => {
                let is_late = process.is_late();
                tracing::warn!(%error, is_late, "{HAS_ENDED}");
                Err(if is_late {
                    fault(Problem::TimeLimit)
                } else {
                    ended()
                })
            }
        }
    }
}

fn converse(
    process: &mut Process,
    ask: &Ask,
    mut engine: Option<&mut dyn Engine>,
) -> io::Result<Answer> {
    let mut answer = process.ask(ask)?;
    while let Answer::Engine { function, inputs } = answer {
        let engine = engine.as_deref_mut().ok_or_else(wrong)?;
        let asking = RefCell::new((&mut *process, Ok(())));
        let results = engine.call(&function, &inputs, &|| {
            let (process, problem) = &mut *asking.borrow_mut();
            match process.ask(&Ask::Line) {
                Ok(Answer::Line(line)) => line,
                other => {
                    *problem = Err(other.err().unwrap_or_else(wrong));
                    None
                }
            }
        });
        asking.into_inner().1?;
        answer = process.ask(&Ask::Results(&results))?;
    }
    Ok(answer)
}

/// An answer that fits no question.
fn wrong() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

impl Link {
    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    fn take_dropped(&self) -> Vec<(u32, u32)> {
        mem::take(&mut lock(&self.dropped))
    }
}

struct Restricted {
    name: &'static str,
    file_ending: &'static str,
    link: Arc<Link>,
}

impl Language for Restricted {
    fn name(&self) -> &'static str {
        self.name
    }

    fn file_ending(&self) -> &'static str {
        self.file_ending
    }

    fn load(
        &self,
        source: &str,
        limits: Limits,
        engine: &mut dyn Engine,
    ) -> Result<Box<dyn Program>, Fault> {
        let mut state = self.link.state();
        state.prepare(limits.time)?;
        state.scripts = state.scripts.wrapping_add(1);
        let script = state.scripts;
        let functions = engine.functions().to_vec();
        let ask = Ask::Load {
            script,
            file_ending: self.file_ending,
            source,
            time: limits.time,
            memory: limits.memory,
            functions: &functions,
        };
        let dropped = self.link.take_dropped();
        match state.ask(&ask, limits.time, Some(engine), dropped)? {
            Answer::Loaded(loaded) => loaded?,
            _ => return Err(state.end()),
        }
        Ok(Box::new(Elsewhere {
            link: self.link.clone(),
            process: state.count,
            script,
            time: limits.time,
        }))
    }
}

/// A script that runs in the other process.
struct Elsewhere {
    link: Arc<Link>,
    process: u32,
    script: u32,
    time: Duration,
}

impl Elsewhere {
    /// `Err` if its process has ended, or no longer does what it should.
    fn ask(
        &self,
        ask: &Ask,
        time: Duration,
        engine: Option<&mut dyn Engine>,
    ) -> Result<Answer, Fault> {
        let mut state = self.link.state();
        if state.count != self.process {
            return Err(ended());
        }
        let answer = state.ask(ask, time, engine, self.link.take_dropped())?;
        match (ask, &answer) {
            (Ask::Call { .. }, Answer::Called(_)) | (Ask::Defines { .. }, Answer::Defined(_)) => {
                Ok(answer)
            }
            _ => Err(state.end()),
        }
    }
}

impl State {
    /// For a process that answers something else than it was asked.
    fn end(&mut self) -> Fault {
        tracing::warn!("{HAS_ENDED}, because its answer was wrong");
        self.process = None;
        ended()
    }
}

impl Program for Elsewhere {
    fn defines(&self, function: &str) -> bool {
        let ask = Ask::Defines {
            script: self.script,
            function,
        };
        matches!(
            self.ask(&ask, Duration::ZERO, None),
            Ok(Answer::Defined(true))
        )
    }

    fn set_time_limit(&mut self, time: Duration) {
        self.time = time;
    }

    fn call(
        &mut self,
        function: &str,
        inputs: &[Value],
        engine: &mut dyn Engine,
    ) -> Result<Vec<Value>, Fault> {
        let ask = Ask::Call {
            script: self.script,
            function,
            time: self.time,
            inputs,
        };
        match self.ask(&ask, self.time, Some(engine))? {
            Answer::Called(result) => result,
            _ => Err(ended()),
        }
    }
}

impl Drop for Elsewhere {
    fn drop(&mut self) {
        lock(&self.link.dropped).push((self.process, self.script));
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn ended() -> Fault {
    fault(Problem::Failed(HAS_ENDED.into()))
}

fn fault(problem: Problem) -> Fault {
    Fault {
        line: None,
        problem,
    }
}
