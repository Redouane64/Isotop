// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lets agents point at something in the window of the person. `window/pointing.rs` does
//! it there.

use crate::view::{Thing, Wanted, ask, failed};
use commands::{Command, Context, Error};
use mcp::question::harmless;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::mpsc::Sender;

const MAX_TEXT: usize = 200;

/// What an agent wants to show.
pub struct Point {
    pub input: ShowInView,
    pub answer: Sender<Result<Pointed, Error>>,
}

pub fn commands() -> [Command; 1] {
    [Command::read_only(
        "show-in-view",
        "Shows the person something in the window of the editor: selects things there, moves the \
         camera to them, and shows a short text beside them, such as: this wall. Use it when \
         you ask or tell them about a place, so that they need not search for it. Give lines \
         with the revision, or names of entities, or a position for the camera. What they \
         selected before is no longer selected. It changes no file. The window says that an \
         agent did it. It is refused while the person is busy there, and if they turned it \
         off. Works only while they let agents connect in the window.",
        show_in_view,
    )]
}

#[derive(Deserialize, JsonSchema)]
pub struct ShowInView {
    /// Name of the project's folder.
    pub folder: String,
    /// The map that is open in the window, as show-view says it. Another one can't be
    /// opened this way.
    pub map: String,
    /// The version that the line numbers are from, as show-view, read-map or the last
    /// change gave it. Needed with lines.
    #[serde(default)]
    pub revision: Option<String>,
    /// Selects what these lines make. The light of the world, such as sun, can be
    /// selected only alone.
    #[serde(default)]
    #[schemars(length(max = 100))]
    pub lines: Vec<usize>,
    /// Selects the entities with these names.
    #[serde(default)]
    #[schemars(length(max = 100))]
    pub names: Vec<String>,
    /// Whether the camera moves to what is selected. It does unless this is false. A
    /// position, facing or pitch counts instead.
    #[serde(default)]
    pub look: Option<bool>,
    /// Puts the camera exactly here, in metres.
    #[serde(default)]
    pub position: Option<[f64; 3]>,
    /// Turns the camera, in degrees, as screenshot does. As it is unless given.
    #[serde(default)]
    #[schemars(range(min = -360.0, max = 360.0))]
    pub facing: Option<f64>,
    /// How far up the camera looks, in degrees. As it is unless given.
    #[serde(default)]
    #[schemars(range(min = -89.0, max = 89.0))]
    pub pitch: Option<f64>,
    /// What the person reads there, in one line.
    #[serde(default)]
    #[schemars(length(max = 200))]
    pub say: Option<String>,
}

impl ShowInView {
    pub fn is_exact(&self) -> bool {
        self.position.is_some() || self.facing.is_some() || self.pitch.is_some()
    }
}

#[derive(Serialize, JsonSchema)]
pub struct Pointed {
    /// The version of the map in the window, which the lines are from.
    pub revision: String,
    /// What is selected now, at most the last 100 things.
    pub selection: Vec<Thing>,
    /// How many things are selected.
    pub selected_count: usize,
    /// Whether the camera moved. It can't move to something without a place.
    pub has_moved: bool,
    /// Where the camera is now.
    pub position: [f64; 3],
    /// Where it looks, in degrees.
    pub facing: f64,
    /// How far up it looks, in degrees.
    pub pitch: f64,
}

fn show_in_view(context: &Context, mut input: ShowInView) -> Result<Pointed, Error> {
    // Such as control characters, and those that reverse the text after them.
    let say = input.say.take().map(|text| harmless(text.trim(), MAX_TEXT));
    input.say = say.filter(|text| !text.is_empty());
    let has_things = !input.lines.is_empty() || !input.names.is_empty();
    if !has_things && !input.is_exact() && input.say.is_none() {
        return Err(failed(
            "there is nothing to show",
            "give lines, names, a position for the camera, or a text to say",
        ));
    }
    if !input.lines.is_empty() && input.revision.is_none() {
        return Err(failed(
            "lines need the revision that they are from",
            "give the revision from show-view, read-map or your last change",
        ));
    }
    ask(context, |answer| {
        Wanted::Point(Box::new(Point { input, answer }))
    })
}
