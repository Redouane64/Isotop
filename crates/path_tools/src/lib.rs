// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The tool of the editor that draws paths, and the sets of lines that people lay along
//! them. The tool Select bends paths, in `shape_tools`.

mod draw;
pub mod sets;

use editor_api::Tools;
use modules::{Info, Module, RegisterError, Registry};

pub struct PathToolsModule;

impl Module for PathToolsModule {
    fn info(&self) -> Info {
        Info {
            name: "path_tools",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let tools = registry.slot::<Tools>();
        tools.0.push(Box::new(draw::DrawPath::default()));
        Ok(())
    }
}
