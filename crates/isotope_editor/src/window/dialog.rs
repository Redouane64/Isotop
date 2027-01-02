// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Asks the person at the window before something gets lost: before a command that needs
//! it, and before text that is not saved goes away. Agents can't answer: theirs is
//! `question.rs`. It also says once that Isotope crashed earlier.

use super::apart::{Job, is_slow};
use super::*;
use crate::crashes::SHOW;
use project::{ProjectSettings, SettingsFile};
use std::path::Path;
use ui_egui::egui::{Button, Color32, Frame, Id, Modal, Modifiers};

const WIDTH: f32 = 420.0;
/// Of the input of a command. The rest can be scrolled to.
const HEIGHT: f32 = 160.0;
/// The names of so many files are shown.
const MAX_FILES: usize = 10;

/// What the window asks. Nothing else gets the mouse or the keys meanwhile.
pub(super) struct Dialog {
    about: About,
    /// It has just appeared, and its first button needs the keyboard.
    is_new: bool,
}

enum About {
    /// Whether to run a command.
    Command {
        asker: Option<Asker>,
        request: Request,
        description: String,
        /// Why it has to ask, if it does not always.
        reason: Option<String>,
        /// What people wrote into the file that it deletes.
        loses_text: bool,
    },
    Unsaved {
        files: Vec<String>,
        then: Then,
    },
    /// An earlier run crashed, and left this file.
    Crash {
        report: String,
    },
}

/// What loses the text that is not saved.
pub(super) enum Then {
    CloseFile(String),
    CloseWindow,
    OpenProject(String),
    CreateProject,
}

#[derive(Clone, Copy)]
pub(super) enum Answer {
    /// Run the command, save the files, or open the folder.
    Yes,
    DontSave,
    Cancel,
}

/// The text of a button, its tooltip and its color.
type Choice<'a> = (&'a str, &'a str, Option<Color32>);

fn name_of(file: &str) -> &str {
    file.rsplit('/').next().unwrap_or_default()
}

/// The file that a command is about, if it is this command.
fn file_of<'a>(request: &'a Request, command: &str) -> Option<&'a str> {
    request.input["file"]
        .as_str()
        .filter(|_| request.command == command)
}

impl Dialog {
    fn new(about: About) -> Self {
        Self {
            about,
            is_new: true,
        }
    }

    /// In the middle of the window, which gets darker.
    pub fn show(&mut self, ctx: &egui::Context, asks: &mut Vec<Ask>) {
        let mut answer = None;
        let frame = Frame::popup(&ctx.global_style()).inner_margin(16.0);
        Modal::new(Id::unique("dialog"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(WIDTH);
                ui.spacing_mut().item_spacing.y = 8.0;
                answer = match &self.about {
                    About::Command { .. } => self.command(ui),
                    About::Unsaved { files, then } => self.unsaved(ui, files, then),
                    About::Crash { report } => self.crash(ui, report),
                };
            });
        self.is_new = false;
        // Not a click beside it, which can be the second one of a double click.
        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, egui::Key::Escape)) {
            answer = Some(Answer::Cancel);
        }
        asks.extend(answer.map(Ask::Answer));
    }

    fn command(&self, ui: &mut egui::Ui) -> Option<Answer> {
        let About::Command {
            request,
            description,
            reason,
            loses_text,
            ..
        } = &self.about
        else {
            return None;
        };
        let deleted = file_of(request, "delete-file");
        match deleted {
            Some(file) => {
                title(ui, &format!("Delete {file}?"));
                // Only texts and maps have versions.
                let is_kept = !file.ends_with(".png") && !file.ends_with(".glb");
                ui.label(match is_kept {
                    true => "You can bring it back with undo later.",
                    false => "Nothing can bring it back.",
                });
                if *loses_text {
                    ui.label("What you wrote there and did not save is lost.");
                }
            }
            None => {
                title(ui, &format!("Run {}?", request.command));
                ui.label(description);
                if let Some(reason) = reason {
                    ui.label(reason);
                }
                Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let list = ScrollArea::vertical().max_height(HEIGHT);
                    let input = format!("{:#}", request.input);
                    list.show(ui, |ui| ui.label(RichText::new(input).monospace()));
                });
            }
        }
        let red = Color32::from_rgb(150, 40, 40);
        let yes = match deleted {
            Some(_) => ("Delete", "Deletes the file", Some(red)),
            None => ("Run", "Runs the command", None),
        };
        let choices = [
            (yes, Answer::Yes),
            (("Cancel", "Changes nothing", None), Answer::Cancel),
        ];
        self.buttons(ui, &choices, 1)
    }

    fn unsaved(&self, ui: &mut egui::Ui, files: &[String], then: &Then) -> Option<Answer> {
        let save = match files {
            [file] => {
                title(ui, &format!("Save changes to {}?", name_of(file)));
                ui.weak(file);
                ("Save", "Saves the file, and goes on")
            }
            _ => {
                title(ui, &format!("Save changes to {} files?", files.len()));
                for file in files.iter().take(MAX_FILES) {
                    ui.weak(file);
                }
                if let Some(more) = files.len().checked_sub(MAX_FILES + 1) {
                    ui.weak(format!("and {} more", more + 1));
                }
                ("Save all", "Saves these files, and goes on")
            }
        };
        ui.label("If you don't save, what you wrote is lost.");
        let cancel = match then {
            Then::CloseFile(_) => "Leaves the file open",
            Then::CloseWindow => "Leaves the window open",
            Then::OpenProject(_) | Then::CreateProject => "Stays in this project",
        };
        let blue = ui.visuals().selection.bg_fill;
        let choices = [
            ((save.0, save.1, Some(blue)), Answer::Yes),
            (
                ("Don't save", "Goes on without what you wrote", None),
                Answer::DontSave,
            ),
            (("Cancel", cancel, None), Answer::Cancel),
        ];
        self.buttons(ui, &choices, 0)
    }

    fn crash(&self, ui: &mut egui::Ui, report: &str) -> Option<Answer> {
        title(ui, "Isotope crashed earlier");
        ui.label("This file says what happened:");
        ui.weak(report);
        ui.label("Nothing was sent to anyone.");
        let open = "Shows the file in its folder, with the logs";
        let close = "Goes on. Help, Show crash reports opens the folder later.";
        let choices = [
            (("Open folder", open, None), Answer::Yes),
            (("Close", close, None), Answer::Cancel),
        ];
        self.buttons(ui, &choices, 1)
    }

    /// The keyboard starts at `first`.
    fn buttons(
        &self,
        ui: &mut egui::Ui,
        choices: &[(Choice, Answer)],
        first: usize,
    ) -> Option<Answer> {
        let mut answer = None;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().button_padding = egui::vec2(12.0, 5.0);
            for (i, ((text, hint, color), means)) in choices.iter().enumerate() {
                let mut button = Button::new(*text);
                if let Some(color) = color {
                    let text = RichText::new(*text).color(Color32::WHITE);
                    button = Button::new(text).fill(*color);
                }
                let button = ui.add(button).on_hover_text(*hint);
                if self.is_new && i == first {
                    button.request_focus();
                }
                if button.clicked() {
                    answer = Some(*means);
                }
            }
        });
        answer
    }
}

fn title(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).strong().size(17.0));
}

/// Opens the folder with the crash reports.
pub(super) fn open_reports() -> Request {
    Request {
        command: SHOW.into(),
        input: json!({ "open": true }),
    }
}

impl Editor {
    /// Runs when the window opens, before anything else can ask.
    pub(super) fn tell_about_last_crash(&mut self) {
        let crashes = self.crashes();
        let report = crashes.and_then(|crashes| crashes.diagnostics.take_untold_crash());
        if let Some(name) = report.as_deref().and_then(Path::file_name) {
            let report = name.to_string_lossy().into_owned();
            self.shown.dialog = Some(Dialog::new(About::Crash { report }));
        }
    }

    /// Runs a command of this window. Only the person at it can have asked for that, so the
    /// person is also the one to confirm it.
    ///
    /// One that can take minutes only starts here, and `follow_apart` brings its answer.
    pub(super) fn run_asked(&mut self, asker: Option<Asker>, request: Request, confirmed: bool) {
        let job = Job {
            asker,
            request,
            confirmed,
        };
        if is_slow(&job.request.command) {
            self.shown.apart.add(job);
            return;
        }
        let request = &job.request;
        let call = Call {
            command: &request.command,
            input: request.input.clone(),
            confirmed,
        };
        let result = match self.needs_saving(request) {
            Some(error) => Err(error),
            None => self.commands.run(&mut self.context, call),
        };
        self.take_result(job, result);
    }

    /// Shows what a command answered, also to whoever asked for it, or lets the person
    /// confirm it.
    pub(super) fn take_result(&mut self, job: Job, result: Result<Value, Error>) {
        let Job {
            asker,
            request,
            confirmed,
        } = job;
        if let Err(Error::NeedsConfirmation { reason, .. }) = &result
            && !confirmed
            && self.shown.dialog.is_none()
        {
            let mut commands = self.commands.list();
            let info = commands.find(|info| info.name == request.command);
            let file = file_of(&request, "delete-file");
            self.shown.dialog = Some(Dialog::new(About::Command {
                asker,
                description: info.map_or_else(String::new, |info| info.description.clone()),
                reason: reason.clone(),
                loses_text: file.is_some_and(|file| self.unsaved().iter().any(|f| f == file)),
                request,
            }));
            return;
        }
        self.tell(asker, &request, result.as_ref());
        if result.is_ok() {
            self.follow_file(&request);
        }
        self.show_result(&request.command, result);
    }

    pub(super) fn tell(
        &mut self,
        asker: Option<Asker>,
        request: &Request,
        answer: Result<&Value, &Error>,
    ) {
        match asker {
            Some(Asker::Panel(panel)) => self.added.panels.0[panel].answer(request, answer),
            Some(Asker::Files(editor)) => self.added.editors.0[editor].answer(request, answer),
            None => {}
        }
    }

    /// Why a file can't get its new name yet. What is not saved would be lost, or be in
    /// conflict with what the command writes there.
    fn needs_saving(&self, request: &Request) -> Option<Error> {
        file_of(request, "rename-file")?;
        let to = request.input["to"].as_str();
        let mut unsaved = self.unsaved().into_iter();
        let file = unsaved.find(|file| {
            let can_name_files = file == ProjectSettings::FILE || file.starts_with("menus/");
            Some(&**file) == to || can_name_files
        })?;
        Some(Error::Failed {
            message: "has text that is not saved, which the new name could change".into(),
            file: Some(file),
            line: None,
            fix: Some("save it or close it first".into()),
        })
    }

    /// The tab of a file follows what the person did to it.
    fn follow_file(&mut self, request: &Request) {
        if request.input["folder"].as_str() != self.shown.project.as_deref() {
            return;
        }
        if let Some(file) = file_of(request, "delete-file") {
            self.close_file(file);
        }
        if let Some(file) = file_of(request, "rename-file")
            && let Some(to) = request.input["to"].as_str()
        {
            self.shown.tabs.rename(file, to);
            for editor in &mut self.added.editors.0 {
                editor.rename(file, to);
            }
        }
    }

    /// The files with something that is not saved.
    pub(super) fn unsaved(&self) -> Vec<String> {
        let editors = self.added.editors.0.iter();
        editors.flat_map(|editor| editor.unsaved()).collect()
    }

    /// Goes on at once if nothing gets lost.
    pub(super) fn ask_to_save(&mut self, window: &mut dyn Window, then: Then) -> AppResult<()> {
        let mut files = self.unsaved();
        if let Then::CloseFile(file) = &then {
            files.retain(|other| other == file);
        }
        if files.is_empty() {
            return self.go_on(window, then);
        }
        tracing::info!(files = files.len(), "asking whether to save");
        self.look_around(window, false);
        self.is_outdated = true;
        self.shown.dialog = Some(Dialog::new(About::Unsaved { files, then }));
        Ok(())
    }

    fn go_on(&mut self, window: &mut dyn Window, then: Then) -> AppResult<()> {
        match then {
            Then::CloseFile(file) => self.close_file(&file),
            Then::CloseWindow => {
                if let Some(problem) = self.finish_writing() {
                    tracing::warn!(problem, "a property was not written");
                }
                self.keep_now();
                self.is_over = true;
            }
            Then::OpenProject(project) => self.open_project(window, project)?,
            Then::CreateProject => self.create_project(window)?,
        }
        Ok(())
    }

    pub(super) fn answer_dialog(
        &mut self,
        window: &mut dyn Window,
        answer: Answer,
    ) -> AppResult<()> {
        let about = self.shown.dialog.take().map(|dialog| dialog.about);
        match (about, answer) {
            (
                Some(About::Command {
                    asker,
                    request,
                    reason,
                    ..
                }),
                Answer::Cancel,
            ) if is_slow(&request.command) => {
                // The asker may show that it still waits.
                let error = Error::NeedsConfirmation {
                    command: request.command.clone(),
                    reason,
                };
                self.tell(asker, &request, Err(&error));
            }
            (None, _) | (_, Answer::Cancel) => {}
            (Some(About::Command { asker, request, .. }), _) => {
                self.run_asked(asker, request, true);
            }
            (Some(About::Crash { .. }), _) => self.run_asked(None, open_reports(), false),
            (Some(About::Unsaved { files, then }), Answer::Yes) => {
                let mut failed = files.iter().filter(|file| !self.save_file(file));
                // Its editor says why.
                match failed.next().cloned() {
                    Some(file) => {
                        // The others are saved all the same.
                        failed.for_each(drop);
                        self.open_file(&file);
                    }
                    None => self.go_on(window, then)?,
                }
            }
            (Some(About::Unsaved { then, .. }), Answer::DontSave) => self.go_on(window, then)?,
        }
        Ok(())
    }

    /// Returns whether everything in this file is saved now.
    pub(super) fn save_file(&mut self, file: &str) -> bool {
        let open = self.shown.open();
        let editors = self.added.editors.0.iter_mut().enumerate();
        let mut requests = editors.filter_map(|(i, editor)| Some((i, editor.save(file, &open)?)));
        if let Some((editor, request)) = requests.next() {
            self.run_asked(Some(Asker::Files(editor)), request, false);
        }
        !self.unsaved().iter().any(|other| other == file)
    }

    /// With what was not saved there.
    pub(super) fn close_file(&mut self, file: &str) {
        self.shown.tabs.close(file);
        for editor in &mut self.added.editors.0 {
            editor.forget(file);
        }
    }
}
