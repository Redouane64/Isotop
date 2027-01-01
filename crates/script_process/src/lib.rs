// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Runs the scripts of strangers in a process of their own, which can do nothing but
//! calculate and answer. No sandbox of a scripting language is proven perfect, and this is
//! the second barrier around it.
//!
//! The same program runs once more for this, so nothing has to be installed beside it. Its
//! `main` has to call [`serve`] first. All scripts of a game share the process. If it ends
//! for whatever reason, the next script that is loaded starts another one, and those from
//! before count as stopped.
//!
//! `docs/multiplayer-security.md` says what each system forbids the process.

mod code;
mod link;
pub mod message;
mod process;
mod serve;
mod system;

use modules::{Module, Provides, RegisterError, Registry};
use script_api::Barrier;

pub use serve::serve;

/// The only argument of the restricted process.
const ARGUMENT: &str = "--restricted-scripts";

/// Only for programs that call [`serve`] first. Any other would just start once more.
pub struct ProcessModule;

impl Module for ProcessModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "script_process",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Only("script barrier")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.provide(Barrier(Box::new(link::restrict)))
    }
}
