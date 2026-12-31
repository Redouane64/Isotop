// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The tool of the editor that places entities, lights and player starts.
//! `docs/editor.md` explains it to people.

mod place;

use editor_api::Tools;
use modules::{Info, Module, RegisterError, Registry};

pub struct EntityToolsModule;

impl Module for EntityToolsModule {
    fn info(&self) -> Info {
        Info {
            name: "entity_tools",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let tools = registry.slot::<Tools>();
        tools.0.push(Box::new(place::Place::default()));
        Ok(())
    }
}
