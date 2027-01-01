// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a tab beside the 3D view shows of one text of the project.

use crate::colors::Colors;
use crate::draft::Draft;
use commands::Error;
use editor_api::egui::{
    Button, ComboBox, Image, Key, Label, Margin, Modifiers, RichText, ScrollArea, TextBuffer,
    TextEdit, Ui, vec2,
};
use editor_api::{FileEditor, FilePicture, FileText, Open, PictureOf, Request, TextFile};
use serde_json::{Value, json};
use std::collections::HashMap;

pub(crate) const WRITE: &str = "write-file";
/// Of the text, at least.
const TEXT_HEIGHT: f32 = 160.0;
/// Of screens that people can see a picture for.
const SIZES: [[u32; 2]; 4] = [[1280, 720], [1920, 1080], [1024, 768], [720, 1280]];

pub(crate) struct TextEditor {
    colors: Colors,
    /// The project of the drafts.
    folder: String,
    /// By file. What is not saved stays here, whatever else is shown.
    drafts: HashMap<String, Draft>,
    /// Which of `SIZES` the picture has.
    size: usize,
    language: Option<String>,
    entity: Option<usize>,
}

impl FileEditor for TextEditor {
    fn draw(&mut self, ui: &mut Ui, file: &str, open: &Open, requests: &mut Vec<Request>) {
        if self.folder != open.folder {
            self.folder = open.folder.into();
            self.drafts.clear();
            self.language = None;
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
            Some(package) => of_package(ui, &mut self.colors, open, file, package),
            None => {
                let is_there = found.is_some() && package.is_none();
                self.file(ui, open, file, is_there, requests);
            }
        }
        self.picture(ui, open, file, files);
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
                draft.saved(text, revision.into(), warnings.map(warning).collect());
            }
            Err(error) => draft.mistake = Some(explained(error)),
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
        let revision = Some(draft.revision()).filter(|revision| !revision.is_empty());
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

fn warning(warning: &Value) -> String {
    let text = |field: &str| warning[field].as_str().unwrap_or_default();
    let error = Error::Failed {
        message: text("message").into(),
        file: Some(text("file").into()),
        line: warning["line"].as_u64().map(|line| line as usize),
        fix: warning["fix"].as_str().map(String::from),
    };
    explained(&error)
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
            size: 0,
            language: None,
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
        let now = open.files.read(file).filter(|_| is_there);
        let key = file.to_owned();
        let now = match now {
            Some(Ok(now)) => Some(now),
            Some(Err(why)) => {
                ui.colored_label(ui.visuals().error_fg_color, why);
                None
            }
            None => None,
        };
        // Nothing to show until it has been read once.
        if now.is_none() && !self.drafts.contains_key(&key) {
            return;
        }
        let draft = self.drafts.entry(key).or_default();
        let theirs = now.filter(|now| draft.follow(now));
        let mut saves = false;
        ui.horizontal_wrapped(|ui| {
            let can_save = theirs.is_none() && (draft.is_changed() || !is_there);
            let save = ui.add_enabled(can_save, Button::new("Save"));
            let save = save
                .on_hover_text("Writes the file, unless it has a mistake\nCtrl+S")
                .on_disabled_hover_text(match theirs {
                    Some(_) => "Choose first which of the two versions to keep",
                    None => "Everything is saved",
                });
            saves = save.clicked();
            let steps = now.map_or((0, 0), |now| now.steps);
            for (text, command, count, hint, why) in [
                (
                    "Undo save",
                    "undo-file",
                    steps.0,
                    "Takes back the last change of this file, also one of an agent",
                    "No command has changed this file, or everything was taken back",
                ),
                (
                    "Redo save",
                    "redo-file",
                    steps.1,
                    "Makes the change again that was taken back last",
                    "Nothing was taken back",
                ),
            ] {
                let is_changed = draft.is_changed();
                let button = ui.add_enabled(count > 0 && !is_changed, Button::new(text));
                let button = button
                    .on_hover_text(hint)
                    .on_disabled_hover_text(match is_changed {
                        true => "Save first, or take back what you wrote with Ctrl+Z in the text",
                        false => why,
                    });
                if button.clicked() {
                    requests.push(Request {
                        command: command.into(),
                        input: json!({ "folder": open.folder, "file": file }),
                    });
                }
            }
        });
        if !is_there {
            let gone = "Somebody deleted this file. Save makes it again.";
            ui.colored_label(ui.visuals().warn_fg_color, gone);
        }
        if let Some(theirs) = theirs {
            conflict(ui, draft, theirs);
        }
        saves |= text(ui, &mut self.colors, file, &mut draft.text) && theirs.is_none();
        if is_there && !draft.is_changed() {
            draft.mistake = None;
        }
        if let Some(mistake) = &draft.mistake {
            ui.colored_label(ui.visuals().error_fg_color, mistake);
        }
        for warning in &draft.warnings {
            ui.colored_label(ui.visuals().warn_fg_color, warning);
        }
        if saves && (draft.is_changed() || !is_there) {
            let (text, revision) = (draft.text.clone(), draft.revision().to_owned());
            requests.push(write(
                open.folder,
                file,
                &text,
                is_there.then_some(&revision),
            ));
        }
    }

    fn picture(&mut self, ui: &mut Ui, open: &Open, file: &str, files: &[TextFile]) {
        let mut wanted = PictureOf {
            file: file.into(),
            size: SIZES[self.size],
            language: self.language.clone(),
        };
        if let FilePicture::None = open.files.picture(&wanted) {
            return;
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            let title = |[width, height]: [u32; 2]| format!("{width} x {height}");
            let sizes = ComboBox::from_id_salt("size").selected_text(title(wanted.size));
            let sizes = sizes.show_ui(ui, |ui| {
                for (i, size) in SIZES.into_iter().enumerate() {
                    ui.selectable_value(&mut self.size, i, title(size))
                        .on_hover_text("Shows it on a screen of this size, in pixels");
                }
            });
            sizes.response.on_hover_text("The size of the screen");
            let languages = files.iter().filter_map(|file| {
                let name = file.name.strip_prefix("texts/")?;
                name.strip_suffix(".toml")
            });
            let mut languages = languages.peekable();
            if languages.peek().is_none() {
                return;
            }
            const WRITTEN: &str = "As written";
            let shown = self.language.as_deref().unwrap_or(WRITTEN).to_owned();
            let choice = ComboBox::from_id_salt("language").selected_text(shown);
            let choice = choice.show_ui(ui, |ui| {
                ui.selectable_value(&mut self.language, None, WRITTEN)
                    .on_hover_text("Shows its texts without a translation");
                for language in languages {
                    ui.selectable_value(&mut self.language, Some(language.into()), language)
                        .on_hover_text("Shows its texts in this language");
                }
            });
            choice.response.on_hover_text("The language of the texts");
        });
        (wanted.size, wanted.language) = (SIZES[self.size], self.language.clone());
        match open.files.picture(&wanted) {
            FilePicture::None => {}
            FilePicture::Loading => drop(ui.weak("Drawing the picture")),
            FilePicture::Failed(why) => {
                ui.colored_label(ui.visuals().error_fg_color, why);
            }
            FilePicture::Ready(picture) => {
                let width = ui.available_width().min(picture.size.x);
                let size = vec2(width, width * picture.size.y / picture.size.x);
                ui.add(Image::from_texture(picture).fit_to_exact_size(size))
                    .on_hover_text("What players see, as it was saved last");
            }
        }
    }
}

/// People can read and copy it, but not change it.
fn of_package(ui: &mut Ui, colors: &mut Colors, open: &Open, file: &str, package: &str) {
    let instead = match file.starts_with("scripts/") {
        true => "make a script here that defines the same type",
        false => "make a file here with the same name",
    };
    ui.weak(format!(
        "From the package {package}, so it can't be changed. To replace it, {instead}."
    ));
    match open.files.read(file) {
        Some(Ok(now)) => drop(text(ui, colors, file, &mut now.text.as_str())),
        Some(Err(why)) => drop(ui.colored_label(ui.visuals().error_fg_color, why)),
        None => {}
    }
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

/// The text with the numbers of its lines. Returns whether someone pressed Ctrl+S in it.
fn text(ui: &mut Ui, colors: &mut Colors, file: &str, text: &mut dyn TextBuffer) -> bool {
    let height = (ui.clip_rect().height() / 2.0).max(TEXT_HEIGHT);
    let area = ScrollArea::both().id_salt("text").max_height(height);
    // Otherwise it would get only what the lists above leave of the panel.
    let area = area.min_scrolled_height(height);
    let area = area.auto_shrink([false, true]).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            let count = text.as_str().matches('\n').count() + 1;
            let numbers: Vec<_> = (1..=count).map(|n| format!("{n:>3}")).collect();
            let numbers = RichText::new(numbers.join("\n")).monospace().weak();
            ui.add(Label::new(numbers).selectable(false).extend());
            let mut layout = |ui: &Ui, text: &dyn TextBuffer, _: f32| {
                let job = colors.layout(ui, file, text.as_str());
                ui.fonts_mut(|fonts| fonts.layout_job(job))
            };
            let field = TextEdit::multiline(text)
                .id_salt(file)
                .code_editor()
                .layouter(&mut layout)
                .margin(Margin::ZERO)
                .desired_width(f32::INFINITY);
            ui.add(field).has_focus()
        })
    });
    area.inner.inner && ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::S))
}
