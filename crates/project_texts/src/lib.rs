// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The panel of the editor with the texts of a project, such as its menus, to make and
//! change them. `docs/editor.md` explains it to people.

mod colors;
mod draft;
mod kind;
mod scripts;

use colors::Colors;
use commands::Error;
use draft::Draft;
use editor_api::egui::style::ScrollAnimation;
use editor_api::egui::{
    Align, Button, CollapsingHeader, ComboBox, Image, Key, Label, Margin, Modifiers, RichText,
    ScrollArea, TextBuffer, TextEdit, Ui, vec2,
};
use editor_api::{FilePicture, FileText, Open, Panel, Panels, PictureOf, Request, TextFile};
use highlight_api::Highlighters;
pub use kind::{KINDS, Kind};
use modules::{Info, Module, RegisterError, Registry};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

const WRITE: &str = "write-file";
/// Of the list of files.
const LIST_HEIGHT: f32 = 150.0;
/// Of the text, at least.
const TEXT_HEIGHT: f32 = 160.0;
/// Of screens that people can see a picture for.
const SIZES: [[u32; 2]; 4] = [[1280, 720], [1920, 1080], [1024, 768], [720, 1280]];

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
        let texts = Texts::new(Colors::new(highlighters));
        registry.slot::<Panels>().0.push(Box::new(texts));
        Ok(())
    }
}

struct Texts {
    colors: Colors,
    /// The project that the panel shows.
    folder: String,
    chosen: Option<String>,
    /// The text of `chosen` should come into view, because someone just opened it.
    reveals: bool,
    /// What someone clicked among the scripts of the map.
    entity: Option<usize>,
    /// By project and file. What is not saved stays here, whatever else is chosen.
    drafts: HashMap<(String, String), Draft>,
    /// Which of `KINDS` a new file has.
    kind: usize,
    name: String,
    /// Why there is no new file.
    refused: Option<String>,
    /// Which of `SIZES` the picture has.
    size: usize,
    language: Option<String>,
}

impl Panel for Texts {
    fn name(&self) -> &str {
        "Files"
    }

    fn draw(&mut self, ui: &mut Ui, open: &Open, requests: &mut Vec<Request>) {
        self.follow(open);
        if let Some(problem) = open.files.problem() {
            ui.colored_label(ui.visuals().error_fg_color, problem);
        }
        let Some(files) = open.files.list() else {
            return;
        };
        self.scripts(ui, open);
        self.list(ui, files);
        self.new_file(ui, requests);
        ui.separator();
        let Some(file) = self.chosen.clone() else {
            ui.weak("Choose a file, or make a new one.");
            return;
        };
        let found = files.iter().find(|other| other.name == file);
        let package = found.and_then(|file| file.package.as_deref());
        match package.filter(|_| !self.is_changed(&file)) {
            Some(package) => {
                self.heading(ui, &file);
                of_package(ui, &mut self.colors, open, &file, package);
            }
            None => self.file(
                ui,
                open,
                &file,
                found.is_some() && package.is_none(),
                requests,
            ),
        }
        self.picture(ui, open, &file, files);
    }

    fn open_file(&mut self, file: &str, open: &Open) -> bool {
        self.follow(open);
        self.show(file);
        true
    }

    fn take_entity(&mut self) -> Option<usize> {
        self.entity.take()
    }

    fn answer(&mut self, request: &Request, result: Result<&Value, &Error>) {
        let Some(file) = request.input["file"].as_str() else {
            return;
        };
        // For the others, the bottom of the window is enough, and the panel follows the file.
        if request.command != WRITE {
            return;
        }
        let key = (self.folder.clone(), file.to_owned());
        match result {
            Ok(answer) => {
                let lines = request.input["lines"].as_array().into_iter().flatten();
                let lines = lines.filter_map(Value::as_str);
                let text: String = lines.flat_map(|line| [line, "\n"]).collect();
                let revision = answer["revision"].as_str().unwrap_or_default();
                let warnings = answer["warnings"].as_array().into_iter().flatten();
                let warnings = warnings.map(warning).collect();
                let is_new = !self.drafts.contains_key(&key);
                let draft = self.drafts.entry(key).or_default();
                if is_new {
                    draft.text = text.clone();
                }
                draft.saved(text, revision.into(), warnings);
                if self.chosen.as_deref() != Some(file) {
                    self.chosen = Some(file.into());
                    (self.refused, self.name) = (None, String::new());
                }
            }
            Err(error) => {
                let why = Some(explained(error));
                match self.drafts.get_mut(&key) {
                    Some(draft) if self.chosen.as_deref() == Some(file) => draft.mistake = why,
                    _ => self.refused = why,
                }
            }
        }
    }
}

fn explained(error: &Error) -> String {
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

impl Texts {
    fn new(colors: Colors) -> Self {
        Self {
            colors,
            folder: String::new(),
            chosen: None,
            reveals: false,
            entity: None,
            drafts: HashMap::new(),
            kind: 0,
            name: String::new(),
            refused: None,
            size: 0,
            language: None,
        }
    }

    /// Leaves what belongs to another project.
    fn follow(&mut self, open: &Open) {
        if self.folder != open.folder {
            self.folder = open.folder.into();
            (self.chosen, self.refused, self.language) = (None, None, None);
        }
    }

    /// What is not saved of another file stays in its draft.
    fn show(&mut self, file: &str) {
        (self.chosen, self.reveals) = (Some(file.into()), true);
    }

    /// The name above the text. It comes into view if someone just opened the file.
    fn heading(&mut self, ui: &mut Ui, file: &str) {
        let heading = ui.strong(file);
        if std::mem::take(&mut self.reveals) {
            heading.scroll_to_me_animation(Some(Align::TOP), ScrollAnimation::none());
        }
    }

    /// Whether something in this file is not saved.
    fn is_changed(&self, file: &str) -> bool {
        let key = (self.folder.clone(), file.to_owned());
        self.drafts.get(&key).is_some_and(Draft::is_changed)
    }

    fn list(&mut self, ui: &mut Ui, files: &[TextFile]) {
        let list = ScrollArea::vertical()
            .id_salt("files")
            .auto_shrink([false, true]);
        list.max_height(LIST_HEIGHT).show(ui, |ui| {
            let mut parts: BTreeMap<Option<&str>, Vec<&str>> = BTreeMap::new();
            for file in files {
                let part = parts.entry(file.package.as_deref()).or_default();
                part.push(&file.name);
            }
            // The project's own come first.
            for (package, files) in parts {
                let Some(package) = package else {
                    self.rows(ui, &files);
                    continue;
                };
                CollapsingHeader::new(format!("Package {package}"))
                    .show(ui, |ui| self.rows(ui, &files))
                    .header_response
                    .on_hover_text("Files of this package, which you can only read");
            }
        });
    }

    fn rows(&mut self, ui: &mut Ui, files: &[&str]) {
        let mut last = None;
        // Those without a folder come first.
        let (inside, single): (Vec<&str>, Vec<&str>) =
            files.iter().partition(|file| file.contains('/'));
        for file in single.into_iter().chain(inside) {
            let (folder, name) = file.split_once('/').unwrap_or(("", file));
            if last.replace(folder) != Some(folder) && !folder.is_empty() {
                ui.weak(folder);
            }
            let text = match self.is_changed(file) {
                true => format!("{name} (not saved)"),
                false => name.into(),
            };
            let is_chosen = self.chosen.as_deref() == Some(file);
            let row = ui.selectable_label(is_chosen, text);
            let hint = "Shows this file. What you wrote into another one stays there.";
            if row.on_hover_text(hint).clicked() {
                self.chosen = Some(file.to_string());
            }
        }
    }

    fn new_file(&mut self, ui: &mut Ui, requests: &mut Vec<Request>) {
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
                requests.push(self.write(&file, &text, None));
            }
        });
        if let Some(refused) = &self.refused {
            ui.colored_label(ui.visuals().error_fg_color, refused);
        }
    }

    fn write(&self, file: &str, text: &str, revision: Option<&str>) -> Request {
        let lines: Vec<_> = text.lines().collect();
        Request {
            command: WRITE.into(),
            input: json!({
                "folder": self.folder, "file": file, "lines": lines, "revision": revision,
            }),
        }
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
        let key = (self.folder.clone(), file.to_owned());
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
        self.heading(ui, file);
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
            requests.push(self.write(file, &text, is_there.then_some(&revision)));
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
