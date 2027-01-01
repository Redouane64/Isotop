// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The panel of the editor that shows the packages of a project, adds others from a file or
//! from Git, and removes them. `docs/editor.md` explains it to people.

mod add;
mod data;
mod installed;

use add::Add;
use commands::Error;
use data::{Found, Installed, List, needed};
use editor_api::egui::Ui;
use editor_api::{Open, Panel, Panels, Request};
use modules::{Info, Module, RegisterError, Registry};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const LIST: &str = "list-packages";
const INSTALL: &str = "install-package";
const FIND: &str = "find-package-versions";
const REMOVE: &str = "remove-package";

pub struct PackagePanelModule;

impl Module for PackagePanelModule {
    fn info(&self) -> Info {
        Info {
            name: "package_panel",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let panel = PackagePanel::default();
        registry.slot::<Panels>().0.push(Box::new(panel));
        Ok(())
    }
}

/// What the last command did, or why it did nothing. It stays until the next one.
enum Note {
    Done(String),
    /// The person chose not to run it, or stopped it.
    Cancelled,
    Problem {
        what: String,
        fix: Option<String>,
    },
}

impl Note {
    fn refused(error: &Error) -> Self {
        let fix = match error {
            Error::NeedsConfirmation { .. } => return Self::Cancelled,
            Error::Failed { fix, .. } => fix.clone(),
            _ => None,
        };
        Self::Problem {
            what: error.to_string(),
            fix,
        }
    }

    fn draw(&self, ui: &mut Ui) {
        match self {
            Self::Done(text) => drop(ui.label(text)),
            Self::Cancelled => drop(ui.weak("Nothing was changed.")),
            Self::Problem { what, fix } => problem(ui, what, fix.as_deref()),
        }
    }
}

fn problem(ui: &mut Ui, what: &str, fix: Option<&str>) {
    ui.colored_label(ui.visuals().error_fg_color, what);
    if let Some(fix) = fix {
        ui.label(format!("To fix it: {fix}"));
    }
}

#[derive(Default)]
struct PackagePanel {
    /// The project that the panel shows.
    folder: String,
    add: Add,
    note: Option<Note>,
    /// What the project has. `None` until the first answer.
    list: Option<List>,
    list_problem: Option<Note>,
    /// The list was asked for, and nothing has changed it since.
    is_asked: bool,
}

impl Panel for PackagePanel {
    fn name(&self) -> &str {
        "Packages"
    }

    fn draw(&mut self, ui: &mut Ui, open: &Open, requests: &mut Vec<Request>) {
        if self.folder != open.folder {
            *self = Self {
                folder: open.folder.into(),
                ..Self::default()
            };
        }
        let asked = requests.len();
        let files = self.list.as_ref().map_or(&[][..], |list| &list.files);
        self.add.draw(ui, &self.folder, files, requests);
        if requests.len() > asked {
            // The next attempt begins.
            self.note = None;
        }
        if let Some(note) = &self.note {
            note.draw(ui);
        }
        ui.separator();
        self.installed(ui, requests);
        // Only once for each change, so that an error is not asked for again and again.
        if !self.is_asked {
            self.is_asked = true;
            requests.push(Request {
                command: LIST.into(),
                input: json!({ "folder": self.folder }),
            });
        }
    }

    fn answer(&mut self, request: &Request, result: Result<&Value, &Error>) {
        let input = &request.input;
        // Finding versions needs no project.
        if request.command != FIND && input["folder"] != *self.folder {
            return;
        }
        match &*request.command {
            LIST => match read::<List>(result) {
                Ok(list) => (self.list, self.list_problem) = (Some(list), None),
                Err(problem) => self.list_problem = Some(problem),
            },
            INSTALL => {
                self.is_asked = false;
                self.add.stop_installing();
                self.note = Some(match read::<Installed>(result) {
                    Ok(installed) => {
                        self.add
                            .forget(input["package"].as_str().unwrap_or_default());
                        Note::Done(installed.in_words())
                    }
                    Err(problem) => problem,
                });
            }
            FIND => {
                let address = input["package"].as_str().unwrap_or_default();
                // People may have written another address meanwhile.
                if !self.add.is_finding(address) {
                    return;
                }
                let found = read::<Found>(result).map(|found| found.versions);
                let is_empty = matches!(&found, Ok(versions) if versions.is_empty());
                self.add.found(found.as_deref().unwrap_or_default());
                self.note = match found {
                    Err(problem) => Some(problem),
                    Ok(_) if is_empty => Some(Note::Problem {
                        what: "This address has no versions yet".into(),
                        fix: Some("ask its author to add a tag such as v1.0.0 in Git".into()),
                    }),
                    Ok(_) => None,
                };
            }
            REMOVE => {
                self.is_asked = false;
                let name = input["package"].as_str().unwrap_or_default();
                self.note = Some(match result {
                    Ok(_) => Note::Done(format!("Removed {name}.")),
                    Err(error) => Note::refused(error),
                });
            }
            _ => {}
        }
    }
}

fn read<T: DeserializeOwned>(result: Result<&Value, &Error>) -> Result<T, Note> {
    let value = result.map_err(Note::refused)?;
    T::deserialize(value).map_err(|error| Note::Problem {
        what: format!("The answer can't be read: {error}"),
        fix: None,
    })
}
