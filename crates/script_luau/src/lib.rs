// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Scripts in [Luau](https://luau.org), in files that end with `.luau`.
//!
//! The functions of the engine are global functions of the script, and the
//! engine calls the script's own global functions:
//!
//! ```luau
//! local visitors = 0
//!
//! function greet(name)
//!     visitors += 1
//!     return `Hello {name}, you are number {visitors}`
//! end
//! ```
//!
//! Every script has a Luau of its own, with the part of the standard library
//! that `sandbox.rs` lists.

mod beginning;
mod calls;
mod checks;
mod colors;
mod definitions;
mod reading;
mod running;
mod sandbox;
mod tokens;
mod values;

use highlight_api::Highlighters;
use modules::{Module, Provides, RegisterError, Registry};
use script_api::{
    Call, Callable, Definitions, Engine, Fault, Language, Languages, Limits, Program,
};

pub struct LuauModule;

impl Module for LuauModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "script_luau",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Choice("script language")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.slot::<Highlighters>().register(colors::Colors)?;
        Ok(registry.slot::<Languages>().register(Box::new(Luau))?)
    }
}

struct Luau;

impl Language for Luau {
    fn name(&self) -> &'static str {
        "Luau"
    }

    fn file_ending(&self) -> &'static str {
        "luau"
    }

    fn beginning(&self, folder: &str, name: &str) -> Option<String> {
        beginning::beginning(folder, name)
    }

    fn load(
        &self,
        source: &str,
        limits: Limits,
        engine: &mut dyn Engine,
    ) -> Result<Box<dyn Program>, Fault> {
        Ok(Box::new(running::Running::load(source, limits, engine)?))
    }

    fn definitions(&self, folders: &[Callable]) -> Option<Definitions> {
        Some(definitions::write(folders))
    }

    fn calls(&self, source: &str) -> Vec<Call> {
        calls::calls(source)
    }
}
