// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{Engine, Function, Value};
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

/// Longer scripts are refused before a language sees them.
pub const MAX_SOURCE_BYTES: usize = 256 << 10;
/// Characters of a message from a script that are kept.
const MAX_MESSAGE: usize = 500;

/// A scripting language.
///
/// Scripts are hostile. They reach nothing but the engine's functions, and
/// nothing they do may panic, keep running or take more than the limits. Each
/// script is on its own: it can't see or change what another one remembers.
///
/// A script may catch its own mistakes, but not the end of its time: the call
/// still reports [`Problem::TimeLimit`].
pub trait Language: Send + Sync {
    fn name(&self) -> &'static str;

    /// Its files end with a dot and this.
    fn file_ending(&self) -> &'static str;

    /// What a new file in this folder of a project says at first, such as `scripts`, if it
    /// gets this name without its ending. It has to work. `None` if the language has nothing
    /// to offer for that folder.
    fn beginning(&self, _folder: &str, _name: &str) -> Option<String> {
        None
    }

    /// Reads a script and runs the part outside its functions. `source` is always
    /// text to translate, never something already translated.
    ///
    /// Every later call gets an engine with the same functions.
    fn load(
        &self,
        source: &str,
        limits: Limits,
        engine: &mut dyn Engine,
    ) -> Result<Box<dyn Program>, Fault>;

    /// A file from which code editors learn the functions of the engine, if there is
    /// something like that for this language. One file is for all folders, because code
    /// editors open a whole project.
    fn definitions(&self, _folders: &[Callable]) -> Option<Definitions> {
        None
    }

    /// The calls of global functions in a script, in the order of the text, to warn about
    /// mistakes that otherwise show only once a line runs. Runs nothing.
    ///
    /// Leaves out what may be right: functions that the script defines itself, whatever it
    /// has as a variable, and those that the language brings. Empty if the language can't
    /// tell.
    fn calls(&self, _source: &str) -> Vec<Call> {
        Vec::new()
    }
}

/// See [`Language::calls`].
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub function: String,
    /// In the script, from 1.
    pub line: usize,
    pub inputs: Vec<Written>,
}

/// An input of a [`Call`], as the script says it.
#[derive(Clone, Debug, PartialEq)]
pub enum Written {
    /// A text without anything to work out, such as `"speed"`.
    Text(String),
    /// Only the name of a variable, such as `self`.
    Variable(String),
    /// Anything else. At the end, it can also stand for several inputs or none, such as
    /// `...` or another call.
    Other,
}

/// What the scripts in one folder of a project can call.
#[derive(Clone, Copy)]
pub struct Callable<'a> {
    pub folder: &'a str,
    pub functions: &'a [Function],
}

/// See [`Language::definitions`].
pub struct Definitions {
    /// The name of the file, without a folder.
    pub file: &'static str,
    pub text: String,
}

/// A loaded script, as its language keeps it. Dropping it has to end everything
/// that belongs to it, such as memory and threads.
///
/// A program can move to another thread between calls. During a call, only the
/// thread that made it can reach the engine.
pub trait Program: Send {
    /// Whether [`Self::call`] would find this function.
    fn defines(&self, function: &str) -> bool;

    /// Replaces [`Limits::time`] for later calls.
    fn set_time_limit(&mut self, time: Duration);

    /// Random numbers that the language itself has are the same from now on for the same
    /// seed, unless the script has chosen its own. A language without any has nothing to do.
    fn seed_random(&mut self, _seed: u64) {}

    /// Runs a function of the script. A program that reached a limit is dropped
    /// without another call.
    fn call(
        &mut self,
        function: &str,
        inputs: &[Value],
        engine: &mut dyn Engine,
    ) -> Result<Vec<Value>, Fault>;
}

/// What a script may use.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// For loading, and for each call. It includes what the engine's functions
    /// take, though nothing interrupts those. A language may leave out pauses that
    /// the system made, as long as it stops a script soon in any case.
    pub time: Duration,
    /// Bytes for everything the script has and remembers. The values it gives to
    /// the engine in one call count too, because each of them is a copy.
    pub memory: usize,
}

/// What a language reports.
#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    /// In the script, from 1.
    pub line: Option<usize>,
    pub problem: Problem,
}

/// A [`Fault`] in a certain file.
#[derive(Clone, Debug, PartialEq)]
pub struct Error {
    pub file: String,
    pub line: Option<usize>,
    pub problem: Problem,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    /// No module reads files with this ending.
    UnknownLanguage,
    /// More than [`MAX_SOURCE_BYTES`].
    TooLong,
    /// The script has a mistake, or gave up by itself. The message is for people.
    Failed(String),
    /// The engine called a function that the script does not define.
    UnknownFunction(String),
    TimeLimit,
    MemoryLimit,
    /// It was called after it was stopped.
    Stopped,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.file)?;
        if let Some(line) = self.line {
            write!(f, ":{line}")?;
        }
        write!(f, ": {}", self.problem)
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownLanguage => write!(f, "no language in this build reads this file"),
            Self::TooLong => write!(f, "a script can have {MAX_SOURCE_BYTES} bytes"),
            Self::Failed(message) => write!(f, "{message}"),
            Self::UnknownFunction(name) => write!(f, "the script has no function `{name}`"),
            Self::TimeLimit => write!(f, "stopped, because it took too long"),
            Self::MemoryLimit => write!(f, "stopped, because it used too much memory"),
            Self::Stopped => write!(f, "the script was stopped"),
        }
    }
}

impl std::error::Error for Error {}

impl Error {
    fn new(file: &str, fault: Fault) -> Self {
        let short = |text: String| {
            let visible = |c: char| if c.is_control() { ' ' } else { c };
            text.chars().take(MAX_MESSAGE).map(visible).collect()
        };
        let problem = match fault.problem {
            Problem::Failed(message) => Problem::Failed(short(message)),
            Problem::UnknownFunction(name) => Problem::UnknownFunction(short(name)),
            other => other,
        };
        Self {
            file: file.into(),
            line: fault.line,
            problem,
        }
    }
}

/// A second barrier around the scripts of strangers, because no sandbox of a language is
/// proven perfect. It returns the same languages behind it. A program without one runs no
/// scripts of strangers.
pub struct Barrier(pub Box<dyn Fn(&Languages) -> Languages>);

/// The languages in a program. Each language's module adds its own. A clone shares them.
#[derive(Clone, Default)]
pub struct Languages(Vec<Arc<dyn Language>>);

impl Languages {
    pub fn register(&mut self, language: Box<dyn Language>) -> Result<(), String> {
        let ending = language.file_ending();
        if let Some(other) = self.get(ending) {
            let (a, b) = (other.name(), language.name());
            return Err(format!(
                "{a} and {b} both read files that end with .{ending}"
            ));
        }
        self.0.push(language.into());
        Ok(())
    }

    /// Loads a script in the language that the ending of `file` stands for.
    pub fn load(
        &self,
        file: &str,
        source: &str,
        limits: Limits,
        engine: &mut dyn Engine,
    ) -> Result<Script, Error> {
        let refuse = |problem| {
            let line = None;
            Err(Error::new(file, Fault { line, problem }))
        };
        let ending = file.rsplit_once('.').map_or("", |(_, ending)| ending);
        let Some(language) = self.get(ending) else {
            return refuse(Problem::UnknownLanguage);
        };
        if source.len() > MAX_SOURCE_BYTES {
            return refuse(Problem::TooLong);
        }
        let program = language
            .load(source, limits, engine)
            .map_err(|fault| Error::new(file, fault))?;
        Ok(Script {
            file: file.into(),
            program: Some(program),
        })
    }

    /// Something else for each of them, which has to read files with the same ending.
    pub fn map(&self, change: impl Fn(&dyn Language) -> Box<dyn Language>) -> Self {
        Self(self.0.iter().map(|l| change(&**l).into()).collect())
    }

    /// What the names of scripts end with, after a dot.
    pub fn file_endings(&self) -> impl Iterator<Item = &'static str> {
        self.0.iter().map(|language| language.file_ending())
    }

    /// For each language that offers one, the ending and the text of a new file. See
    /// [`Language::beginning`].
    pub fn beginnings(&self, folder: &str, name: &str) -> Vec<(&'static str, String)> {
        let languages = self.0.iter();
        let new = languages.filter_map(|language| {
            let text = language.beginning(folder, name)?;
            Some((language.file_ending(), text))
        });
        new.collect()
    }

    /// Those of every language that has some.
    pub fn definitions(&self, folders: &[Callable]) -> Vec<Definitions> {
        let languages = self.0.iter();
        let definitions = languages.filter_map(|language| language.definitions(folders));
        definitions.collect()
    }

    /// See [`Language::calls`]. Empty for a script that [`Self::load`] would refuse unseen.
    pub fn calls(&self, file: &str, source: &str) -> Vec<Call> {
        let ending = file.rsplit_once('.').map_or("", |(_, ending)| ending);
        match self.get(ending) {
            Some(language) if source.len() <= MAX_SOURCE_BYTES => language.calls(source),
            _ => Vec::new(),
        }
    }

    fn get(&self, ending: &str) -> Option<&dyn Language> {
        let mut languages = self.0.iter().map(|language| &**language);
        languages.find(|language| language.file_ending() == ending)
    }
}

/// A loaded script. It remembers its own variables from call to call.
pub struct Script {
    file: String,
    /// `None` once it was stopped.
    program: Option<Box<dyn Program>>,
}

impl Script {
    /// Calls a function that the script defines. After [`Problem::TimeLimit`] and
    /// [`Problem::MemoryLimit`] the script is stopped for good. After a mistake it
    /// can be called again.
    pub fn call(
        &mut self,
        function: &str,
        inputs: &[Value],
        engine: &mut dyn Engine,
    ) -> Result<Vec<Value>, Error> {
        let stopped = Fault {
            line: None,
            problem: Problem::Stopped,
        };
        let result = match &mut self.program {
            Some(program) => program.call(function, inputs, engine),
            None => Err(stopped),
        };
        match result {
            Ok(results) if results.iter().all(Value::is_finite) => Ok(results),
            Ok(_) => {
                let why = format!("`{function}` returned a number that is not finite");
                let fault = Fault {
                    line: None,
                    problem: Problem::Failed(why),
                };
                Err(Error::new(&self.file, fault))
            }
            Err(fault) => {
                if matches!(fault.problem, Problem::TimeLimit | Problem::MemoryLimit) {
                    self.stop();
                }
                Err(Error::new(&self.file, fault))
            }
        }
    }

    /// Whether the script has this function. False once it was stopped.
    pub fn defines(&self, function: &str) -> bool {
        let program = self.program.as_ref();
        program.is_some_and(|program| program.defines(function))
    }

    /// Later calls may take this long, whatever the limit was for loading.
    pub fn set_time_limit(&mut self, time: Duration) {
        if let Some(program) = &mut self.program {
            program.set_time_limit(time);
        }
    }

    /// Starts the random numbers of the language itself anew, so that a game can be played
    /// again just as it was. By default, nobody can foresee them.
    pub fn seed_random(&mut self, seed: u64) {
        if let Some(program) = &mut self.program {
            program.seed_random(seed);
        }
    }

    /// Ends the script and frees what it used.
    pub fn stop(&mut self) {
        self.program = None;
    }
}
