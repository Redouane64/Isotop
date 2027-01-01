// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Turns the text of a script into code for Luau.
//!
//! Nothing can interrupt that, so a script must not be able to make it slow. Two
//! things in Luau's compiler would let it: work that doubles with every line, at
//! optimization level 2, and work that grows with the square of the length, at
//! level 1.

use crate::checks::{self, Refused};
use mlua::chunk::Compiler;
use std::thread;

/// Longer scripts are not optimized. They run a little slower, but level 1 can take
/// half a minute and hundreds of megabytes for a hostile one of 256 KB.
const MAX_OPTIMIZED: usize = 16 << 10;

/// Luau's compiler looks at a block again for each block around it, so a longer script
/// can't have a thousand around each other. Luau's parser stops at 1000, and it finds
/// these first. Each loop takes one level, so about 200 are left. Measuring the time
/// instead would refuse good scripts on a busy computer.
const LEVELS: usize = 800;

/// Comments such as `--!optimize 2` count only before the first statement, so this
/// one switches them off. It is in the first line, so lines keep their numbers.
const START: &str = "do end ";

/// Deeply nested scripts need more than the main thread of Windows has.
const STACK: usize = 8 << 20;

/// The error starts with the line, as in `script:5: `, if it has one.
pub fn read(source: &str) -> Result<Vec<u8>, String> {
    // `@native` means level 2, and a list of attributes can hide it. They only
    // help to make machine code or to warn, so scripts lose nothing. The character
    // zero would end the script without a word.
    for (refused, name) in [("@native", "`@native`"), ("@[", "`@[`"), ("\0", "a zero")] {
        if let Some(place) = source.find(refused) {
            let line = source[..place].matches('\n').count() + 1;
            return Err(format!("script:{line}: {name} can't be used here"));
        }
    }
    let optimize = source.len() <= MAX_OPTIMIZED;
    let compiler = Compiler::new().set_optimization_level(optimize.into());
    let source = format!("{START}{source}");
    let compile = || {
        if !optimize {
            // Nothing may follow a `$`, so this is never more than parsed. A script that
            // ends the loops itself is not valid without them.
            let levels = "while a do ".repeat(LEVELS) + &source + "\n$";
            if let Err(mlua::Error::SyntaxError { message, .. }) = compiler.compile(levels)
                && message.contains("recursion depth")
            {
                return Err(format!("script:{message}"));
            }
        }
        compiler.compile(&source).map_err(|error| match error {
            mlua::Error::SyntaxError { message, .. } => format!("script:{message}"),
            other => other.to_string(),
        })
    };
    let code = thread::scope(|scope| {
        let builder = thread::Builder::new().stack_size(STACK);
        let compiling = builder.spawn_scoped(scope, compile);
        compiling.map(|compiling| compiling.join())
    });
    let code = code.map_err(|error| format!("no thread for reading scripts: {error}"))?;
    let code = code.map_err(|_| "Luau could not read it")??;
    checks::add(&code).map_err(|refused| {
        let why = match refused {
            Refused::TooLong => "a loop or a condition is too long",
            Refused::Unknown => "this version of Luau is not supported",
        };
        why.into()
    })
}
