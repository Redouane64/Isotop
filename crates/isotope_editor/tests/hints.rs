// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The window explains itself: every control has a tooltip, and the bottom of the window
//! says what to do with the tool that is chosen.

mod editor;

use editor::*;
use editor_api::{MenuEntries, Open, Tools};
use platform_api::Event;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use syn::visit::{self, Visit};
use world::EntityTypes;

/// The function that draws it and how, and why it has no tooltip there.
const WITHOUT: &[(&str, &str, &str)] = &[
    (
        "menu",
        "button",
        "the title of a menu, which opens and says the rest",
    ),
    (
        "menu_bar",
        "ui",
        "holds the menus, and is no control itself",
    ),
    (
        "cell",
        "allocate_exact_size",
        "gets its tooltip in `pick_material`",
    ),
    ("show", "interact", "a whole 2D view"),
    (
        "ui",
        "interact",
        "a button of the tool bar, which gets the hint of its `Act`",
    ),
    ("button", "add", "only the text of a control that has one"),
    ("views", "interact", "the whole 3D view"),
    (
        "text",
        "add",
        "a large field, whose text a tooltip would hide",
    ),
];

/// Methods of `egui::Ui` that put a control on the screen.
const CONTROLS: &[&str] = &[
    "add",
    "add_enabled",
    "add_sized",
    "put",
    "button",
    "small_button",
    "menu_button",
    "collapsing",
    "checkbox",
    "radio",
    "radio_value",
    "selectable_label",
    "selectable_value",
    "toggle_value",
    "link",
    "hyperlink",
    "hyperlink_to",
    "drag_angle",
    "text_edit_singleline",
    "text_edit_multiline",
    "color_edit_button_srgb",
    "color_edit_button_srgba",
    "color_edit_button_rgb",
];

/// Those that do so only if they react to the mouse.
const PLACES: &[&str] = &["interact", "allocate_exact_size", "allocate_response"];

/// Finds controls without a tooltip. `ui.button("Copy").on_hover_text(...)` has one, and so
/// has `let copy = ui.button("Copy")` if `copy.on_hover_text(...)` follows.
#[derive(Default)]
struct Finder {
    function: String,
    /// The function, the method, and whether it has a tooltip.
    found: Vec<(String, String, bool)>,
    /// Which of `found` each call is.
    calls: HashMap<*const syn::ExprMethodCall, usize>,
    /// Which of `found` a name stands for.
    names: HashMap<String, usize>,
    /// How many controls can be gray, and how many explanations of that there are.
    grays: usize,
    reasons: usize,
}

/// What a method is called on, below other methods, fields and the like.
fn inner(expr: &syn::Expr) -> Option<&syn::Expr> {
    Some(match expr {
        syn::Expr::MethodCall(call) => &call.receiver,
        syn::Expr::Field(field) => &field.base,
        syn::Expr::Paren(paren) => &paren.expr,
        syn::Expr::Reference(reference) => &reference.expr,
        _ => return None,
    })
}

fn is_named(expr: &syn::Expr, names: &[&str]) -> bool {
    let syn::Expr::Path(path) = expr else {
        return false;
    };
    let segments = path.path.segments.iter();
    segments
        .rev()
        .take(2)
        .any(|part| names.iter().any(|name| part.ident == name))
}

/// Only there to be seen.
fn is_label(expr: &syn::Expr) -> bool {
    match expr {
        syn::Expr::Call(call) => is_named(&call.func, &["Label", "Separator"]),
        _ => inner(expr).is_some_and(is_label),
    }
}

fn is_ui(expr: &syn::Expr) -> bool {
    is_named(expr, &["ui"])
}

fn is_control(call: &syn::ExprMethodCall) -> bool {
    let is_one_of = |names: &[&str]| names.iter().any(|name| call.method == name);
    let mouse = ["click", "drag", "click_and_drag"];
    let is_mouse = |argument: &syn::Expr| match argument {
        syn::Expr::Call(call) => is_named(&call.func, &mouse),
        _ => false,
    };
    // Menus are drawn the other way around.
    let is_menu = call.method == "ui" && call.args.first().is_some_and(is_ui);
    is_menu
        || is_ui(&call.receiver) && is_one_of(CONTROLS) && !call.args.iter().any(is_label)
        || is_one_of(PLACES) && call.args.iter().any(is_mouse)
}

impl Finder {
    /// The control that a chain of calls ends in, or a name stands for.
    fn control(&self, expr: &syn::Expr) -> Option<usize> {
        match expr {
            syn::Expr::Path(path) => {
                let name = path.path.get_ident()?.to_string();
                self.names.get(&name).copied()
            }
            syn::Expr::MethodCall(call) if is_control(call) => {
                self.calls.get(&std::ptr::from_ref(call)).copied()
            }
            _ => self.control(inner(expr)?),
        }
    }
}

impl<'a> Visit<'a> for Finder {
    fn visit_signature(&mut self, signature: &'a syn::Signature) {
        self.function = signature.ident.to_string();
        self.names.clear();
    }

    fn visit_item_mod(&mut self, module: &'a syn::ItemMod) {
        if module.ident != "tests" {
            visit::visit_item_mod(self, module);
        }
    }

    fn visit_local(&mut self, local: &'a syn::Local) {
        visit::visit_local(self, local);
        let control = local
            .init
            .as_ref()
            .and_then(|init| self.control(&init.expr));
        // Such as `(button, _)`.
        let names: Vec<_> = match &local.pat {
            syn::Pat::Tuple(all) => all.elems.iter().collect(),
            name => vec![name],
        };
        for name in names {
            let syn::Pat::Ident(name) = name else {
                continue;
            };
            let name = name.ident.to_string();
            match control {
                Some(control) => self.names.insert(name, control),
                None => self.names.remove(&name),
            };
        }
    }

    fn visit_expr_method_call(&mut self, call: &'a syn::ExprMethodCall) {
        // In the order in which they run.
        self.visit_expr(&call.receiver);
        call.args
            .iter()
            .for_each(|argument| self.visit_expr(argument));
        let method = call.method.to_string();
        if is_control(call) {
            self.calls.insert(call, self.found.len());
            self.found
                .push((self.function.clone(), method.clone(), false));
        }
        let is_hint = method.starts_with("on_hover_text") || method.starts_with("on_hover_ui");
        if is_hint && let Some(control) = self.control(&call.receiver) {
            self.found[control].2 = true;
        }
        self.grays += usize::from(method.starts_with("add_enabled"));
        self.reasons += usize::from(method.starts_with("on_disabled_hover_text"));
    }
}

/// The controls without a tooltip, and how many can be gray without saying why.
fn unexplained(source: &str) -> (Vec<(String, String)>, usize) {
    let mut finder = Finder::default();
    finder.visit_file(&syn::parse_file(source).unwrap());
    let found = finder.found.into_iter().filter(|(.., has_hint)| !has_hint);
    let found = found.map(|(function, method, _)| (function, method));
    (found.collect(), finder.grays.saturating_sub(finder.reasons))
}

fn sources(folder: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, files);
        } else if path.extension().is_some_and(|end| end == "rs") {
            files.push(path);
        }
    }
}

#[test]
fn every_control_has_a_tooltip() {
    let own = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = vec![own.join("src/window.rs")];
    sources(&own.join("src/window"), &mut files);
    // Whatever has panels or tools.
    for entry in fs::read_dir(own.join("..")).unwrap() {
        let folder = entry.unwrap().path();
        let settings = fs::read_to_string(folder.join("Cargo.toml")).unwrap_or_default();
        let name = folder.file_name().unwrap();
        if settings.contains("editor_api") && name != "isotope_editor" && name != "fuzz" {
            sources(&folder.join("src"), &mut files);
        }
    }
    assert!(
        files
            .iter()
            .any(|file| file.ends_with("shape_tools/src/boxes.rs"))
    );
    let mut left: Vec<_> = WITHOUT
        .iter()
        .map(|(function, method, _)| (*function, *method))
        .collect();
    let mut wrong = Vec::new();
    for file in files {
        let (found, grays) = unexplained(&fs::read_to_string(&file).unwrap());
        let file = file.display();
        for (function, method) in found {
            let known = left.iter().position(|known| *known == (&function, &method));
            match known {
                Some(known) => drop(left.remove(known)),
                None => wrong.push(format!(
                    "{file}, {function}: {method} without on_hover_text"
                )),
            }
        }
        if grays > 0 {
            wrong.push(format!(
                "{file}: something gray without on_disabled_hover_text"
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(left.is_empty(), "no longer there: {left:?}");
}

#[test]
fn a_control_without_a_tooltip_is_found() {
    let source = r#"
        fn chained(ui: &mut Ui) {
            if ui.button("A").on_hover_text("a").clicked() {}
            ui.add(Label::new("only text").truncate());
        }
        fn named(ui: &mut Ui) {
            let one = ui.button("A");
            let one = ui.checkbox(&mut on, "B");
            one.on_hover_text("b");
        }
        fn inside(ui: &mut Ui) {
            let menu = ui.menu_button("Menu", |ui| ui.radio(true, "C").clicked());
            menu.response.on_hover_text("menu");
            let (button, _) = MenuButton::new("D").ui(ui, |ui| {});
            button.on_hover_ui(|ui| {});
        }
        fn gray(ui: &mut Ui) { ui.add_enabled(false, Button::new("E")).on_hover_text("e"); }
        fn place(ui: &mut Ui) {
            ui.allocate_exact_size(size, Sense::hover());
            let (place, a) = ui.allocate_exact_size(size, Sense::click());
            let (place, b) = ui.allocate_exact_size(size, Sense::click());
            a.on_hover_text("a");
        }
        mod tests { fn test(ui: &mut Ui) { ui.button("Test"); } }"#;
    let expected = [
        ("named", "button"),
        ("inside", "radio"),
        ("place", "allocate_exact_size"),
    ];
    let expected = expected.map(|(function, method)| (function.into(), method.into()));
    assert_eq!(unexplained(source), (expected.to_vec(), 1));
}

#[test]
fn whatever_modules_add_explains_itself() {
    let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
    let (tools, entries): (Tools, MenuEntries) = (
        registry.take().unwrap(),
        registry.take().unwrap_or_default(),
    );
    let open = Open {
        folder: "",
        map_name: "",
        map: None,
        text: "",
        revision: "",
        entity_types: &EntityTypes::default(),
        groups: &[],
        library: &(),
        files: &(),
        visible_marks: &(),
    };
    assert_eq!(tools.0.len(), 6);
    for tool in &tools.0 {
        assert!(tool.hint().len() > 20, "{} needs a hint", tool.name());
        assert!(
            tool.next_step(&open).len() > 20,
            "{} needs a next step",
            tool.name()
        );
    }
    for entry in &entries.0 {
        assert!(!entry.hint.is_empty(), "{} needs a hint", entry.name);
    }
}

const FLY: &str = "Hold the right mouse button to look around, and fly with W A S D, E up, Q down. \
                   Shift is faster.";
const BOX: &str = "Drag from one corner to the other. In the 3D view, start on a surface.";
/// In the 3D view.
const FLOOR: [f32; 2] = [700.0, 560.0];
const SKY: [f32; 2] = [1200.0, TOP + 36.0];

/// Runs the events, and checks that the bottom of the window shows each text before that
/// frame. Whatever it says, the state beside it must not move.
fn says(test: &str, events: Vec<(u32, Event)>, texts: &[(u32, &str)]) {
    let mut project = Project::new(test);
    let end = texts.iter().map(|(frame, _)| frame + 1).max().unwrap();
    let mut places = Vec::new();
    project.open(end, events, |_, frame, editor| {
        for (_, text) in texts.iter().filter(|(at, _)| *at == frame) {
            editor.place_of(text).unwrap();
            places.push(editor.place_of("Ready").unwrap());
            if let Ok(folder) = std::env::var("PICTURES") {
                save(&picture(editor), &format!("{folder}/{test}-{frame}.png"));
            }
        }
    });
    assert_eq!(places.len(), texts.len());
    assert!(places.iter().all(|place| *place == places[0]), "{places:?}");
}

#[test]
fn choosing_a_tool_shows_what_to_do() {
    let mut events = Vec::new();
    for (i, tool) in ["Box", "Select", "Cut", "Corners", "Paint", "Place"]
        .into_iter()
        .enumerate()
    {
        events.extend(left(10 * i as u32 + 10, on(tool)));
    }
    events.extend(left(70, on("Place")));
    let select = "Click a shape or a mark to select it. Shift and a click selects several.";
    let cut = "Click a shape to select it. Then drag a line across it in a 2D view.";
    let corners = "Click a shape to select it. Then drag one of its corners or edges.";
    let paint = "Click a side to paint it with concrete. Shift and a click takes over another.";
    let place = "Click on a surface to place this: light. In a 2D view, click anywhere.";
    let texts = [
        (9, FLY),
        (19, BOX),
        (29, select),
        (39, cut),
        (49, corners),
        (59, paint),
        (69, place),
        (79, FLY),
    ];
    says("steps", events, &texts);
}

#[test]
fn a_click_with_box_says_that_it_needs_two_corners() {
    let mut events = left(10, on("Box"));
    events.extend(left(20, FLOOR));
    // Longer than a click, but only to one side.
    let mut long = drag(30, FLOOR, [560.0, 560.0]);
    let release = long.pop().unwrap().1;
    events.extend(long);
    events.push((40, release));
    // Then a real box, out of the door.
    let mut real = drag(50, [600.0, 520.0], [800.0, 600.0]);
    let release = real.pop().unwrap().1;
    events.extend(real);
    events.push((60, release));
    let click = "A box needs two corners: hold the left mouse button and drag.";
    let thin = "Thinner than the grid of 0.5 m. Drag further in both directions, or choose a \
                smaller grid.";
    let texts = [
        (19, BOX),
        (29, click),
        (39, "Drag to the opposite corner."),
        (49, thin),
        (59, "1.5 x 1 x 0.5 m. Let go to make the box."),
        (70, BOX),
    ];
    says("box", events, &texts);
}

#[test]
fn a_click_that_does_nothing_says_why() {
    let mut events = left(10, on("Select"));
    events.extend(left(20, SKY));
    events.extend(left(30, on("Cut")));
    events.extend(left(40, FLOOR));
    // Across the floor, but not in a 2D view.
    events.extend(drag(50, FLOOR, [900.0, 560.0]));
    events.extend(left(60, on("Paint")));
    events.extend(left(70, SKY));
    events.extend(left(80, on("Place")));
    events.extend(left(90, SKY));
    let texts = [
        (
            29,
            "Nothing is there that can be selected. Click a shape or a mark.",
        ),
        (
            49,
            "Drag a line across the shape in a 2D view, straight or slanted. View, 2D views shows \
             them.",
        ),
        (59, "A line has no depth here. Drag it in a 2D view."),
        (79, "Nothing is there. Click a shape."),
        (
            99,
            "No surface is under the pointer. Click on one to place this: light.",
        ),
    ];
    says("nothing", events, &texts);
}
