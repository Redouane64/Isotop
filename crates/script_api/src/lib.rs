// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the engine and a scripting language agree on, whichever language it is.
//!
//! The engine describes its functions once, as [`Functions`]. A module adds a
//! [`Language`] to [`Languages`], which chooses one by the ending of a file.
//! Only plain [`Value`]s pass between the two.

mod functions;
mod language;
mod value;

pub use functions::{Engine, Function, Functions, Line, Parameter};
pub use language::{
    Barrier, Call, Callable, Definitions, Error, Fault, Language, Languages, Limits,
    MAX_SOURCE_BYTES, Problem, Program, Script, Written,
};
pub use value::{Kind, MAX_LIST, Value};
