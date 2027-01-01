// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The form for a new file, at the bottom of the panel.

use crate::editor::write;
use crate::kind::{KINDS, SETTINGS};
use editor_api::egui::{Button, ComboBox, Key, TextEdit, Ui};
use editor_api::{Open, Request};

const MAX_NAME: usize = 64;

pub struct NewFile {
    /// Which of `KINDS`.
    kind: usize,
    name: String,
    /// Which scripting language, if there are several.
    language: usize,
    /// The next frame puts the cursor into the name.
    wants_cursor: bool,
}

pub enum Done {
    Create(Request),
    Cancel,
}

impl NewFile {
    pub fn new(kind: usize) -> Self {
        Self {
            kind,
            name: String::new(),
            language: 0,
            wants_cursor: true,
        }
    }

    /// For each scripting language, if it is a script.
    fn files(&self, kind: usize, open: &Open) -> Vec<(String, String)> {
        let scripts = |folder: &str, name: &str| {
            let files = open.files.new_scripts(folder, name);
            // Whoever writes the ending too doesn't want it twice.
            let ending = files.iter().find_map(|(file, _)| file.rsplit_once('.'));
            let ending = ending.map(|(_, ending)| format!(".{ending}"));
            match ending.and_then(|ending| name.strip_suffix(&*ending)) {
                Some(name) => open.files.new_scripts(folder, name),
                None => files,
            }
        };
        KINDS[kind].new_files(&self.name, scripts)
    }

    pub fn draw(&mut self, ui: &mut Ui, open: &Open) -> Option<Done> {
        ui.strong("New file");
        let kind = &KINDS[self.kind];
        // The button around its text needs the rest.
        let width = ui.available_width() - 2.0 * ui.spacing().button_padding.x;
        let kinds = ComboBox::from_id_salt("kind").selected_text(kind.name);
        let kinds = kinds.width(width).show_ui(ui, |ui| {
            let list = open.files.list().unwrap_or_default();
            let has_settings = list
                .iter()
                .any(|file| file.name == SETTINGS && file.package.is_none());
            for (i, kind) in KINDS.iter().enumerate() {
                if self.files(i, open).is_empty() {
                    continue;
                }
                let is_free = kind.needs_name() || !has_settings;
                let entry = Button::selectable(self.kind == i, kind.name);
                let entry = ui.add_enabled(is_free, entry);
                let entry = entry
                    .on_hover_text(kind.about)
                    .on_disabled_hover_text("The project has this file already");
                if entry.clicked() {
                    (self.kind, self.wants_cursor) = (i, true);
                    ui.close();
                }
            }
        });
        let hint = format!("What the new file is for\n{}", kind.about);
        kinds.response.on_hover_text(hint);

        let files = self.files(self.kind, open);
        self.language = self.language.min(files.len().saturating_sub(1));
        if files.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                for (i, (file, _)) in files.iter().enumerate() {
                    let ending = file.rsplit('.').next().unwrap_or_default();
                    ui.selectable_value(&mut self.language, i, format!(".{ending}"))
                        .on_hover_text("Writes the script in the language with this ending");
                }
            });
        }
        let mut has_entered = false;
        if kind.needs_name() {
            let field = TextEdit::singleline(&mut self.name)
                .hint_text("Name")
                .char_limit(MAX_NAME)
                .desired_width(f32::INFINITY);
            let field = ui.add(field).on_hover_text(kind.hint);
            if std::mem::take(&mut self.wants_cursor) {
                field.request_focus();
            }
            has_entered = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
        }
        let is_ready = !kind.needs_name() || !self.name.trim().is_empty();
        let chosen = files.into_iter().nth(self.language);
        let chosen = chosen.filter(|_| is_ready);
        if let Some((file, _)) = &chosen {
            ui.weak(file);
        }
        let mut done = None;
        ui.horizontal(|ui| {
            let create = ui.add_enabled(chosen.is_some(), Button::new("Create"));
            let create = create
                .on_hover_text("Makes the file, with a short text to begin with, and opens it")
                .on_disabled_hover_text("Write its name first");
            if let Some((file, text)) = chosen.filter(|_| create.clicked() || has_entered) {
                done = Some(Done::Create(write(open.folder, &file, &text, None)));
            }
            let cancel = ui.button("Cancel").on_hover_text("Makes no file");
            if cancel.clicked() {
                done = Some(Done::Cancel);
            }
        });
        done
    }

    /// People can repair the name.
    pub fn try_again(&mut self) {
        self.wants_cursor = true;
    }
}
