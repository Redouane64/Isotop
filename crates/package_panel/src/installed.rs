// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The packages that the project has.

use crate::data::Package;
use crate::{PackagePanel, REMOVE, needed, problem};
use editor_api::Request;
use editor_api::egui::Ui;
use serde_json::json;

impl PackagePanel {
    pub(crate) fn installed(&mut self, ui: &mut Ui, requests: &mut Vec<Request>) {
        ui.horizontal(|ui| {
            ui.strong("In this project");
            let refresh = ui.small_button("Refresh");
            let refresh =
                refresh.on_hover_text("Reads the list again, such as after a change through Git");
            if refresh.clicked() {
                self.is_asked = false;
            }
        });
        if let Some(problem) = &self.list_problem {
            problem.draw(ui);
        }
        let Some(list) = &self.list else {
            if self.list_problem.is_none() {
                ui.weak("Reading the packages...");
            }
            return;
        };
        if list.packages.is_empty() {
            ui.weak("The project has no packages yet.");
        }
        for (i, package) in list.packages.iter().enumerate() {
            ui.push_id(i, |ui| {
                ui.group(|ui| {
                    ui.set_width(ui.available_width());
                    about(ui, package);
                    ui.horizontal_wrapped(|ui| {
                        if let Some(from) = &package.from {
                            let other = ui.button("Other version");
                            let other = other.on_hover_text(
                                "Finds the versions of this package, to install another one",
                            );
                            if other.clicked() {
                                self.note = None;
                                self.add.other_version(from, requests);
                            }
                        }
                        let remove = ui.button("Remove").on_hover_text(
                            "Takes the package out of this project. It asks first if something \
                             still uses the package.",
                        );
                        if remove.clicked() {
                            self.note = None;
                            requests.push(Request {
                                command: REMOVE.into(),
                                input: json!({ "folder": self.folder, "package": package.name }),
                            });
                        }
                    });
                });
            });
        }
    }
}

fn about(ui: &mut Ui, package: &Package) {
    ui.horizontal_wrapped(|ui| {
        ui.strong(&package.name);
        ui.label(&package.version);
    });
    if let Some(author) = &package.author {
        ui.label(format!("By {author}"));
    }
    if let Some(license) = &package.license {
        ui.label(format!("License: {license}"));
    }
    ui.horizontal_wrapped(|ui| match &package.from {
        Some(from) => {
            ui.weak("From");
            // By itself, so that people can copy all of it with a triple click.
            ui.label(from);
        }
        None => drop(ui.weak("From a file")),
    });
    if !package.needs.is_empty() {
        ui.label(format!("Needs {}", needed(&package.needs)));
    }
    if let Some(found) = &package.problem {
        problem(ui, &found.in_words(), found.fix.as_deref());
    }
}
