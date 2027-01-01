// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The panel with the files of the project. `tree.rs` says which rows it has, and `row.rs`
//! draws one.

use crate::editor::{WRITE, explained};
use crate::kind::{KINDS, SETTINGS};
use crate::new_file::{Done, NewFile};
use crate::row::{Edit, HEIGHT, Written, row};
use crate::tree::{PROJECT, Row, Scripts, Wanted, What, file_name, folders_of, rows};
use commands::Error;
use editor_api::egui::{
    self, Button, Panel as Side, Rect, Response, RichText, Role, ScrollArea, TextEdit, Ui,
    UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use editor_api::{Icon, Open, Panel, Request, TextFile, map_scripts};
use serde_json::{Value, json};
use std::collections::HashMap;

const NOT_READ: &str =
    "The map can't be read yet, or has a mistake. Choose All files to see every file.";
const RENAME: &str = "rename-file";
const COPY: &str = "copy-file";
const DELETE: &str = "delete-file";
const UNDO: &str = "undo-file";
/// If there is less room, the whole panel scrolls.
const LEAST_HEIGHT: f32 = 150.0;
const ICON: f32 = 14.0;
const MAX_SEARCH: usize = 100;

#[derive(Default)]
pub(crate) struct Explorer {
    /// The project that the rest is about.
    folder: String,
    search: String,
    only_used: bool,
    /// The folders that people opened or closed, by their paths.
    open: HashMap<String, bool>,
    /// The same while they search, when all are open at first.
    open_found: HashMap<String, bool>,
    /// What the window opens next.
    opens: Option<String>,
    /// The tab in front of the 3D view in the last frame.
    shown: Option<String>,
    /// The file to open the folders of and scroll to, once it is in the list.
    reveals: Option<String>,
    new: Option<NewFile>,
    edit: Option<Edit>,
    /// Can be brought back, until something else happens.
    deleted: Option<String>,
    /// Why the last command changed nothing.
    refused: Option<String>,
}

/// What someone did with a row.
enum Act {
    Open,
    Fold(bool),
    /// Which of `KINDS`.
    New(usize),
    Edit {
        is_copy: bool,
    },
    /// The version to delete.
    Delete(String),
}

impl Panel for Explorer {
    fn name(&self) -> &str {
        "Files"
    }

    fn draw(&mut self, ui: &mut Ui, open: &Open, requests: &mut Vec<Request>) {
        if self.folder != open.folder {
            *self = Self {
                folder: open.folder.into(),
                ..Self::default()
            };
        }
        if self.shown.as_deref() != open.shown_file {
            self.shown = open.shown_file.map(String::from);
            self.reveals = self.shown.clone();
        }
        // The list scrolls by itself, so that the rest can always be seen.
        let (start, size) = (ui.cursor().min, ui.available_width());
        let height = ui.clip_rect().bottom() - start.y;
        let place = Rect::from_min_size(start, vec2(size, height.max(LEAST_HEIGHT)));
        ui.scope_builder(UiBuilder::new().max_rect(place), |ui| {
            self.controls(ui);
            let bottom = Side::bottom("files bottom").resizable(false);
            bottom.show(ui, |ui| self.bottom(ui, open, requests));
            self.files(ui, open, requests);
        });
    }

    fn take_file(&mut self) -> Option<String> {
        self.opens.take()
    }

    fn answer(&mut self, request: &Request, result: Result<&Value, &Error>) {
        let text = |field: &str| request.input[field].as_str().map(String::from);
        if let Err(error) = result {
            // The window asks people by itself.
            if !matches!(error, Error::NeedsConfirmation { .. }) {
                self.refused = Some(explained(error));
            }
            match &mut self.edit {
                Some(edit) => edit.try_again(),
                None => self.new.iter_mut().for_each(NewFile::try_again),
            }
            return;
        }
        (self.refused, self.deleted) = (None, None);
        match request.command.as_str() {
            WRITE => (self.opens, self.new) = (text("file"), None),
            COPY => (self.opens, self.edit) = (text("to"), None),
            RENAME => {
                self.edit = None;
                match text("file") == self.shown {
                    true => self.opens = text("to"),
                    false => self.reveals = text("to"),
                }
            }
            DELETE => self.deleted = text("file"),
            UNDO => self.reveals = text("file"),
            _ => {}
        }
    }
}

impl Explorer {
    /// The search, and the switch below it.
    fn controls(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let has_search = !self.search.is_empty();
            let button = if has_search { HEIGHT + 3.0 } else { 0.0 };
            let field = TextEdit::singleline(&mut self.search)
                .hint_text("Search files")
                .char_limit(MAX_SEARCH)
                .desired_width((ui.available_width() - button - 8.0).max(HEIGHT));
            let hint = "Shows only files with these words in their names. Escape shows all again.";
            let field = ui.add(field).on_hover_text(hint);
            let mut is_over =
                field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Escape));
            if has_search {
                let clear = RichText::new(Icon::Close.letter()).font(Icon::font(ICON));
                let clear = Button::new(clear).frame(false);
                let clear = ui.add_sized(Vec2::splat(HEIGHT), clear);
                clear.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Clear the search"));
                is_over |= clear.on_hover_text("Shows all files again").clicked();
            }
            if is_over {
                self.search.clear();
            }
            if field.changed() || is_over {
                self.open_found.clear();
                ui.ctx().request_repaint();
            }
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for (only_used, name, hint) in [
                (false, "All files", "Shows every text of the project"),
                (
                    true,
                    "Used by this map",
                    "Shows only what the open map needs: the scripts of its entities, its menus, \
                     controls and materials, and what every map needs",
                ),
            ] {
                let choice = ui.selectable_label(self.only_used == only_used, name);
                if choice.on_hover_text(hint).clicked() {
                    self.only_used = only_used;
                    ui.ctx().request_repaint();
                }
            }
        });
        ui.add_space(2.0);
    }

    /// What just happened, and how to make a file.
    fn bottom(&mut self, ui: &mut Ui, open: &Open, requests: &mut Vec<Request>) {
        ui.add_space(4.0);
        if let Some(refused) = &self.refused {
            ui.colored_label(ui.visuals().error_fg_color, refused);
        }
        if let Some(file) = &self.deleted {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Deleted {}", file_name(file)));
                let back = ui.button("Bring back");
                if back
                    .on_hover_text("Makes the file again as it was")
                    .clicked()
                {
                    requests.push(Request {
                        command: UNDO.into(),
                        input: json!({ "folder": open.folder, "file": file }),
                    });
                }
            });
        }
        let Some(new) = &mut self.new else {
            let size = vec2(ui.available_width(), 24.0);
            let button = ui.add_sized(size, Button::new("+ New file"));
            if button
                .on_hover_text("Makes a script, a menu or another file")
                .clicked()
            {
                self.begin(0, open);
                ui.ctx().request_repaint();
            }
            return;
        };
        match new.draw(ui, open) {
            Some(Done::Create(request)) => {
                self.forget();
                requests.push(request);
            }
            Some(Done::Cancel) => {
                self.forget();
                self.new = None;
                ui.ctx().request_repaint();
            }
            None => {}
        }
    }

    /// Something else happens now.
    fn forget(&mut self) {
        (self.deleted, self.refused, self.reveals) = (None, None, None);
    }

    /// Shows the form for a new file of this kind, or of the first that there is.
    fn begin(&mut self, kind: usize, open: &Open) {
        let has = |kind: &usize| {
            let scripts = |folder: &str, name: &str| open.files.new_scripts(folder, name);
            !KINDS[*kind].new_files("a", scripts).is_empty()
        };
        self.forget();
        self.edit = None;
        self.new = (kind..KINDS.len()).find(has).map(NewFile::new);
    }

    fn files(&mut self, ui: &mut Ui, open: &Open, requests: &mut Vec<Request>) {
        if let Some(problem) = open.files.problem() {
            ui.colored_label(ui.visuals().error_fg_color, problem);
        }
        let Some(files) = open.files.list() else {
            return;
        };
        let used = open.files.used_by_map();
        if self.only_used && used.is_none() {
            ui.weak(NOT_READ);
            return;
        }
        let revealed = self.reveal(files);
        let search = self.search.to_lowercase();
        let words: Vec<_> = search.split_whitespace().map(String::from).collect();
        let used = used.filter(|_| self.only_used);
        let in_map = open.map.map(|map| map_scripts(open.entity_types, map));
        let wanted = Wanted {
            words: &words,
            only: used.map(|used| used.iter().map(String::as_str).collect()),
            is_open: &|folder| match words.is_empty() {
                true => (self.open.get(folder).copied()).unwrap_or(folder == KINDS[0].folder),
                false => self.open_found.get(folder).copied().unwrap_or(true),
            },
            scripts: &Scripts::new(&in_map.unwrap_or_default()),
        };
        let rows = rows(files, &wanted);
        if rows.is_empty() && !words.is_empty() {
            ui.weak("No file has this name");
        }
        let Some((i, act)) = self.list(ui, open, &rows, revealed.as_deref(), requests) else {
            return;
        };
        ui.ctx().request_repaint();
        self.act(&rows[i], act, files, open, requests);
    }

    /// Opens the folders around the file that the list should show, and returns it.
    fn reveal(&mut self, files: &[TextFile]) -> Option<String> {
        let wanted = self.reveals.as_ref()?;
        let file = files.iter().find(|file| file.name == *wanted)?;
        for folder in folders_of(file) {
            self.open.insert(folder.clone(), true);
            self.open_found.insert(folder, true);
        }
        self.reveals.take()
    }

    /// Draws the rows that can be seen. Returns what someone did with one.
    fn list(
        &mut self,
        ui: &mut Ui,
        open: &Open,
        rows: &[Row],
        revealed: Option<&str>,
        requests: &mut Vec<Request>,
    ) -> Option<(usize, Act)> {
        // The row for the name of a copy is below the one of its file.
        let copied = self.edit.as_ref().filter(|edit| edit.is_copy);
        let copied = copied.and_then(|edit| rows.iter().position(|row| row.id == edit.file));
        let count = rows.len() + usize::from(copied.is_some());
        let mut acted = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        let list = ScrollArea::vertical().auto_shrink([false; 2]);
        let list = list.min_scrolled_height(0.0);
        list.show_rows(ui, HEIGHT, count, |ui, seen| {
            let (top, first) = (ui.cursor().top(), seen.start);
            for place in seen {
                let i = place - usize::from(copied.is_some_and(|copied| place > copied));
                let one = &rows[i];
                let is_copy = copied.is_some_and(|copied| place == copied + 1);
                let edit = self.edit.as_mut();
                let edit = edit.filter(|edit| edit.file == one.id && edit.is_copy == is_copy);
                if let Some(edit) = edit {
                    let written = edit.draw(ui, one);
                    self.written(written, ui, open, requests);
                    continue;
                }
                let is_file = matches!(one.what, What::File(_));
                let is_shown = is_file && open.shown_file == Some(&one.id);
                let is_unsaved = is_file && open.unsaved.binary_search(&one.id).is_ok();
                let response = row(ui, one, is_shown, is_unsaved);
                acted = act_on(&response, one, open)
                    .map(|act| (i, act))
                    .or(acted.take());
            }
            let wanted = revealed.and_then(|file| rows.iter().position(|row| row.id == file));
            if let Some(i) = wanted {
                let top = top + (i as f32 - first as f32) * HEIGHT;
                let start = pos2(ui.min_rect().left(), top);
                let place = Rect::from_min_size(start, Vec2::splat(HEIGHT));
                let at_once = egui::style::ScrollAnimation::none();
                ui.scroll_to_rect_animation(place, None, at_once);
                ui.ctx().request_repaint();
            }
        });
        acted
    }

    /// Someone may have finished a new name.
    fn written(
        &mut self,
        written: Option<Written>,
        ui: &Ui,
        open: &Open,
        requests: &mut Vec<Request>,
    ) {
        let (Some(written), Some(edit)) = (written, &self.edit) else {
            return;
        };
        match written {
            Written::Done(to) => requests.push(Request {
                command: if edit.is_copy { COPY } else { RENAME }.into(),
                input: json!({ "folder": open.folder, "file": edit.file, "to": to }),
            }),
            Written::Cancelled => self.edit = None,
        }
        self.forget();
        ui.ctx().request_repaint();
    }

    fn act(
        &mut self,
        row: &Row,
        act: Act,
        files: &[TextFile],
        open: &Open,
        requests: &mut Vec<Request>,
    ) {
        self.forget();
        match act {
            Act::Open => self.opens = Some(row.id.clone()),
            Act::Fold(is_open) => {
                let folders = match self.search.trim().is_empty() {
                    true => &mut self.open,
                    false => &mut self.open_found,
                };
                folders.insert(row.id.clone(), is_open);
            }
            Act::New(kind) => self.begin(kind, open),
            Act::Edit { is_copy } => {
                let is_taken = |name: &str| files.iter().any(|file| file.name == name);
                (self.new, self.edit) = (None, Some(Edit::new(&row.id, is_copy, is_taken)));
            }
            Act::Delete(revision) => requests.push(Request {
                command: DELETE.into(),
                input: json!({ "folder": open.folder, "file": row.id, "revision": revision }),
            }),
        }
    }
}

/// What someone did with a row, by a click or in the menu of a right click.
fn act_on(response: &Response, row: &Row, open: &Open) -> Option<Act> {
    let mut act = None;
    match row.what {
        What::Folder { is_open, kind } => {
            if response.clicked() {
                act = Some(Act::Fold(!is_open));
            }
            let Some(kind) = kind else {
                return act;
            };
            response.context_menu(|ui| {
                let name = KINDS[kind].name.to_lowercase();
                if entry(
                    ui,
                    Icon::Plus,
                    &format!("New {name}"),
                    KINDS[kind].about,
                    None,
                ) {
                    act = Some(Act::New(kind));
                }
            });
        }
        What::File(file) => {
            if response.clicked() {
                act = Some(Act::Open);
            }
            response.context_menu(|ui| act = file_menu(ui, file, open).or(act.take()));
        }
    }
    act
}

fn file_menu(ui: &mut Ui, file: &TextFile, open: &Open) -> Option<Act> {
    let package = file.package.as_ref();
    let package =
        package.map(|name| format!("It is from the package {name}, which stays as it is"));
    let only = match &*file.name {
        PROJECT | SETTINGS => Some("The game looks for a file with just this name".into()),
        _ => None,
    };
    let fixed = package.clone().or(only);
    let mut act = None;
    if entry(
        ui,
        Icon::File,
        "Open",
        "Shows it in a tab beside the 3D view",
        None,
    ) {
        act = Some(Act::Open);
    }
    let hint = "Gives it another name. The menus and isotope.toml then use the new one.";
    if entry(ui, Icon::Pencil, "Rename", hint, fixed.as_deref()) {
        act = Some(Act::Edit { is_copy: false });
    }
    let hint = "Makes another file that says the same";
    if entry(ui, Icon::Copy, "Copy", hint, fixed.as_deref()) {
        act = Some(Act::Edit { is_copy: true });
    }
    let whole = (file.name == PROJECT).then(|| "Without it, this is no project".into());
    let mut why = package.or(whole);
    let mut revision = None;
    if why.is_none() {
        match open.files.read(&file.name) {
            Some(Ok(text)) => revision = Some(text.revision.clone()),
            Some(Err(problem)) => why = Some(problem.into()),
            None => why = Some("Reading the file".into()),
        }
    }
    let hint = "Deletes the file, after a question. You can bring it back.";
    if entry(ui, Icon::Delete, "Delete", hint, why.as_deref()) {
        act = revision.map(Act::Delete);
    }
    act
}

/// Something in the menu of a right click. It is gray if there is a reason.
fn entry(ui: &mut Ui, icon: Icon, name: &str, hint: &str, why_not: Option<&str>) -> bool {
    let icon = RichText::new(icon.letter()).font(Icon::font(ICON));
    let button = ui.add_enabled(why_not.is_none(), Button::new((icon, name)));
    // Without the letter of the icon.
    button.widget_info(|| WidgetInfo::labeled(Role::Button, why_not.is_none(), name));
    let button = button
        .on_hover_text(hint)
        .on_disabled_hover_text(why_not.unwrap_or_default());
    if button.clicked() {
        ui.close();
    }
    button.clicked()
}
