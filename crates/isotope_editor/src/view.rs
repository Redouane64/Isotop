// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lets agents see what the person sees in the window. The agents have a thread of
//! their own, so the command asks the window, which answers in its next frame.

use crate::point::Point;
use crate::screenshot::encode;
use commands::{Command, Context, Error, Pictures};
use render_api::Image;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

/// The window looks four times a second whether someone asks, but a large map can
/// keep it busy.
const PATIENCE: Duration = Duration::from_secs(8);

/// In the context of a command while there is a window that agents may look at.
#[derive(Clone)]
pub struct Eyes(pub Sender<Request>);

pub struct Request {
    pub wanted: Wanted,
    /// Nobody waits for the answer after this.
    pub until: Instant,
}

/// What the window is asked for.
pub enum Wanted {
    Look(Look),
    Point(Box<Point>),
}

/// To see what the person sees.
pub struct Look {
    pub with_2d_views: bool,
    pub answer: Sender<Result<(View, Image), Error>>,
}

pub fn commands() -> [Command; 1] {
    [Command::read_only(
        "show-view",
        "Shows what the person sees in the window of the editor at this moment. Call it first \
         whenever they say here, there, this, that wall or what I'm looking at, and again when \
         they may have moved. Returns a picture of the 3D view, where the camera is, and what is \
         selected, in the middle of the picture and under the mouse pointer, each with its line \
         in the map. What they mean is most likely what is selected, or else in the middle: the \
         pointer often moves away while they write. Change the lines with edit-map and the \
         revision. Works only while the person lets agents connect in the window.",
        show_view,
    )]
}

#[derive(Deserialize, JsonSchema)]
struct ShowView {
    /// Shows the 2D views in the picture too: from above on the upper right, from the
    /// front on the lower left, and from the right on the lower right. If the person
    /// has them off, the picture has only the 3D view.
    #[serde(default)]
    with_2d_views: bool,
}

#[derive(Serialize, JsonSchema)]
pub struct View {
    /// The project's folder.
    pub folder: String,
    /// The open map. All lines are lines of it.
    pub map: String,
    /// The version of the map that the lines are from, for edit-map.
    pub revision: String,
    /// Where the camera is, as screenshot takes it. Without 2D views, the camera also
    /// shows what is behind the panels, so its middle is not that of the picture.
    pub position: [f64; 3],
    /// Where the camera looks, in degrees, as screenshot takes it.
    pub facing: f64,
    /// How far up the camera looks, in degrees, as screenshot takes it.
    pub pitch: f64,
    /// Everything that the person selected, at most the last 100 things. The one that
    /// they selected last is the last one.
    pub selection: Vec<Thing>,
    /// How many things are selected.
    pub selected_count: usize,
    /// What is in the middle of the 3D view, unless that is the sky.
    pub middle: Option<Met>,
    /// What is under the mouse pointer in the 3D view. Nothing if the pointer is
    /// elsewhere, or hidden because the mouse turns the camera.
    pub pointer: Option<Met>,
    /// Whether the picture shows the newest version of the map. If not, look again in
    /// a moment.
    pub is_newest: bool,
    /// Whether the picture has the final light, and not a coarse preview of it.
    pub is_light_final: bool,
    /// What the window is doing, as it tells the person.
    pub state: String,
    /// Why the window can't show the newest version, if it can't.
    pub problem: Option<String>,
    /// Whether the person has the 2D views on.
    pub has_2d_views: bool,
}

#[derive(Serialize, JsonSchema)]
pub struct Thing {
    /// What it is.
    pub kind: Kind,
    /// Its line in the map.
    pub line: Option<usize>,
    /// What that line says.
    pub text: Option<String>,
    /// The entity that the shape or model belongs to, or that it is.
    pub entity: Option<Owner>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Shape,
    Model,
    Light,
    Spawn,
    Entity,
}

#[derive(Serialize, JsonSchema)]
pub struct Owner {
    /// Its type, such as door.
    #[serde(rename = "type")]
    pub type_name: String,
    /// Its name, if it has one.
    pub name: Option<String>,
    /// Its line in the map.
    pub line: Option<usize>,
}

/// Something in the 3D view.
#[derive(Serialize, JsonSchema)]
pub struct Met {
    #[serde(flatten)]
    pub thing: Thing,
    /// Where the line of sight meets it, in metres. The surface of water does not
    /// count.
    pub point: [f64; 3],
    /// How far that is from the camera, in metres.
    pub distance: f64,
    /// The side of the shape there, such as +x, if the map can name it.
    pub side: Option<String>,
    /// The texture there. A model has none that the map knows.
    pub texture: Option<String>,
}

fn show_view(context: &Context, input: ShowView) -> Result<View, Error> {
    let with_2d_views = input.with_2d_views;
    let (view, image) = ask(context, |answer| {
        Wanted::Look(Look {
            with_2d_views,
            answer,
        })
    })?;
    if let Ok(pictures) = context.get::<Pictures>() {
        let png = encode(&image).map_err(Error::failed)?;
        pictures.add("what the person sees".into(), png);
    }
    Ok(view)
}

/// Sends the window a request, and waits for its answer.
pub fn ask<T>(
    context: &Context,
    request: impl FnOnce(Sender<Result<T, Error>>) -> Wanted,
) -> Result<T, Error> {
    let Ok(Eyes(window)) = context.get::<Eyes>() else {
        return Err(failed(
            "there is no window to look at: this program has none that lets agents connect",
            "ask the person to open the project with isotope-editor --edit and to tick Let agents \
             connect there, which an agent that was set up once then finds by itself; or use \
             screenshot with a position",
        ));
    };
    let (answer, answered) = channel();
    let request = Request {
        wanted: request(answer),
        until: Instant::now() + PATIENCE,
    };
    // Either fails as soon as the window has let go of the other end.
    let gone = || {
        failed(
            "the window was closed, or no longer lets agents connect",
            "ask the person to tick Let agents connect in the window",
        )
    };
    window.send(request).map_err(|_| gone())?;
    let answer = answered.recv_timeout(PATIENCE);
    answer.map_err(|error| match error {
        RecvTimeoutError::Disconnected => gone(),
        RecvTimeoutError::Timeout => failed(
            "the window did not draw anything in time, perhaps because it is minimised",
            "ask the person to bring the window of the editor to the front, then try again",
        ),
    })?
}

pub fn failed(message: &str, fix: &str) -> Error {
    Error::Failed {
        message: message.into(),
        file: None,
        line: None,
        fix: Some(fix.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(context: &Context) -> String {
        let input = ShowView {
            with_2d_views: false,
        };
        show_view(context, input).err().unwrap().to_string()
    }

    #[test]
    fn nobody_waits_for_a_window_that_is_gone() {
        assert!(error(&Context::default()).contains("no window"));
        let (sender, asked) = channel();
        let mut context = Context::default();
        context.insert(Eyes(sender));
        let start = Instant::now();
        // It goes while the agent waits, and then before the agent asks.
        let window = std::thread::spawn(move || drop(asked.recv().unwrap()));
        assert!(error(&context).contains("was closed"));
        window.join().unwrap();
        assert!(error(&context).contains("was closed"));
        assert!(start.elapsed() < PATIENCE);
    }
}
