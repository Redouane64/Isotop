// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The top of the panel, which adds a package from a file or from Git.

use crate::{FIND, INSTALL};
use editor_api::Request;
use editor_api::egui::{Button, ComboBox, TextEdit, Ui};
use serde_json::json;

/// More than any address needs.
const MAX_TEXT: usize = 2000;
const VERSION_WIDTH: f32 = 110.0;

/// What the panel waits for.
#[derive(Default, PartialEq)]
enum Waits {
    #[default]
    No,
    /// The versions of this address.
    Versions(String),
    Install,
    /// The window asked whether to install, and tells nobody if people don't want it.
    Question,
}

#[derive(Default)]
pub struct Add {
    /// A file, or an address in Git.
    source: String,
    version: String,
    /// Those of the address, newest first. Empty until they have been found.
    versions: Vec<String>,
    waits: Waits,
    /// The field for the address should come into view.
    reveals: bool,
}

fn is_address(source: &str) -> bool {
    source.contains("://") || source.starts_with("git@")
}

impl Add {
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        folder: &str,
        files: &[String],
        requests: &mut Vec<Request>,
    ) {
        self.source(ui, files);
        let source = self.source.trim().to_owned();
        let is_address = is_address(&source);
        ui.horizontal_wrapped(|ui| {
            if is_address {
                self.version(ui, &source, requests);
            }
            self.install(ui, folder, &source, is_address, requests);
        });
        self.waiting(ui);
    }

    fn source(&mut self, ui: &mut Ui, files: &[String]) {
        let title = ui.label("File or Git address");
        let field = TextEdit::singleline(&mut self.source)
            .hint_text("https://github.com/ada/city-props")
            .char_limit(MAX_TEXT)
            .desired_width(f32::INFINITY);
        let field = ui.add(field).labelled_by(title.id).on_hover_text(
            "Where the package is: a file that ends in .package, or the address of a project \
             in Git. If the project is in a folder there, add # and the folder.",
        );
        if std::mem::take(&mut self.reveals) {
            field.scroll_to_me(None);
        }
        let mut is_other = field.changed();
        if !files.is_empty() {
            let list = ComboBox::from_id_salt("files").selected_text("Choose a file");
            let list = list.show_ui(ui, |ui| {
                for file in files {
                    let is_chosen = self.source == *file;
                    let entry = ui.selectable_label(is_chosen, file);
                    if entry.on_hover_text("Uses this package file").clicked() {
                        self.source.clone_from(file);
                        is_other = true;
                    }
                }
            });
            list.response
                .on_hover_text("The package files beside your projects");
        }
        if is_other {
            self.is_other();
        }
    }

    /// What was found belongs to another address.
    fn is_other(&mut self) {
        if !self.versions.is_empty() {
            self.versions.clear();
            self.version.clear();
        }
        if matches!(self.waits, Waits::Versions(_)) {
            self.waits = Waits::No;
        }
    }

    fn version(&mut self, ui: &mut Ui, address: &str, requests: &mut Vec<Request>) {
        if self.versions.is_empty() {
            let field = TextEdit::singleline(&mut self.version)
                .hint_text("Version")
                .char_limit(MAX_TEXT)
                .desired_width(VERSION_WIDTH);
            ui.add(field)
                .on_hover_text("The version to install, such as 1.2.0");
        } else {
            let list = ComboBox::from_id_salt("versions").selected_text(&self.version);
            let list = list.width(VERSION_WIDTH).show_ui(ui, |ui| {
                for version in &self.versions {
                    ui.selectable_value(&mut self.version, version.clone(), version)
                        .on_hover_text("Chooses this version");
                }
            });
            list.response
                .on_hover_text("The version to install. The newest is at the top.");
        }
        let is_free = !matches!(self.waits, Waits::Versions(_));
        let find = ui.add_enabled(is_free, Button::new("Find versions"));
        let find = find
            .on_hover_text("Asks the address which versions of the package it has")
            .on_disabled_hover_text("It is looking for them already");
        if find.clicked() {
            self.find(address, requests);
        }
    }

    fn find(&mut self, address: &str, requests: &mut Vec<Request>) {
        self.waits = Waits::Versions(address.into());
        requests.push(Request {
            command: FIND.into(),
            input: json!({ "package": address }),
        });
    }

    /// People can click it again while it installs. Otherwise it would stay gray if they
    /// don't want to answer the window's question with yes, because nobody hears of that.
    fn install(
        &mut self,
        ui: &mut Ui,
        folder: &str,
        source: &str,
        is_address: bool,
        requests: &mut Vec<Request>,
    ) {
        let version = self.version.trim();
        let why = if source.is_empty() {
            Some("Write a file or an address first")
        } else if matches!(self.waits, Waits::Versions(_)) {
            Some("Wait until the versions have been found")
        } else if is_address && version.is_empty() {
            Some("Click Find versions, or write a version first")
        } else {
            None
        };
        let install = ui.add_enabled(why.is_none(), Button::new("Install"));
        let install = install
            .on_hover_text("Puts the package into this project, or replaces another version of it")
            .on_disabled_hover_text(why.unwrap_or_default());
        if !install.clicked() || install.double_clicked() {
            return;
        }
        let mut input = json!({ "folder": folder, "package": source });
        if is_address {
            input["version"] = version.into();
        }
        self.waits = Waits::Install;
        requests.push(Request {
            command: INSTALL.into(),
            input,
        });
    }

    fn waiting(&mut self, ui: &mut Ui) {
        let is_question = ui.memory(|memory| memory.top_modal_layer().is_some());
        if self.waits == Waits::Install && is_question {
            self.waits = Waits::Question;
        }
        let text = match self.waits {
            Waits::No => return,
            Waits::Versions(_) => "Looking for versions...",
            Waits::Install => "Downloading and checking...",
            Waits::Question => {
                ui.weak("It is installed once you agree. If you chose Cancel, nothing changes.");
                return;
            }
        };
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(text);
        });
    }

    /// Takes the address of an installed package, and looks for its versions.
    pub fn other_version(&mut self, address: &str, requests: &mut Vec<Request>) {
        self.source = address.into();
        self.version.clear();
        self.versions.clear();
        self.reveals = true;
        self.find(address, requests);
    }

    pub fn is_finding(&self, address: &str) -> bool {
        matches!(&self.waits, Waits::Versions(other) if other == address)
    }

    pub fn found(&mut self, versions: &[String]) {
        self.waits = Waits::No;
        self.versions = versions.to_vec();
        if let Some(newest) = versions.first() {
            self.version.clone_from(newest);
        }
    }

    pub fn stop_installing(&mut self) {
        if matches!(self.waits, Waits::Install | Waits::Question) {
            self.waits = Waits::No;
        }
    }

    /// This one is installed. Another one that people write meanwhile stays.
    pub fn forget(&mut self, source: &str) {
        if self.source.trim() == source {
            *self = Self::default();
        }
    }
}
