// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The tools of the editor that place entities, lights, player starts and models.
//! `docs/editor.md` explains them to people.

mod model;
mod place;

use editor_api::{ChosenModel, Tools};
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
        let chosen = registry.slot::<ChosenModel>().clone();
        let tools = registry.slot::<Tools>();
        tools.0.push(Box::new(place::Place::default()));
        tools.0.push(Box::new(model::ModelTool::new(chosen)));
        Ok(())
    }
}
