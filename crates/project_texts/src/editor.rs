// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a tab beside the 3D view shows of one text of the project.

use crate::button::button;
use crate::colors::Colors;
use crate::draft::{Draft, Note};
use crate::picture::Picture;
use crate::text::{Code, text};
use crate::users::users;
use commands::Error;
use editor_api::egui::{
    Color32, CursorIcon, Frame, Id, Label, Margin, Panel, RichText, ScrollArea, Sense, Ui,
};
use editor_api::{FileEditor, FileText, Icon, Open, Request, TextFile};
use serde_json::{Value, json};
use std::collections::HashMap;

pub(crate) const WRITE: &str = "write-file";
/// Of the strip with mistakes and warnings, at most.
const NOTES_HEIGHT: f32 = 110.0;
const ICON: f32 = 14.0;

pub(crate) struct TextEditor {
    colors: Colors,
    /// The project of the drafts.
    folder: String,
    /// By file. What is not saved stays here, whatever else is shown.
    drafts: HashMap<String, Draft>,
    /// How many drafts there were.
    count: u64,
    picture: Picture,
    entity: Option<usize>,
}

impl FileEditor for TextEditor {
    fn draw(&mut self, ui: &mut Ui, file: &str, open: &Open, requests: &mut Vec<Request>) {
        if self.folder != open.folder {
            self.folder = open.folder.into();
            self.drafts.clear();
            self.picture.forget_language();
        }
        if let Some(problem) = open.files.problem() {
            ui.colored_label(ui.visuals().error_fg_color, problem);
        }
        let Some(files) = open.files.list() else {
            return;
        };
        let found = files.iter().find(|other| other.name == file);
        let package = found.and_then(|file| file.package.as_deref());
        match package.filter(|_| !self.is_changed(file)) {
            Some(package) => self.of_package(ui, open, file, package),
            None => {
                let is_there = found.is_some() && package.is_none();
                self.file(ui, open, file, is_there, requests);
            }
        }
    }

    fn answer(&mut self, request: &Request, result: Result<&Value, &Error>) {
        let Some(file) = request.input["file"].as_str() else {
            return;
        };
        // For the others, the bottom of the window is enough, and the draft follows the file.
        if request.command != WRITE {
            return;
        }
        let Some(draft) = self.drafts.get_mut(file) else {
            return;
        };
        match result {
            Ok(answer) => {
                let lines = request.input["lines"].as_array().into_iter().flatten();
                let lines = lines.filter_map(Value::as_str);
                let text: String = lines.flat_map(|line| [line, "\n"]).collect();
                let revision = answer["revision"].as_str().unwrap_or_default();
                let warnings = answer["warnings"].as_array().into_iter().flatten();
                draft.saved(
                    text,
                    revision.into(),
                    warnings.map(|one| warning(file, one)).collect(),
                );
            }
            Err(error) => draft.mistake = Some(mistake(file, error)),
        }
    }

    fn unsaved(&self) -> Vec<String> {
        let drafts = self.drafts.iter();
        let unsaved = drafts.filter(|(_, draft)| draft.is_changed());
        let mut unsaved: Vec<_> = unsaved.map(|(file, _)| file.clone()).collect();
        unsaved.sort();
        unsaved
    }

    fn save(&mut self, file: &str, open: &Open) -> Option<Request> {
        let draft = self.drafts.get(file).filter(|draft| draft.is_changed())?;
        // Somebody can have deleted it meanwhile. Saving then makes it again.
        let mut files = open.files.list().into_iter().flatten();
        let is_own = |other: &TextFile| other.name == file && other.package.is_none();
        let is_there = open.files.list().is_none() || files.any(is_own);
        let revision = Some(draft.revision()).filter(|old| is_there && !old.is_empty());
        Some(write(open.folder, file, &draft.text, revision))
    }

    fn forget(&mut self, file: &str) {
        self.drafts.remove(file);
    }

    fn rename(&mut self, file: &str, to: &str) {
        if let Some(draft) = self.drafts.remove(file) {
            self.drafts.insert(to.into(), draft);
        }
    }

    fn take_entity(&mut self) -> Option<usize> {
        self.entity.take()
    }
}

pub(crate) fn explained(error: &Error) -> String {
    match error {
        Error::Failed { fix: Some(fix), .. } => format!("{error}\n{fix}"),
        _ => error.to_string(),
    }
}

/// With the line, if it is one of this file.
fn mistake(file: &str, error: &Error) -> Note {
    let line = match error {
        Error::Failed {
            file: Some(other),
            line,
            ..
        } if other.ends_with(file) => *line,
        _ => None,
    };
    let text = explained(error);
    Note { text, line }
}

fn warning(file: &str, warning: &Value) -> Note {
    let text = |field: &str| warning[field].as_str().unwrap_or_default();
    let error = Error::Failed {
        message: text("message").into(),
        file: Some(text("file").into()),
        line: warning["line"].as_u64().map(|line| line as usize),
        fix: warning["fix"].as_str().map(String::from),
    };
    mistake(file, &error)
}

/// Without a revision, only a new file.
pub(crate) fn write(folder: &str, file: &str, text: &str, revision: Option<&str>) -> Request {
    let lines: Vec<_> = text.lines().collect();
    Request {
        command: WRITE.into(),
        input: json!({ "folder": folder, "file": file, "lines": lines, "revision": revision }),
    }
}

impl TextEditor {
    pub fn new(colors: Colors) -> Self {
        Self {
            colors,
            folder: String::new(),
            drafts: HashMap::new(),
            count: 0,
            picture: Picture::default(),
            entity: None,
        }
    }

    /// Whether something in this file is not saved.
    fn is_changed(&self, file: &str) -> bool {
        self.drafts.get(file).is_some_and(Draft::is_changed)
    }

    /// `is_there` is false if somebody has deleted it.
    fn file(
        &mut self,
        ui: &mut Ui,
        open: &Open,
        file: &str,
        is_there: bool,
        requests: &mut Vec<Request>,
    ) {
        let (now, problem) = match open.files.read(file).filter(|_| is_there) {
            Some(Ok(now)) => (Some(now), None),
            Some(Err(why)) => (None, Some(why)),
            None => (None, None),
        };
        // Nothing to show until it has been read once.
        if now.is_none() && !self.drafts.contains_key(file) {
            if let Some(why) = problem {
                ui.colored_label(ui.visuals().error_fg_color, why);
            }
            return;
        }
        let draft = self.drafts.entry(file.into()).or_insert_with(|| {
            self.count += 1;
            Draft::new(self.count)
        });
        let theirs = now.filter(|now| draft.follow(now));
        if is_there && !draft.is_changed() {
            draft.mistake = None;
        }
        let mut saves = false;
        ui.horizontal(|ui| {
            let why = match theirs {
                Some(_) => Some("Choose first which of the two versions to keep"),
                None if draft.is_changed() || !is_there => None,
                None => Some("Everything is saved"),
            };
            let hint = "Writes the file, unless it has a mistake\nCtrl+S";
            saves = button(ui, Icon::Save, "Save", hint, why).clicked();
            let steps = now.map_or((0, 0), |now| now.steps);
            requests.extend(undo_and_redo(ui, open, file, draft, steps));
            path(ui, file);
        });
        self.entity = users(ui, file, open).or(self.entity);
        self.picture.show(ui, open, file);
        let mut line = None;
        if problem.is_some() || !is_there || theirs.is_some() || draft.has_notes() {
            strip(ui, |ui| {
                let (error, warn) = (ui.visuals().error_fg_color, ui.visuals().warn_fg_color);
                if let Some(why) = problem {
                    ui.colored_label(error, why);
                }
                if !is_there {
                    let gone = "Somebody deleted this file. Save makes it again.";
                    ui.colored_label(warn, gone);
                }
                if let Some(theirs) = theirs {
                    conflict(ui, draft, theirs);
                }
                if let Some(mistake) = &draft.mistake {
                    line = note(ui, mistake, error);
                }
                for warning in &draft.warnings {
                    line = note(ui, warning, warn).or(line);
                }
            });
        }
        let id = Id::unique(("text of", draft.id));
        let mut code = Code(&mut draft.text);
        saves |= text(ui, &mut self.colors, file, id, &mut code, line) && theirs.is_none();
        if saves && (draft.is_changed() || !is_there) {
            let revision = is_there.then_some(draft.revision());
            requests.push(write(open.folder, file, &draft.text, revision));
        }
    }

    /// People can read and copy it, but not change it.
    fn of_package(&mut self, ui: &mut Ui, open: &Open, file: &str, package: &str) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(Icon::Lock.letter()).font(Icon::font(ICON)));
            ui.label("Read only");
            path(ui, file);
        });
        let id = Id::unique(("text of package", file));
        let instead = match file.starts_with("scripts/") {
            true => "make a script here that defines the same type",
            false => "make a file here with the same name",
        };
        ui.weak(format!(
            "From the package {package}, so it can't be changed. To replace it, {instead}."
        ));
        self.entity = users(ui, file, open).or(self.entity);
        self.picture.show(ui, open, file);
        match open.files.read(file) {
            Some(Ok(now)) => {
                text(ui, &mut self.colors, file, id, &mut now.text.as_str(), None);
            }
            Some(Err(why)) => drop(ui.colored_label(ui.visuals().error_fg_color, why)),
            None => {}
        }
    }
}

/// Of the whole file, as it was saved. `steps` is how many there are of each.
fn undo_and_redo(
    ui: &mut Ui,
    open: &Open,
    file: &str,
    draft: &Draft,
    steps: (usize, usize),
) -> Option<Request> {
    let mut asked = None;
    for (icon, text, command, count, hint, why) in [
        (
            Icon::Undo,
            "Undo save",
            "undo-file",
            steps.0,
            "Takes back the last change of this file, also one of an agent",
            "No command has changed this file, or everything was taken back",
        ),
        (
            Icon::Redo,
            "Redo save",
            "redo-file",
            steps.1,
            "Makes the change again that was taken back last",
            "Nothing was taken back",
        ),
    ] {
        let why = match draft.is_changed() {
            true => Some("Save first, or take back what you wrote with Ctrl+Z in the text"),
            false => (count == 0).then_some(why),
        };
        if button(ui, icon, text, hint, why).clicked() {
            asked = Some(Request {
                command: command.into(),
                input: json!({ "folder": open.folder, "file": file }),
            });
        }
    }
    asked
}

fn path(ui: &mut Ui, file: &str) {
    let path = Label::new(RichText::new(file).weak()).truncate();
    ui.add(path).on_hover_text(file);
}

/// Below the text, which then stays where it is when something appears here.
fn strip(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let panel = Panel::bottom("notes of a file").show_separator_line(false);
    let panel = panel.frame(Frame::NONE.inner_margin(Margin::symmetric(0, 4)));
    panel.show(ui, |ui| {
        let list = ScrollArea::vertical().id_salt("notes");
        let list = list.max_height(NOTES_HEIGHT).auto_shrink([false, true]);
        list.show(ui, add);
    });
}

/// Returns the line to go to, if someone clicked it.
fn note(ui: &mut Ui, note: &Note, color: Color32) -> Option<usize> {
    let text = RichText::new(&note.text).color(color);
    let Some(line) = note.line else {
        ui.label(text);
        return None;
    };
    let text = ui.add(Label::new(text).sense(Sense::click()));
    let text = text.on_hover_cursor(CursorIcon::PointingHand);
    let text = text.on_hover_text(format!("Goes to line {line}"));
    text.clicked().then_some(line)
}

/// Somebody else changed the file meanwhile.
fn conflict(ui: &mut Ui, draft: &mut Draft, theirs: &FileText) {
    let text = "Somebody else has changed this file, and you have too.";
    ui.colored_label(ui.visuals().warn_fg_color, text);
    ui.horizontal_wrapped(|ui| {
        let mine = ui.button("Keep mine");
        let hint = "Keeps what you wrote. Saving it replaces the other version, which Undo save \
                    brings back.";
        if mine.on_hover_text(hint).clicked() {
            draft.keep(theirs);
        }
        let other = ui.button("Take theirs");
        let hint = "Shows the file as it is now. What you wrote is lost.";
        if other.on_hover_text(hint).clicked() {
            draft.take(theirs);
        }
    });
}
