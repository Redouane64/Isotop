// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a module needs to add panels, menu entries and tools to the window of the
//! editor.
//!
//! ```
//! use editor_api::{Open, Panel, Panels, Request, egui};
//! use serde_json::json;
//!
//! struct Lamps;
//! impl Panel for Lamps {
//!     fn name(&self) -> &str {
//!         "Lamps"
//!     }
//!     fn draw(&mut self, ui: &mut egui::Ui, open: &Open, requests: &mut Vec<Request>) {
//!         if let Some(map) = open.map {
//!             ui.label(format!("{} lamps", map.lights.len()));
//!         }
//!         if ui.button("Show their lines").clicked() {
//!             requests.push(Request {
//!                 command: "read-map".into(),
//!                 input: json!({
//!                     "folder": open.folder, "map": open.map_name, "contains": "light",
//!                 }),
//!             });
//!         }
//!     }
//! }
//!
//! // In `Module::register`, on `registry.slot::<Panels>()`.
//! let mut panels = Panels::default();
//! panels.0.push(Box::new(Lamps));
//! ```

mod choose;
pub mod fields;
mod files;
mod gizmo;
mod handle;
mod icon_of;
mod library;
mod map_scripts;
mod marks;
mod names;
mod ribbon;

pub use choose::{
    PictureGrid, UNUSED, choose_material, choose_model, draw_picture, origin, search_field,
};
pub use files::{FilePicture, FileText, Files, PictureOf, TextFile};
pub use gizmo::{Eye, Form, Gizmo, GizmoKind, Motion, Part, Piece, towards_viewer};
pub use handle::{Handle, Home};
pub use icon_of::{icon_of, makes_sound};
pub use library::{
    Asset, AssetKind, ChosenModel, ChosenTexture, Details, Dragged, Library, MapMaterial, MapModel,
    MissingAsset, ModelDetails, ModelLimits, ModelParts, ModelView, PlayingSound, SoundDetails,
    Weight,
};
pub use map_scripts::{MapScript, map_scripts};
pub use marks::{Kind, Mark, Thing, VisibleMarks, box_edges, marks, path_lines, place};
pub use names::new_name;
pub use ribbon::{Ribbon, RibbonButton, drop_down, rows, title_width};

use commands::Error;
use glam::Vec3;
use map_api::Map;
use serde_json::Value;
use world::EntityTypes;

pub use egui;
pub use platform_api::Key;
pub use ui_egui::Icon;

/// Part of the window. It changes nothing by itself: it asks for commands, so
/// that agents can do the same.
pub trait Panel {
    /// What people open it by, and the text of its tab. The window asks only once.
    fn name(&self) -> &str;

    /// Runs for every frame while the panel can be seen. The commands run after the
    /// frame, in order, and the window shows their results and errors.
    fn draw(&mut self, ui: &mut egui::Ui, open: &Open, requests: &mut Vec<Request>);

    /// Runs after each command that the panel asked for, before the next frame, with what the
    /// command answered. One that can take minutes, such as `install-package`, answers many
    /// frames later, when another project can be open. If the person does not confirm such a
    /// command, its answer is `Error::NeedsConfirmation`.
    fn answer(&mut self, _request: &Request, _result: Result<&Value, &Error>) {}

    /// The text of the project that someone clicked in the last `draw`, such as
    /// `menus/main.toml`, or one that the panel has just made. The window then opens it in a
    /// tab beside the 3D view.
    fn take_file(&mut self) -> Option<String> {
        None
    }

    /// The entity that someone clicked in the last `draw`, as an index into `Map::entities`.
    /// The window then selects it.
    fn take_entity(&mut self) -> Option<usize> {
        None
    }
}

/// Every panel that modules add, in the order of their registration.
#[derive(Default)]
pub struct Panels(pub Vec<Box<dyn Panel>>);

/// Shows texts of the project, such as scripts, and lets people change them. The window gives
/// each open file a tab beside the 3D view, and asks before something unsaved gets lost. Like
/// a panel, it changes files only by asking for commands.
pub trait FileEditor {
    /// Whether it can show this file. The first one that can gets it.
    fn can_show(&self, _file: &str) -> bool {
        true
    }

    /// Draws one file, in every frame while its tab is in front. What people wrote into
    /// others stays.
    fn draw(&mut self, ui: &mut egui::Ui, file: &str, open: &Open, requests: &mut Vec<Request>);

    /// Runs after each command that it asked for, as for a panel.
    fn answer(&mut self, _request: &Request, _result: Result<&Value, &Error>) {}

    /// The files with something that is not saved, sorted.
    fn unsaved(&self) -> Vec<String>;

    /// The command that saves what people wrote into this file, if something is not saved.
    fn save(&mut self, file: &str, open: &Open) -> Option<Request>;

    /// Forgets what is not saved of this file, because its tab is closed.
    fn forget(&mut self, file: &str);

    /// The file has a new name now. What is not saved goes with it.
    fn rename(&mut self, file: &str, to: &str);

    /// The entity that someone clicked in the last `draw`, as an index into `Map::entities`.
    /// The window then selects it, and shows it in the 3D view.
    fn take_entity(&mut self) -> Option<usize> {
        None
    }
}

/// What modules add to show files, in the order of their registration.
#[derive(Default)]
pub struct FileEditors(pub Vec<Box<dyn FileEditor>>);

/// A line in one of the menus at the top, which asks for a command.
pub struct MenuEntry {
    /// The title of the menu: File, Edit, View, Play, Agents, Help, or a new one. Those that
    /// fit nowhere go into Modules.
    pub menu: String,
    pub name: String,
    /// What it does, for people who point at it.
    pub hint: String,
    /// Runs when someone clicks it. The command then runs like that of a panel.
    pub request: Box<dyn Fn(&Open) -> Request>,
}

/// Every menu entry that modules add, in the order of their registration.
#[derive(Default)]
pub struct MenuEntries(pub Vec<MenuEntry>);

/// Gets the left mouse button in the views of the map while it is chosen in the
/// ribbon. Like a panel, it asks for commands to change something. What it
/// remembers stays when another tool or map is opened.
pub trait Tool {
    /// The text of its button.
    fn name(&self) -> &str;

    /// The tooltip of its button: what it does, and how to use it with the mouse.
    fn hint(&self) -> &str;

    /// What people can do now, in a sentence or two. The bottom of the window shows it
    /// while the tool is chosen, so change it with what they are doing. If a click does
    /// nothing, say here why and what to do instead, until the next click.
    fn next_step(&self, open: &Open) -> String;

    /// Above that text.
    fn icon(&self) -> Icon {
        Icon::default()
    }

    /// The title of the group of buttons that it belongs to: one that is already there,
    /// such as Shapes, or a new one.
    fn group(&self) -> &str {
        "Modules"
    }

    /// Runs for everything that the mouse does in a view, once there is a map. The
    /// commands run after the frame, in order.
    fn mouse(&mut self, mouse: &Mouse, open: &Open, requests: &mut Vec<Request>);

    /// Adds lines that every view shows in front of the map. Runs for every frame
    /// while the tool is chosen, after `mouse`.
    fn draw(&self, open: &Open, lines: &mut Vec<Line>);

    /// Adds places that people can drag, which every view shows in front of those lines,
    /// always equally large. It runs after `draw`.
    fn handles(&self, _open: &Open, _handles: &mut Vec<Handle>) {}

    /// Handles to move, rotate or scale what is selected, with the part that someone holds.
    /// Every view shows them in front of everything else, equally large, with what is under
    /// the pointer in yellow. In `mouse`, ask `Gizmo::pick` for a press before anything else,
    /// and `Gizmo::motion` for what a drag means.
    fn gizmo(&self, _open: &Open) -> Option<(Gizmo, Option<Part>)> {
        None
    }

    /// A few words beside a place in the map, such as how far something has moved. Every
    /// view shows them, and never under the gizmo.
    fn label(&self, _open: &Open) -> Option<(Vec3, String)> {
        None
    }

    /// Adds what people can choose for the tool to the ribbon, beside the tools: groups of
    /// controls, each with a title that says what they are for. Long lists go into a
    /// [`drop_down`]. Runs for every frame while the tool is chosen, also before there is a
    /// map. The commands run after the frame, in order.
    fn options(&mut self, _ribbon: &mut Ribbon, _open: &Open, _requests: &mut Vec<Request>) {}

    /// Whether it can put this into the map, which people drag from a panel over a view. The
    /// first tool that can gets the mouse and draws until they let go: `mouse` gets moves,
    /// and then a press and a release where they let go. Afterwards, the tool that people
    /// chose goes on.
    fn takes(&mut self, _dragged: &Dragged, _open: &Open) -> bool {
        false
    }

    /// Runs when someone presses the Delete key while the tool is chosen, unless they
    /// are writing somewhere.
    fn delete(&mut self, _open: &Open, _requests: &mut Vec<Request>) {}

    /// Runs when someone presses a key while the tool is chosen, unless they are writing,
    /// a menu is open or the camera flies. Returns whether the tool used it: then it does
    /// nothing else. The keys of the window, such as F and F5, never get here.
    fn key(&mut self, _key: Key, _open: &Open, _requests: &mut Vec<Request>) -> bool {
        false
    }

    /// The line of the map with what is selected. After a click, the window shows the
    /// properties of an entity or a light there. While it does, it also follows if the
    /// shape there gets to another entity.
    fn selected(&self, _open: &Open) -> Option<usize> {
        None
    }

    /// The point of the selected path that people chose, from 0. Properties then shows its
    /// place and radius.
    fn chosen_point(&self, _open: &Open) -> Option<usize> {
        None
    }

    /// The lines of everything that is selected. The last one was selected last.
    fn selection(&self, open: &Open) -> Vec<usize> {
        self.selected(open).into_iter().collect()
    }

    /// Selects these lines instead, because people chose them in a panel. A tool that
    /// selects nothing ignores it.
    fn select(&mut self, _lines: &[usize], _open: &Open) {}

    /// While someone drags a light: its line of the map, and what that would say if they
    /// let go now. The window shows this light already.
    fn dragged_light(&self, _open: &Open) -> Option<(usize, String)> {
        None
    }
}

/// Every tool that modules add, in the order of their registration.
#[derive(Default)]
pub struct Tools(pub Vec<Box<dyn Tool>>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mouse {
    pub action: Action,
    pub at: At,
    /// How far from the pointer something in the map still counts as under it, in
    /// metres. In the 3D view, this is so one metre away, and grows with the distance.
    pub reach: f32,
    /// Whether Shift is held, with which a click selects one more thing.
    pub has_shift: bool,
}

/// What the left button does. A press can come without a release before it, such as
/// after another window was in front.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// The pointer moves without the button.
    Move,
    Press,
    /// The pointer moves with the button held. It may leave the view.
    Drag,
    Release,
}

/// Where the pointer is in the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum At {
    /// In the 3D view: anywhere along a ray. Its direction is 1 long.
    Ray { from: Vec3, direction: Vec3 },
    /// In a 2D view, which looks along one axis: 0 for X, 1 for Y or 2 for Z.
    /// `point` is 0 on that axis.
    Flat { point: Vec3, along: usize },
}

/// From one place in the map to another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub ends: [Vec3; 2],
    pub color: egui::Color32,
}

/// What is open in the window.
pub struct Open<'a> {
    /// The project's folder, as commands take it.
    pub folder: &'a str,
    /// Such as maps/start.map.
    pub map_name: &'a str,
    /// The last version without mistakes. None until the map has been read.
    pub map: Option<&'a Map>,
    /// The file of `map`, whose lines count from 1, as in `map_api::Brush::line`.
    pub text: &'a str,
    /// Names the version of `map`, for `edit-map`, which refuses it if the file
    /// has changed since. If that was just before the map was read, `map` can already
    /// be newer than `text` and `revision`.
    pub revision: &'a str,
    /// Every type that an entity can have: those of modules, and those that the
    /// scripts of the project define. Empty until the map has been read.
    pub entity_types: &'a EntityTypes,
    /// The files of all groups in the project, such as groups/table.group.
    pub groups: &'a [String],
    /// The materials and textures of the project, with pictures.
    pub library: &'a dyn Library,
    /// The other texts of the project, such as its scripts and settings.
    pub files: &'a dyn Files,
    /// The file whose tab is in front of the 3D view.
    pub shown_file: Option<&'a str>,
    /// The files with something that is not saved, sorted.
    pub unsaved: &'a [String],
    /// People can hide marks in the 3D view, which a click there must not find then.
    pub visible_marks: &'a dyn VisibleMarks,
}

/// A command to run. The window asks people first if it needs confirmation. If they don't want
/// it, it does not run, and nobody gets an answer.
pub struct Request {
    pub command: String,
    pub input: Value,
}
