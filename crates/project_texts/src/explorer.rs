// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The panel with the files of the project.

use crate::editor::{WRITE, explained, write};
use crate::kind::KINDS;
use commands::Error;
use editor_api::egui::{Button, ComboBox, TextEdit, Ui};
use editor_api::{Open, Panel, Request};
use serde_json::Value;

#[derive(Default)]
pub(crate) struct Explorer {
    /// What the window opens next.
    opens: Option<String>,
    /// Which of `KINDS` a new file has.
    kind: usize,
    name: String,
    /// Why there is no new file.
    refused: Option<String>,
}

impl Panel for Explorer {
    fn name(&self) -> &str {
        "Files"
    }

    fn draw(&mut self, ui: &mut Ui, open: &Open, requests: &mut Vec<Request>) {
        if let Some(problem) = open.files.problem() {
            ui.colored_label(ui.visuals().error_fg_color, problem);
        }
        for file in open.files.list().into_iter().flatten() {
            let is_shown = open.shown_file == Some(&file.name);
            let row = ui.selectable_label(is_shown, &file.name);
            if row.on_hover_text("Opens this file in a tab").clicked() {
                self.opens = Some(file.name.clone());
            }
        }
        self.new_file(ui, open, requests);
    }

    fn take_file(&mut self) -> Option<String> {
        self.opens.take()
    }

    fn answer(&mut self, request: &Request, result: Result<&Value, &Error>) {
        if request.command != WRITE {
            return;
        }
        match result {
            Ok(_) => {
                self.opens = request.input["file"].as_str().map(String::from);
                (self.refused, self.name) = (None, String::new());
            }
            Err(error) => self.refused = Some(explained(error)),
        }
    }
}

impl Explorer {
    fn new_file(&mut self, ui: &mut Ui, open: &Open, requests: &mut Vec<Request>) {
        let kind = &KINDS[self.kind];
        ui.horizontal_wrapped(|ui| {
            let kinds = ComboBox::from_id_salt("kind").selected_text(kind.name);
            let kinds = kinds.show_ui(ui, |ui| {
                for (i, kind) in KINDS.iter().enumerate() {
                    ui.selectable_value(&mut self.kind, i, kind.name)
                        .on_hover_text("Makes a new file of this kind");
                }
            });
            kinds.response.on_hover_text("What the new file is for");
            if kind.needs_name() {
                let name = TextEdit::singleline(&mut self.name).hint_text("Name");
                ui.add(name.desired_width(100.0)).on_hover_text(kind.hint);
            }
            let is_ready = !kind.needs_name() || !self.name.trim().is_empty();
            let create = ui.add_enabled(is_ready, Button::new("Create"));
            let create = create
                .on_hover_text("Makes the file, with a short text to begin with")
                .on_disabled_hover_text("Write its name first");
            if create.clicked() {
                let (file, text) = kind.new_file(&self.name);
                requests.push(write(open.folder, &file, &text, None));
            }
        });
        if let Some(refused) = &self.refused {
            ui.colored_label(ui.visuals().error_fg_color, refused);
        }
    }
}
