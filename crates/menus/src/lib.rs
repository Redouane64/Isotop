// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The screens of a game, such as a menu to start with or one for its settings. A game
//! describes each in a file, and this crate shows them. `docs/menus.md` has the format.
//!
//! It knows nothing about the game: a [`Context`] says what there is to show, and
//! [`Menus::draw`] returns what the person did.

mod check;
mod draw;
mod file;
mod style;

pub use check::{Needed, check};
pub use file::Menu;

use std::borrow::Cow;
use std::collections::BTreeMap;

use project::ShortName;
use render_api::TextureId;
use requests::Request;
use ui::{Rect, Ui};

use draw::{Painter, Run};
use file::{Condition, Panel, Question};

/// What menus show of the game and the program around them.
pub trait Context {
    fn state(&self) -> State;
    /// `None` shows it as something that can't be changed.
    fn setting(&self, name: &str) -> Option<Setting>;
    fn action(&self, name: &str) -> Option<Action>;
    /// The action that gets the next key that the person presses. Menus should get no
    /// events meanwhile.
    fn waiting_action(&self) -> Option<&str>;
    /// In the order to show them in.
    fn saves(&self) -> &[Save];
    /// How much is loaded, from 0 to 1.
    fn loading(&self) -> f32;
    /// A file in the folder `textures`, without its ending. `None` while it is missing.
    /// [`Menu::pictures`] says early which ones there will be.
    fn picture(&self, name: &str) -> Option<Picture>;
    /// Every text of a menu, and the names of actions and choices, pass through here.
    fn translate<'a>(&self, text: &'a str) -> Cow<'a, str>;
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    /// A game runs behind the menu.
    pub is_playing: bool,
    /// Nobody else is in it.
    pub is_alone: bool,
}

/// The value of a setting, and which others it can have. This decides how it looks.
#[derive(Clone, Debug, PartialEq)]
pub enum Setting {
    Switch(bool),
    /// `step` is above 0. Each press of a key changes the value by it.
    Number {
        value: f64,
        min: f64,
        max: f64,
        step: f64,
    },
    Choice {
        value: String,
        /// The values, each with what the person reads.
        choices: Vec<(String, String)>,
    },
    Text {
        value: String,
        max_chars: usize,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Switch(bool),
    Number(f64),
    /// Also one of the choices.
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub label: String,
    /// Such as `W` or `Space`. Empty if it has none.
    pub key: String,
}

/// Its texts can come from a stranger.
#[derive(Clone, Debug)]
pub struct Save {
    pub name: ShortName,
    pub label: String,
    /// When it was saved, as the person reads it.
    pub time: String,
    pub map: String,
    pub picture: Option<Picture>,
}

#[derive(Clone, Copy, Debug)]
pub struct Picture {
    pub texture: TextureId,
    pub size: [u32; 2],
}

/// What a person did in a menu, for the program to carry out.
#[derive(Clone, Debug, PartialEq)]
pub enum Did {
    /// Never `open`, `back` or `close`.
    Asked(Request),
    Changed {
        setting: ShortName,
        value: Value,
    },
    /// Wants to give this action another key: the next one pressed.
    ChangeKey(ShortName),
    /// Plays a sound of the game once.
    Heard(ShortName),
}

/// All menus of a game, and those that are open. Only the last one opened is on the
/// screen; going back leads to the one before.
#[derive(Default)]
pub struct Menus {
    menus: BTreeMap<String, Menu>,
    open: Vec<Open>,
    /// Another screen or question is on top than in the last frame.
    is_new: bool,
    last_focus: Option<String>,
}

struct Open {
    name: String,
    focus: Option<String>,
    /// How far down each panel is scrolled.
    offsets: Vec<f32>,
    asking: Option<Asking>,
}

struct Asking {
    panel: Panel,
    offset: f32,
}

impl Menus {
    /// `menus` by name, without the folder and the ending.
    pub fn new(menus: BTreeMap<String, Menu>) -> Self {
        Self {
            menus,
            ..Default::default()
        }
    }

    pub fn is_open(&self) -> bool {
        !self.open.is_empty()
    }

    /// Whether the game should stand still, because an open menu wants it to. This is
    /// only possible for someone who plays alone.
    pub fn pauses(&self) -> bool {
        self.all_open().any(|menu| menu.pauses)
    }

    /// The music of the last opened menu that has some: a file in the folder `music`.
    pub fn music(&self) -> Option<&str> {
        self.all_open()
            .filter_map(|menu| menu.music.as_deref())
            .last()
    }

    fn all_open(&self) -> impl Iterator<Item = &Menu> {
        self.open.iter().map(|open| &self.menus[&open.name])
    }

    /// Carries out `open`, `back` and `close`. Returns whether the request was one of
    /// these; all others are for the program.
    pub fn handle(&mut self, request: &Request) -> bool {
        match request {
            Request::Open(name) => self.open(name),
            Request::Back => {
                self.open.pop();
            }
            Request::Close => self.open.clear(),
            _ => return false,
        }
        self.is_new = true;
        true
    }

    /// One that is open already comes back, so that menus can lead to each other in
    /// circles.
    fn open(&mut self, name: &str) {
        if let Some(at) = self.open.iter().position(|open| open.name == name) {
            self.open.truncate(at + 1);
            return;
        }
        let Some(menu) = self.menus.get(name) else {
            tracing::warn!(menu = name, "there is no such menu");
            return;
        };
        self.open.push(Open {
            name: name.into(),
            focus: None,
            offsets: vec![0.0; menu.panels.0.len()],
            asking: None,
        });
    }

    /// Draws the menu on top, if any, and returns what the person did since the last
    /// frame. `ui` needs the events of the window while a menu is open, and none
    /// otherwise. `screen` comes from [`Ui::begin`].
    pub fn draw(&mut self, ui: &mut Ui, screen: Rect, context: &dyn Context) -> Vec<Did> {
        let Some(open) = self.open.last_mut() else {
            return Vec::new();
        };
        let menu = &self.menus[&open.name];
        // No name has a space, so no other menu has ids that start like this.
        let ids = format!("menu {} ", open.name);
        let own_focus = |ui: &Ui| {
            ui.focus()
                .filter(|id| id.starts_with(&ids))
                .map(String::from)
        };
        let is_answer = open.asking.is_some();
        if self.is_new {
            // Nobody should confirm something by accident.
            let no = is_answer.then(|| format!("{ids}asks 2"));
            if let Some(focus) = no.as_ref().or(open.focus.as_ref()) {
                ui.set_focus(focus);
            }
            self.last_focus = None;
            self.is_new = false;
        } else if !is_answer {
            open.focus = own_focus(ui);
        }

        let mut painter = Painter::new(ui, context, menu, screen);
        painter.background();
        painter.is_live = !is_answer;
        for (i, (panel, offset)) in menu.panels.0.iter().zip(&mut open.offsets).enumerate() {
            painter.panel(panel, offset, &format!("{ids}{i}"));
        }
        painter.is_live = true;
        if let Some(asking) = &mut open.asking {
            painter.panel(&asking.panel, &mut asking.offset, &format!("{ids}asks"));
        }
        let Painter {
            mut did,
            run,
            chose,
            ..
        } = painter;

        let focus = own_focus(ui);
        let is_moved = self.last_focus.is_some() && focus.is_some() && self.last_focus != focus;
        self.last_focus = focus;
        let sound = match (chose, is_moved) {
            (true, _) => &menu.sounds.choose,
            (_, true) => &menu.sounds.moved,
            _ => &None,
        };
        did.extend(sound.clone().map(Did::Heard));

        if let Some(Run { does, question }) = run {
            open.asking = question.map(|question| Asking {
                panel: ask(menu, question, does.clone()),
                offset: 0.0,
            });
            self.is_new |= is_answer || open.asking.is_some();
            if open.asking.is_none() {
                for request in does {
                    if !self.handle(&request) {
                        did.push(Did::Asked(request));
                    }
                }
            }
        } else if ui.is_back() {
            if is_answer {
                open.asking = None;
                self.is_new = true;
            } else if menu.escape_closes {
                self.handle(&Request::Back);
            }
        }
        did
    }
}

/// The question and its two answers, as a panel like any other.
fn ask(menu: &Menu, question: Question, does: Vec<Request>) -> Panel {
    let Question { asks, yes, no } = question;
    menu.question.with_parts([
        file::Kind::Text(asks),
        file::Kind::Button {
            text: yes,
            does,
            question: None,
        },
        file::Kind::Button {
            text: no,
            does: Vec::new(),
            question: None,
        },
    ])
}

impl Condition {
    fn holds(self, context: &dyn Context) -> bool {
        match self {
            Self::Playing => context.state().is_playing,
            Self::NotPlaying => !context.state().is_playing,
            Self::HasSave => !context.saves().is_empty(),
            Self::Alone => context.state().is_alone,
        }
    }
}
