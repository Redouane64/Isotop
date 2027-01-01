// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Whatever a button of the window does, an agent must be able to do with a
//! command. Each button is listed here with its command, or with the reason why
//! it needs none.
//!
//! This works on the text of the source, so it misses a button that is drawn in
//! an unusual way. What modules add is not listed: it can only ask for
//! commands.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use syn::visit::{self, Visit};

enum Does {
    Command(&'static str),
    /// Changes nothing but this window, and why that is so.
    Look(&'static str),
}
use Does::{Command, Look};

/// The function that draws it, and its text. If the text is not written there,
/// the way it is drawn.
const BUTTONS: &[(&str, &str, Does)] = &[
    ("ask", "Button", Look("draws the next two")),
    (
        "ask",
        "Refuse",
        Look("answers an agent, which must never do that itself"),
    ),
    ("ask", "Allow", Look("the same")),
    (
        "icon_button",
        "Button",
        Look("chooses how the list is sorted, or moves the camera"),
    ),
    ("controls", "TextEdit", Look("searches the list")),
    ("row", "interact", Look("opens or closes a row")),
    // Selecting something changes only this window.
    ("row", "interact", Command("edit-map")),
    ("menu", "button", Look("opens a menu of the bar")),
    (
        "submenu",
        "SubMenuButton",
        Look("opens a menu inside of one"),
    ),
    ("menu", "Invisible things", Look("opens the menu")),
    ("menu", "Checkbox", Look("draws one of `ACTS`, Show marks")),
    ("menu", "checkbox", Look("shows or hides one kind of marks")),
    ("entry", "Checkbox", Look("draws one of `ACTS`")),
    ("entry", "Button", Look("the same")),
    ("entry", "Button", Look("the same, with its shortcut")),
    ("menu_bar", "Button", Look("draws one of `ACTS`, Play here")),
    ("panels", "checkbox", Look("shows or hides a panel")),
    (
        "tab",
        "interact",
        Look("closes a file, which stays as it is"),
    ),
    ("list", "Button", Look("opens the list of open files")),
    ("list", "selectable_label", Look("shows another open file")),
    (
        "buttons",
        "Button",
        Look(
            "lets the person confirm a command, which agents must never do, save a file, or run \
             show-crash-reports",
        ),
    ),
    ("buttons", "Button", Look("the same, with a color")),
    (
        "problems",
        "Button",
        Look("selects the entity; compile-map lists the problems too"),
    ),
    (
        "state",
        "selectable_label",
        Look("moves the camera to a warning; compile-map lists them too"),
    ),
    (
        "state",
        "Stop",
        Look("stops this window's own work on the light"),
    ),
    (
        "state",
        "Stop",
        Look("stops a command of this window; agents end the program that runs theirs"),
    ),
    ("show", "Import", Command("import-models")),
    ("line", "Hide", Look("hides a line about a model")),
    ("show", "selectable_value", Look("chooses the players")),
    ("show", "selectable_value", Look("chooses the delay")),
    ("show", "selectable_value", Look("chooses the lost packets")),
    (
        "choice",
        "selectable_label",
        Look("shows another project or map; every command takes any"),
    ),
    ("new_project", "TextEdit", Look("holds the new folder")),
    ("new_project", "TextEdit", Look("holds the author")),
    ("new_project", "Create", Command("create-project")),
    ("unknown", "Remove", Command("edit-map")),
    (
        "open_script",
        "Button",
        Look("shows the file; list-entity-types says which it is, and read-file reads it"),
    ),
    ("world_light", "Remove", Command("edit-map")),
    (
        "owner",
        "small_button",
        Look("selects the entity of a shape"),
    ),
    // The table of Properties, which is in `editor_api`.
    (
        "header",
        "interact",
        Look("opens or closes a group of rows"),
    ),
    ("header", "interact", Look("the same")),
    ("name", "sense", Command("edit-map")),
    ("back", "Button", Command("edit-map")),
    ("back", "sense", Look("part of the button before")),
    ("begin", "Button", Command("edit-map")),
    ("tick", "Checkbox", Command("edit-map")),
    ("vector", "color_edit_button_srgb", Command("edit-map")),
    ("vector", "sense", Command("edit-map")),
    ("field", "TextEdit", Command("edit-map")),
    ("select_all", "TextEdit", Look("marks the text of a field")),
    ("choice", "selectable_label", Command("edit-map")),
    ("list", "list", Look("opens a list")),
    ("links", "checkbox", Command("edit-map")),
    ("reference", "None", Command("edit-map")),
    ("reference", "selectable_label", Command("edit-map")),
    ("search", "TextEdit", Look("searches a list of names")),
    ("show", "interact", Look("moves a 2D view, or selects")),
    ("large", "RibbonButton", Look("chooses a tool")),
    ("more", "More", Look("opens a list of more tools")),
    (
        "slim",
        "Button",
        Look("draws one of `ACTS` beside the menus"),
    ),
    ("slim", "Button", Look("the same, without its text")),
    (
        "ride_slider",
        "Slider",
        Look("shows where something can go, and `compile-map` says what is in its way"),
    ),
    (
        "views",
        "interact",
        Look("passes the mouse on to a tool, which can only ask for commands"),
    ),
];

/// What the bars offer, in menus and on buttons, by the name that `Act` has.
const ACTS: &[(&str, Does)] = &[
    ("Undo", Command("undo-map")),
    ("Redo", Command("redo-map")),
    ("Look at the change", Look("moves the camera")),
    ("Play here", Command("run-game")),
    (
        "Let agents connect",
        Look("lets agents connect, who have no commands before that"),
    ),
    (
        "Let agents select and move the view",
        Look("limits agents, which must never do that itself"),
    ),
    (
        "Connect Claude Code",
        Look("runs connect-claude-code, which only people need: an agent is connected already"),
    ),
    (
        "Copy settings for other agents",
        Look("copies what show-agent-setup says to people, for the same reason"),
    ),
    (
        "Show marks",
        Look("shows or hides all marks, which no picture of a command has"),
    ),
    ("Show crash reports", Command("show-crash-reports")),
    ("2D views", Look("shows or hides them")),
    ("Reset layout", Look("moves the panels back")),
    (
        "Act",
        Look("runs whatever command a module asks for in its menu entry"),
    ),
];

/// Functions and types of egui that react to a click or change a value.
const WAYS: &[&str] = &[
    "button",
    "small_button",
    "menu_button",
    "SubMenuButton",
    "MenuButton",
    "SubMenuButton",
    "checkbox",
    "radio",
    "radio_value",
    "selectable_label",
    "selectable_value",
    "toggle_value",
    "link",
    "interact",
    "sense",
    "text_edit_singleline",
    "text_edit_multiline",
    "drag_angle",
    "color_edit_button_srgb",
    "Button",
    "RibbonButton",
    "Checkbox",
    "RadioButton",
    "Link",
    "DragValue",
    "Slider",
    "TextEdit",
    "ComboBox",
];

#[derive(Default)]
struct Finder {
    /// What makes a button.
    ways: &'static [&'static str],
    function: String,
    found: Vec<(String, String)>,
}

impl Finder {
    fn check<'a>(&mut self, way: &syn::Ident, mut arguments: impl Iterator<Item = &'a syn::Expr>) {
        if !self.ways.iter().any(|known| way == known) {
            return;
        }
        let text = arguments.find_map(|argument| match argument {
            syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(text),
                ..
            }) => Some(text.value()),
            _ => None,
        });
        let text = text.unwrap_or_else(|| way.to_string());
        self.found.push((self.function.clone(), text));
    }
}

impl<'a> Visit<'a> for Finder {
    fn visit_signature(&mut self, signature: &'a syn::Signature) {
        self.function = signature.ident.to_string();
    }

    fn visit_item_mod(&mut self, module: &'a syn::ItemMod) {
        if module.ident != "tests" {
            visit::visit_item_mod(self, module);
        }
    }

    fn visit_expr_method_call(&mut self, call: &'a syn::ExprMethodCall) {
        self.check(&call.method, call.args.iter());
        visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_call(&mut self, call: &'a syn::ExprCall) {
        if let syn::Expr::Path(function) = &*call.func {
            // `button(...)`, or the type in `Button::new(...)`.
            for part in function.path.segments.iter().rev().take(2) {
                self.check(&part.ident, call.args.iter());
            }
        }
        visit::visit_expr_call(self, call);
    }
}

fn find(source: &str, ways: &'static [&'static str]) -> Vec<(String, String)> {
    let mut finder = Finder {
        ways,
        ..Finder::default()
    };
    finder.visit_file(&syn::parse_file(source).unwrap());
    finder.found
}

#[test]
fn every_button_has_a_command_or_needs_none() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let table = "../editor_api/src/fields/controls.rs";
    let table = Path::new(env!("CARGO_MANIFEST_DIR")).join(table);
    let mut files = vec![source.join("window.rs"), table];
    let folder = fs::read_dir(source.join("window")).unwrap();
    let parts = folder.map(|entry| entry.unwrap().path());
    for part in parts {
        match part.is_dir() {
            true => files.extend(
                fs::read_dir(part)
                    .unwrap()
                    .map(|entry| entry.unwrap().path()),
            ),
            false => files.push(part),
        }
    }
    let read = |file| find(&fs::read_to_string(file).unwrap(), WAYS);
    let mut found: Vec<_> = files.into_iter().flat_map(read).collect();
    found.sort();
    let listed = BUTTONS.iter();
    let mut listed: Vec<_> = listed
        .map(|(function, text, _)| (String::from(*function), String::from(*text)))
        .collect();
    listed.sort();
    assert_eq!(
        found, listed,
        "the buttons in the source, and those in `BUTTONS`, which names their commands"
    );

    let acts = ["window/acts.rs", "window/menus.rs"].map(|file| source.join(file));
    let acts = acts.map(|file| find(&fs::read_to_string(file).unwrap(), &["Act"]));
    let mut acts: Vec<_> = acts.concat().into_iter().map(|(_, name)| name).collect();
    let mut listed: Vec<_> = ACTS.iter().map(|(name, _)| name.to_string()).collect();
    acts.sort();
    listed.sort();
    assert_eq!(acts, listed, "what is offered, and what is in `ACTS`");

    let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
    let commands = isotope_editor::commands(&mut registry).unwrap();
    let commands: BTreeSet<_> = commands.list().map(|info| info.name.to_string()).collect();
    let buttons = BUTTONS.iter().map(|(_, text, does)| (text, does));
    for (text, does) in buttons.chain(ACTS.iter().map(|(name, does)| (name, does))) {
        match does {
            Command(name) => assert!(commands.contains(*name), "{text}: no command {name}"),
            Look(why) => assert!(!why.is_empty(), "{text}"),
        }
    }
}

#[test]
fn buttons_are_recognised() {
    let source = r#"
        fn a(ui: &mut Ui) { if ui.button("Delete").clicked() { delete(); } ui.label("no"); }
        impl B { fn b(&self, ui: &mut Ui) {
            ui.menu_button("More", |ui| ui.checkbox(&mut on, name));
            ui.add(egui::Button::new("Save").small());
        } }
        mod tests { fn c(ui: &mut Ui) { ui.button("Test"); } }"#;
    let expected = [
        ("a", "Delete"),
        ("b", "More"),
        ("b", "checkbox"),
        ("b", "Save"),
    ];
    let expected = expected.map(|(function, text)| (function.into(), text.into()));
    assert_eq!(find(source, WAYS), expected);
}
