// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A language for tests of the scripting interface, as small as it can be. No
//! program contains it.
//!
//! ```text
//! # A line is one statement, made of words. Every variable belongs to the whole
//! # script. The lines outside a function run when the script is loaded.
//! let greeting = join "hel" "lo"
//! function greet name
//!     let text = join greeting name
//!     say text
//!     return text true nothing 1.5
//! end
//! function others
//!     again
//!     fail any words
//! end
//! ```
//!
//! `join` puts two texts together, `list` makes a list of its inputs, and `item`
//! takes a list and a number, from 1, and returns that value. Text has no spaces, because words are split
//! first. `again` starts the function from its first line. Any other function is
//! one of the script or of the engine.

mod parse;
mod run;

use modules::{Module, Provides, RegisterError, Registry};
use script_api::{Engine, Fault, Language, Languages, Limits, Program};

pub struct ToyModule;

impl Module for ToyModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "script_toy",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Choice("script language")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        Ok(registry.slot::<Languages>().register(Box::new(Toy))?)
    }
}

struct Toy;

impl Language for Toy {
    fn name(&self) -> &'static str {
        "Toy"
    }

    fn file_ending(&self) -> &'static str {
        "toy"
    }

    fn load(
        &self,
        source: &str,
        limits: Limits,
        engine: &mut dyn Engine,
    ) -> Result<Box<dyn Program>, Fault> {
        let mut running = run::Running::new(parse::parse(source)?, limits);
        running.load(engine)?;
        Ok(Box::new(running))
    }
}
