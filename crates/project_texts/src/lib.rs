// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The panel of the editor with the files of a project, such as its menus and scripts, and what
//! a tab beside the 3D view shows of one. `docs/editor.md` explains both to people.

mod button;
mod colors;
mod draft;
mod editor;
mod explorer;
mod kind;
mod new_file;
mod picture;
mod row;
mod text;
mod tree;
mod users;

use colors::Colors;
use editor::TextEditor;
use editor_api::{FileEditors, Panels};
use explorer::Explorer;
use highlight_api::Highlighters;
pub use kind::{KINDS, Kind};
use modules::{Info, Module, RegisterError, Registry};

pub struct ProjectTextsModule;

impl Module for ProjectTextsModule {
    fn info(&self) -> Info {
        Info {
            name: "project_texts",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let highlighters = registry.slot::<Highlighters>().clone();
        let editor = TextEditor::new(Colors::new(highlighters));
        registry.slot::<FileEditors>().0.push(Box::new(editor));
        let panel = Box::new(Explorer::default());
        registry.slot::<Panels>().0.push(panel);
        Ok(())
    }
}
