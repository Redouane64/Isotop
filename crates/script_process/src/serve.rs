// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What happens in the restricted process.

use crate::message::{Answer, Asked, Names, Outgoing, look_for_message, next_message};
use crate::{ARGUMENT, system};
use modules::{Module, assemble};
use script_api::{Engine, Fault, Function, Languages, Limits, Line, Problem, Script, Value};
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufReader};
use std::process::ExitCode;

/// Call this first in `main`. If this process was started for the scripts of strangers, it
/// runs them until the game ends it, and returns what `main` has to return then.
///
/// `modules` have the languages. Nothing else in them is used.
pub fn serve(modules: &[&dyn Module]) -> Option<ExitCode> {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next()? != ARGUMENT || arguments.next().is_some() {
        return None;
    }
    // Whoever started this can't be told more than that it ended.
    Some(run(modules).map_or(ExitCode::FAILURE, |()| ExitCode::SUCCESS))
}

fn run(modules: &[&dyn Module]) -> io::Result<()> {
    let (from, to) = system::streams()?;
    let mut game = Game {
        from: BufReader::with_capacity(1 << 16, from),
        to,
        names: Names::default(),
        message: Vec::new(),
    };
    let languages = assemble(modules).map_err(io::Error::other)?.take();
    let languages: Languages = languages.unwrap_or_default();
    if let Err(why) = system::restrict() {
        return game.answer(&Answer::Unrestricted(why));
    }
    game.answer(&Answer::Ready)?;
    let mut scripts = HashMap::new();
    loop {
        game.serve(&languages, &mut scripts)?;
    }
}

struct Loaded {
    script: Script,
    functions: Vec<Function>,
}

struct Game {
    from: BufReader<File>,
    to: File,
    names: Names,
    message: Vec<u8>,
}

impl Game {
    fn next(&mut self) -> io::Result<Asked> {
        next_message(&mut self.from, &mut self.message)?;
        let asked = Asked::decode(&self.message, &mut self.names);
        asked.ok_or_else(|| io::ErrorKind::InvalidData.into())
    }

    fn answer(&mut self, answer: &Answer) -> io::Result<()> {
        let mut out = Outgoing::default();
        out.add(&answer.encode());
        out.send(&mut self.to)
    }

    fn serve(
        &mut self,
        languages: &Languages,
        scripts: &mut HashMap<u32, Loaded>,
    ) -> io::Result<()> {
        let answer = match self.next()? {
            Asked::Load {
                script,
                file_ending,
                source,
                time,
                memory,
                functions,
            } => {
                let limits = Limits { time, memory };
                let file = format!("script.{file_ending}");
                let mut engine = Remote {
                    game: self,
                    functions: &functions,
                };
                let loaded = languages.load(&file, &source, limits, &mut engine);
                Answer::Loaded(loaded.map_err(fault).map(|loaded| {
                    let script_and_functions = Loaded {
                        script: loaded,
                        functions,
                    };
                    scripts.insert(script, script_and_functions);
                }))
            }
            Asked::Call {
                script,
                function,
                time,
                inputs,
            } => Answer::Called(match scripts.get_mut(&script) {
                Some(Loaded { script, functions }) => {
                    script.set_time_limit(time);
                    let mut engine = Remote {
                        game: self,
                        functions,
                    };
                    script.call(&function, &inputs, &mut engine).map_err(fault)
                }
                None => Err(Fault {
                    line: None,
                    problem: Problem::Stopped,
                }),
            }),
            Asked::Defines { script, function } => Answer::Defined(
                scripts
                    .get(&script)
                    .is_some_and(|loaded| loaded.script.defines(&function)),
            ),
            Asked::Drop { script } => {
                scripts.remove(&script);
                return Ok(());
            }
            // Only inside of a call.
            Asked::Results(_) | Asked::Line => return Err(io::ErrorKind::InvalidData.into()),
        };
        self.answer(&answer)
    }
}

/// The game knows which file it was.
fn fault(error: script_api::Error) -> Fault {
    Fault {
        line: error.line,
        problem: error.problem,
    }
}

/// The engine, which is in the other process.
struct Remote<'a> {
    game: &'a mut Game,
    functions: &'a [Function],
}

impl Engine for Remote<'_> {
    fn functions(&self) -> &[Function] {
        self.functions
    }

    fn call(&mut self, name: &str, inputs: &[Value], line: Line) -> Result<Vec<Value>, String> {
        let mut ask = || {
            self.game.answer(&Answer::Engine {
                function: name.into(),
                inputs: inputs.into(),
            })?;
            loop {
                look_for_message(&self.game.from);
                match self.game.next()? {
                    Asked::Results(results) => return Ok(results),
                    Asked::Line => self.game.answer(&Answer::Line(line()))?,
                    _ => return Err(io::ErrorKind::InvalidData.into()),
                }
            }
        };
        ask().unwrap_or_else(|_: io::Error| {
            // Without the game, there is nothing left to do.
            std::process::exit(1)
        })
    }
}
