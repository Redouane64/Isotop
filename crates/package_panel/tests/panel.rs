// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Uses the panel without a window, with answers that are only made up.

use commands::Error;
use editor_api::egui::{
    Context, Event, Id, Modal, Modifiers, PointerButton, Pos2, RawInput, Rect, ScrollArea, Shape,
    vec2,
};
use editor_api::{Open, Panels, Request};
use modules::{Module, Registry};
use package_panel::PackagePanelModule;
use serde_json::{Value, json};
use world::EntityTypes;

const ADDRESS: &str = "https://github.com/ada/city-props";
const HINT: &str = ADDRESS;
const WIDTHS: [f32; 3] = [230.0, 300.0, 900.0];

struct Window {
    context: Context,
    folder: &'static str,
    width: f32,
    /// Whether it asks the person something.
    has_dialog: bool,
    panels: Panels,
    requests: Vec<Request>,
    /// What people can see after the last frame, and where.
    texts: Vec<(String, Rect)>,
    time: f64,
}

impl Window {
    fn new(width: f32) -> Self {
        let mut registry = Registry::default();
        PackagePanelModule.register(&mut registry).unwrap();
        let mut window = Self {
            context: Context::default(),
            folder: "game",
            width,
            has_dialog: false,
            panels: registry.take().unwrap(),
            requests: Vec::new(),
            texts: Vec::new(),
            time: 0.0,
        };
        window.rest();
        window
    }

    /// Knows its packages already.
    fn with(width: f32, list: Value) -> Self {
        let mut window = Self::new(width);
        let request = window.asked("list-packages", json!({ "folder": "game" }));
        window.answer(&request, Ok(list));
        window
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.1;
        let size = vec2(self.width, 700.0);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(self.time),
            events,
            ..RawInput::default()
        };
        let types = EntityTypes::default();
        let open = Open {
            folder: self.folder,
            map_name: "",
            map: None,
            text: "",
            revision: "",
            entity_types: &types,
            groups: &[],
            library: &(),
            files: &(),
            shown_file: None,
            unsaved: &[],
            visible_marks: &(),
        };
        let (panels, requests) = (&mut self.panels, &mut self.requests);
        let has_dialog = self.has_dialog;
        let mut output = self.context.run_ui(input, |ui| {
            // As the window does.
            let list = ScrollArea::vertical().auto_shrink([false; 2]);
            list.show(ui, |ui| panels.0[0].draw(ui, &open, requests));
            if has_dialog {
                Modal::new(Id::unique("dialog")).show(ui.ctx(), |ui| ui.label("Run it?"));
            }
        });
        let texts = output.shapes.iter().filter_map(|shape| match &shape.shape {
            Shape::Text(text) => {
                let place = text.visual_bounding_rect().intersect(shape.clip_rect);
                let text = text.galley.text().to_owned();
                place.is_positive().then_some((text, place))
            }
            _ => None,
        });
        self.texts = texts.collect();
        output.textures_delta.clear();
    }

    /// Until nothing moves any more.
    fn rest(&mut self) {
        for _ in 0..5 {
            self.frame(Vec::new());
        }
    }

    fn click(&mut self, text: &str) {
        let found = self.texts.iter().find(|(other, _)| other == text);
        let (_, place) = found.unwrap_or_else(|| panic!("no {text:?} in {:?}", self.texts));
        let pos = place.center();
        // Not a double click with the one before.
        self.time += 1.0;
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.rest();
    }

    fn write(&mut self, field: &str, text: &str) {
        self.click(field);
        self.frame(vec![Event::Text(text.into())]);
        self.rest();
    }

    fn shows(&self, text: &str) -> bool {
        self.texts.iter().any(|(other, _)| other.contains(text))
    }

    /// The only thing that the panel has asked for since the last time.
    fn asked(&mut self, command: &str, input: Value) -> Request {
        let asked: Vec<_> = self.requests.iter().map(|one| &*one.command).collect();
        assert_eq!(asked, [command]);
        let request = self.requests.remove(0);
        assert_eq!(request.input, input);
        request
    }

    fn answer(&mut self, request: &Request, result: Result<Value, Error>) {
        self.panels.0[0].answer(request, result.as_ref());
        self.rest();
    }

    fn finds(&mut self, address: &str) -> Request {
        self.asked("find-package-versions", json!({ "package": address }))
    }
}

fn list() -> Value {
    json!({
        "packages": [
            {
                "name": "City props", "version": "1.1.0", "author": "Ada", "license": "CC0-1.0",
                "from": ADDRESS, "needs": [{ "name": "wood", "version": "2.0.1" }],
                "problem": null,
            },
            {
                "name": "wood", "version": "2.0.1", "author": null, "license": null,
                "from": null, "needs": [],
                "problem": {
                    "file": "packages/wood.package", "line": null,
                    "message": "is not the file that was installed", "fix": "install it again",
                },
            },
        ],
        "files": ["bark.package", "moss.package"],
    })
}

fn nothing() -> Value {
    json!({ "packages": [], "files": [] })
}

fn failed(message: &str, fix: &str) -> Error {
    Error::Failed {
        message: message.into(),
        file: None,
        line: None,
        fix: Some(fix.into()),
    }
}

#[test]
fn the_list_is_asked_for_once_for_each_project() {
    let mut window = Window::new(300.0);
    assert!(window.shows("Reading the packages..."));
    let request = window.asked("list-packages", json!({ "folder": "game" }));
    window.answer(&request, Err(failed("the disk is gone", "plug it in")));
    assert!(window.shows("the disk is gone") && window.shows("plug it in"));
    assert!(window.requests.is_empty(), "it asked again after an error");

    window.click("Refresh");
    let request = window.asked("list-packages", json!({ "folder": "game" }));
    window.answer(&request, Ok(nothing()));
    assert!(window.shows("no packages yet") && !window.shows("the disk is gone"));

    window.folder = "other";
    window.rest();
    window.asked("list-packages", json!({ "folder": "other" }));
    // This answer is about the project before.
    window.answer(&request, Ok(list()));
    assert!(!window.shows("City props"));
}

#[test]
fn every_package_says_what_it_is() {
    for width in WIDTHS {
        let window = Window::with(width, list());
        for text in [
            "City props",
            "1.1.0",
            "By Ada",
            "CC0-1.0",
            ADDRESS,
            "Needs wood 2.0.1",
            "From a file",
            "packages/wood.package: is not the file that was installed",
            "To fix it: install it again",
        ] {
            assert!(window.shows(text), "{width}: {text}: {:?}", window.texts);
        }
        for (text, place) in &window.texts {
            assert!(place.right() <= width, "{width}: {text} is cut off");
        }
    }
}

#[test]
fn a_package_comes_from_an_address() {
    for width in WIDTHS {
        let mut window = Window::with(width, nothing());
        window.click("Install");
        assert!(window.requests.is_empty(), "nothing is written yet");
        window.write(HINT, &format!(" {ADDRESS} "));
        window.click("Install");
        assert!(window.requests.is_empty(), "it has no version yet");

        window.click("Find versions");
        let request = window.finds(ADDRESS);
        assert!(window.shows("Looking for versions..."));
        window.click("Find versions");
        window.click("Install");
        assert!(window.requests.is_empty(), "it is looking already");
        window.answer(&request, Ok(json!({ "versions": ["1.2.0", "1.1.0"] })));
        assert!(!window.shows("Looking"));
        window.click("1.2.0");
        window.click("1.1.0");
        window.click("Install");
        let input = json!({ "folder": "game", "package": ADDRESS, "version": "1.1.0" });
        let request = window.asked("install-package", input);
        assert!(window.shows("Downloading"));

        let installed = json!({
            "name": "City props", "version": "1.1.0", "replaced": null,
            "also_installed": [{ "name": "wood", "version": "2.0.1" }],
        });
        window.answer(&request, Ok(installed));
        assert!(window.shows("Installed City props 1.1.0, and wood 2.0.1 which it needs."));
        assert!(!window.shows("Downloading"));
        window.asked("list-packages", json!({ "folder": "game" }));
    }
}

#[test]
fn versions_belong_to_the_address_that_is_written() {
    let mut window = Window::with(300.0, nothing());
    window.write(HINT, ADDRESS);
    window.click("Find versions");
    let old = window.finds(ADDRESS);
    window.write(ADDRESS, "2");
    let found = || Ok(json!({ "versions": ["1.2.0"] }));
    window.answer(&old, found());
    assert!(!window.shows("1.2.0"));

    window.click("Find versions");
    assert_eq!(window.requests.len(), 1);
    let request = window.requests.remove(0);
    window.answer(&request, Ok(json!({ "versions": [] })));
    assert!(window.shows("has no versions yet"));
    // Whoever knows the version needs no search.
    window.write("Version", "3.0.0");
    window.click("Install");
    assert_eq!(window.requests[0].input["version"], "3.0.0");
}

#[test]
fn a_file_is_chosen_from_the_list_and_needs_no_version() {
    let mut window = Window::with(300.0, list());
    window.click("Choose a file");
    window.click("moss.package");
    assert!(!window.shows("Find versions"));
    window.click("Install");
    let input = json!({ "folder": "game", "package": "moss.package" });
    let request = window.asked("install-package", input);
    let installed = json!({ "name": "moss", "version": "2.0.0", "replaced": "1.0.0" });
    window.answer(&request, Ok(installed));
    assert!(window.shows("Installed moss 2.0.0 in place of 1.0.0."));
}

#[test]
fn an_error_stays_until_the_next_attempt() {
    let mut window = Window::with(300.0, nothing());
    window.write(HINT, "moss.package");
    window.click("Install");
    let request = window.requests.remove(0);
    window.answer(&request, Err(failed("there is no such file", "look again")));
    window.asked("list-packages", json!({ "folder": "game" }));
    assert!(window.shows("there is no such file") && window.shows("To fix it: look again"));
    assert!(window.shows("moss.package"), "people can repair it");
    window.click("Install");
    assert!(!window.shows("there is no such file"));
}

#[test]
fn installing_goes_on_after_a_question_that_nobody_answers() {
    let mut window = Window::with(300.0, nothing());
    window.write(HINT, "moss.package");
    window.click("Install");
    window.requests.clear();
    window.has_dialog = true;
    window.rest();
    // People cancel it, and the panel gets no answer.
    window.has_dialog = false;
    window.rest();
    assert!(!window.shows("Downloading") && window.shows("If you chose Cancel"));
    window.click("Install");
    let input = json!({ "folder": "game", "package": "moss.package" });
    window.asked("install-package", input);
}

#[test]
fn another_version_of_a_package_is_looked_for() {
    let mut window = Window::with(300.0, list());
    window.click("Other version");
    let request = window.finds(ADDRESS);
    window.answer(&request, Ok(json!({ "versions": ["1.2.0", "1.1.0"] })));
    window.click("Install");
    let input = json!({ "folder": "game", "package": ADDRESS, "version": "1.2.0" });
    window.asked("install-package", input);
}

#[test]
fn a_package_is_removed() {
    let mut window = Window::with(300.0, list());
    window.click("Remove");
    let input = json!({ "folder": "game", "package": "City props" });
    let request = window.asked("remove-package", input);
    window.answer(&request, Ok(json!({ "used_by": [] })));
    assert!(window.shows("Removed City props."));
    window.asked("list-packages", json!({ "folder": "game" }));
}

#[test]
fn an_answer_that_makes_no_sense_is_an_error() {
    let window = Window::with(300.0, json!({ "packages": 3 }));
    assert!(window.shows("The answer can't be read"));
}
