// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the game and its restricted process tell each other. The game asks, and the process
//! answers. Before its answer, it can ask the engine for something, as often as it likes.

use crate::code::{Code, Reader, write_text, write_values};
use crate::system;
use script_api::{Fault, Function, Kind, Parameter, Value};
use std::collections::HashSet;
use std::fs::File;
use std::hint;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::time::{Duration, Instant};

/// Bytes in a message from the restricted process. Scripts can't give this much, because of
/// their limit of memory.
const MAX_MESSAGE: u32 = 32 << 20;

/// From the restricted process, which may be under the control of somebody else.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// It can't do anything else any more, and waits for scripts.
    Ready,
    /// It could not be restricted, and has ended.
    Unrestricted(String),
    /// The script calls a function of the engine.
    Engine {
        function: String,
        inputs: Vec<Value>,
    },
    /// The line of the script that does so.
    Line(Option<usize>),
    Loaded(Result<(), Fault>),
    Called(Result<Vec<Value>, Fault>),
    Defined(bool),
}

impl Answer {
    pub fn encode(&self) -> Vec<u8> {
        let mut message = Vec::new();
        let to = &mut message;
        match self {
            Self::Ready => 0_u8.write(to),
            Self::Unrestricted(why) => {
                1_u8.write(to);
                why.write(to);
            }
            Self::Engine { function, inputs } => {
                2_u8.write(to);
                function.write(to);
                inputs.write(to);
            }
            Self::Line(line) => (3_u8, *line).write(to),
            Self::Loaded(result) => {
                4_u8.write(to);
                result.write(to);
            }
            Self::Called(result) => {
                5_u8.write(to);
                result.write(to);
            }
            Self::Defined(is_defined) => (6_u8, *is_defined).write(to),
        }
        message
    }

    pub fn decode(message: &[u8]) -> Option<Self> {
        whole(message, |from| {
            Some(match u8::read(from)? {
                0 => Self::Ready,
                1 => Self::Unrestricted(Code::read(from)?),
                2 => Self::Engine {
                    function: Code::read(from)?,
                    inputs: Code::read(from)?,
                },
                3 => Self::Line(Code::read(from)?),
                4 => Self::Loaded(Code::read(from)?),
                5 => Self::Called(Code::read(from)?),
                6 => Self::Defined(Code::read(from)?),
                _ => return None,
            })
        })
    }
}

/// From the game.
pub(crate) enum Ask<'a> {
    Load {
        script: u32,
        file_ending: &'a str,
        source: &'a str,
        time: Duration,
        memory: usize,
        functions: &'a [Function],
    },
    Call {
        script: u32,
        function: &'a str,
        time: Duration,
        inputs: &'a [Value],
    },
    Defines {
        script: u32,
        function: &'a str,
    },
    /// Nothing is answered.
    Drop {
        script: u32,
    },
    /// What the engine did with [`Answer::Engine`].
    Results(&'a Result<Vec<Value>, String>),
    /// Where that call is.
    Line,
}

/// The same when it has arrived.
pub(crate) enum Asked {
    Load {
        script: u32,
        file_ending: String,
        source: String,
        time: Duration,
        memory: usize,
        functions: Vec<Function>,
    },
    Call {
        script: u32,
        function: String,
        time: Duration,
        inputs: Vec<Value>,
    },
    Defines {
        script: u32,
        function: String,
    },
    Drop {
        script: u32,
    },
    Results(Result<Vec<Value>, String>),
    Line,
}

impl Ask<'_> {
    pub fn encode(&self) -> Vec<u8> {
        let mut message = Vec::new();
        let to = &mut message;
        match self {
            Self::Load {
                script,
                file_ending,
                source,
                time,
                memory,
                functions,
            } => {
                (0_u8, *script).write(to);
                write_text(file_ending, to);
                write_text(source, to);
                (*time, *memory).write(to);
                functions.len().write(to);
                for function in *functions {
                    write_function(function, to);
                }
            }
            Self::Call {
                script,
                function,
                time,
                inputs,
            } => {
                (1_u8, *script).write(to);
                write_text(function, to);
                time.write(to);
                write_values(inputs, to);
            }
            Self::Defines { script, function } => {
                (2_u8, *script).write(to);
                write_text(function, to);
            }
            Self::Drop { script } => (3_u8, *script).write(to),
            Self::Results(results) => {
                4_u8.write(to);
                results.write(to);
            }
            Self::Line => 5_u8.write(to),
        }
        message
    }
}

impl Asked {
    /// `names` keeps every name for as long as the process runs.
    pub fn decode(message: &[u8], names: &mut Names) -> Option<Self> {
        whole(message, |from| {
            Some(match u8::read(from)? {
                0 => Self::Load {
                    script: Code::read(from)?,
                    file_ending: Code::read(from)?,
                    source: Code::read(from)?,
                    time: Code::read(from)?,
                    memory: Code::read(from)?,
                    functions: {
                        let count = usize::read(from)?;
                        let functions = (0..count).map(|_| read_function(from, names));
                        functions.collect::<Option<_>>()?
                    },
                },
                1 => Self::Call {
                    script: Code::read(from)?,
                    function: Code::read(from)?,
                    time: Code::read(from)?,
                    inputs: Code::read(from)?,
                },
                2 => Self::Defines {
                    script: Code::read(from)?,
                    function: Code::read(from)?,
                },
                3 => Self::Drop {
                    script: Code::read(from)?,
                },
                4 => Self::Results(Code::read(from)?),
                5 => Self::Line,
                _ => return None,
            })
        })
    }
}

/// Functions have names that live forever. They are always the same few.
#[derive(Default)]
pub(crate) struct Names(HashSet<&'static str>);

impl Names {
    fn keep(&mut self, name: String) -> &'static str {
        if let Some(name) = self.0.get(&*name) {
            return name;
        }
        let name = String::leak(name);
        self.0.insert(name);
        name
    }
}

/// Without the descriptions, which are for people.
fn write_function(function: &Function, to: &mut Vec<u8>) {
    write_text(function.name, to);
    for list in [&function.inputs, &function.results] {
        list.len().write(to);
        for parameter in list {
            write_text(parameter.name, to);
            write_kind(parameter.kind, to);
            parameter.optional.write(to);
        }
    }
}

fn read_function(from: &mut Reader, names: &mut Names) -> Option<Function> {
    let name = names.keep(Code::read(from)?);
    let mut list = || {
        let count = usize::read(from)?;
        let parameters = (0..count).map(|_| {
            Some(Parameter {
                name: names.keep(Code::read(from)?),
                kind: read_kind(from)?,
                optional: Code::read(from)?,
                description: "",
            })
        });
        parameters.collect::<Option<Vec<_>>>()
    };
    Some(Function {
        name,
        description: "",
        inputs: list()?,
        results: list()?,
    })
}

/// Those that a list can hold, in the order of their numbers.
const KINDS: &[Kind] = &[
    Kind::Any,
    Kind::Bool,
    Kind::Number,
    Kind::Text,
    Kind::Vector,
    Kind::Entity,
    Kind::Player,
];

fn write_kind(kind: Kind, to: &mut Vec<u8>) {
    let (is_list, kind) = match kind {
        Kind::List(kind) => (true, *kind),
        kind => (false, kind),
    };
    // A list in a list doesn't exist.
    let place = KINDS.iter().position(|k| *k == kind).unwrap_or(0);
    (is_list, place as u8).write(to);
}

fn read_kind(from: &mut Reader) -> Option<Kind> {
    let (is_list, place) = <(bool, u8)>::read(from)?;
    let kind = KINDS.get(usize::from(place))?;
    Some(if is_list { Kind::List(kind) } else { *kind })
}

/// Nothing may be left of a message.
fn whole<T>(message: &[u8], read: impl FnOnce(&mut Reader) -> Option<T>) -> Option<T> {
    let mut from = Reader::new(message);
    read(&mut from).filter(|_| from.is_empty())
}

/// Messages go out together, in few calls of the system, because each takes longer than
/// most messages.
#[derive(Default)]
pub(crate) struct Outgoing(Vec<u8>);

impl Outgoing {
    pub fn add(&mut self, message: &[u8]) {
        (message.len() as u32).write(&mut self.0);
        self.0.extend_from_slice(message);
    }

    pub fn send(&mut self, to: &mut impl Write) -> io::Result<()> {
        let sent = to.write_all(&self.0);
        self.0.clear();
        sent
    }
}

/// How long to look for an answer before sleeping. Most come sooner, and waking up takes
/// ten times as long as the answer. One side always sleeps between the calls of scripts.
const LOOK_FOR: Duration = Duration::from_micros(50);

/// Waits awake for a short time, if an answer should come soon.
pub(crate) fn look_for_message(from: &BufReader<File>) {
    if from.buffer().is_empty() {
        let start = Instant::now();
        while !system::has_arrived(from.get_ref()) && start.elapsed() < LOOK_FOR {
            hint::spin_loop();
        }
    }
}

/// Takes memory only for what has arrived.
pub(crate) fn next_message(from: &mut impl BufRead, message: &mut Vec<u8>) -> io::Result<()> {
    let mut length = [0; 4];
    from.read_exact(&mut length)?;
    let length = u32::from_le_bytes(length);
    if length > MAX_MESSAGE {
        return Err(io::ErrorKind::InvalidData.into());
    }
    message.clear();
    let length = u64::from(length);
    match from.take(length).read_to_end(message)? as u64 == length {
        true => Ok(()),
        false => Err(io::ErrorKind::UnexpectedEof.into()),
    }
}
