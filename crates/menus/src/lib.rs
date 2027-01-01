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
mod load;
mod style;

pub use check::{Needed, check};
pub use file::Menu;
pub use load::load;
pub use settings::{Setting, Value};

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::time::Duration;

use project::ShortName;
use render_api::TextureId;
use requests::Request;
use texts::Text;
use ui::{Rect, Ui};
use world::{Channel, HeardText, ListedPlayer, TalkText};

use draw::{Kept, Painter, Run};
use file::{Condition, Kind, Panel, Part, Question};

/// How many menus one can take its look from, each `like` the next.
const MAX_LIKE: usize = 8;

/// What menus show of the game and the program around them.
pub trait Context {
    fn state(&self) -> State;
    /// `None` shows it as something that can't be changed.
    fn setting(&self, name: &str) -> Option<Setting>;
    /// Whether a setting goes back by itself unless the person keeps it.
    fn is_trying_settings(&self) -> bool;
    fn action(&self, name: &str) -> Option<Action>;
    /// Everyone in the game, in the order to show them in. Empty without a game.
    fn players(&self) -> &[ListedPlayer] {
        &[]
    }
    /// What others wrote. Empty without a game.
    fn heard(&self) -> Heard<'_> {
        Heard::default()
    }
    /// Servers to join, in the order to show them in.
    fn servers(&self) -> &[Server] {
        &[]
    }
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
    /// Every text of a menu, the names of actions and choices, and the times of saved games
    /// pass through here.
    fn translate<'a>(&'a self, text: &'a str) -> Cow<'a, str>;
}

/// The last texts that arrived. Names and texts come from strangers.
#[derive(Clone, Copy, Debug, Default)]
pub struct Heard<'a> {
    /// The newest last.
    pub texts: &'a [HeardText],
    /// How many came before these and are gone. So each keeps its number, and people stay at
    /// what they read while old ones go.
    pub forgotten: u64,
    /// [`ListedPlayer::number`] of everyone whose texts the person doesn't want to read, also
    /// of those who have left.
    pub muted: &'a [u32],
    /// By the clock of [`HeardText::at`].
    pub now: Duration,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    /// A game runs behind the menu.
    pub is_playing: bool,
    /// Nobody else is in it.
    pub is_alone: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub label: String,
    /// Such as `W` or `Space`, as the person reads it. Empty if it has none.
    pub key: String,
}

/// Its texts can come from a stranger.
#[derive(Clone, Debug)]
pub struct Save {
    pub name: ShortName,
    pub label: String,
    /// When it was saved, as the person reads it.
    pub time: Text,
    pub map: String,
    pub picture: Option<Picture>,
}

/// One that someone can join. Its name, game and map come from a stranger, so they are
/// neither translated nor shown before they pass `ui::untrusted`.
#[derive(Clone, Debug, PartialEq)]
pub struct Server {
    /// For `join`. No other one in the list has the same.
    pub address: String,
    /// Empty if it has none.
    pub name: String,
    pub game: String,
    pub map: String,
    /// How many play, and how many can. `None` as long as it doesn't answer.
    pub players: Option<[u8; 2]>,
    pub delay: Option<Duration>,
    /// What else there is to know, for people, such as that it has a password. Empty if
    /// nothing. This is translated.
    pub state: Text,
    /// Nobody can join one with another version of the engine.
    pub can_join: bool,
    pub is_favorite: bool,
    /// The person was there before.
    pub is_recent: bool,
    /// On the network of the person's computer.
    pub is_nearby: bool,
    /// It plays the same game as the person. Favorites and recent ones always count so.
    pub is_same_game: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Picture {
    pub texture: TextureId,
    pub size: [u32; 2],
}

/// What a person did in a menu, for the program to carry out.
#[derive(Clone, Debug, PartialEq)]
pub enum Did {
    /// `open`, `back` and `close` only come after another one that the program has to
    /// carry out before. They are for [`Menus::handle`] then.
    Asked(Request),
    /// The menus did this `open`, `back` or `close` themselves.
    Went(Request),
    Changed {
        setting: ShortName,
        value: Value,
    },
    /// Wants to give this action another key: the next one pressed.
    ChangeKey(ShortName),
    /// Wrote a text to other players.
    Said {
        channel: Channel,
        text: TalkText,
    },
    /// Wants to get no more texts from a player, by [`ListedPlayer::number`], or to get them
    /// again.
    Muted {
        player: u32,
        is_muted: bool,
    },
    /// Wants to find this server at the top of the list from now on, or no more.
    Favored {
        address: String,
        is_favorite: bool,
    },
    /// Wrote something that can't be the address of a server.
    WrongAddress,
    /// Plays a sound of the game once.
    Heard(ShortName),
}

/// Something in a menu that does what its file says when a person presses it.
#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    /// For [`Ui::set_focus`].
    pub id: String,
    /// As the person reads it.
    pub text: String,
    pub is_enabled: bool,
}

/// All menus of a game, and those that are open. Only the last one opened is on the
/// screen; going back leads to the one before.
#[derive(Default)]
pub struct Menus {
    menus: BTreeMap<String, Menu>,
    open: Vec<Open>,
    /// Nothing is behind the first one, so it can't be closed.
    first_stays: bool,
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
    kept: Kept,
}

struct Asking {
    panel: Panel,
    offset: f32,
}

impl Menus {
    /// `menus` by name, without the folder and the ending.
    pub fn new(menus: BTreeMap<String, Menu>) -> Self {
        Self {
            menus: with_looks(menus),
            ..Default::default()
        }
    }

    /// Uses these from now on, and closes what is open.
    pub fn replace(&mut self, menus: BTreeMap<String, Menu>) {
        self.open.clear();
        self.menus = with_looks(menus);
    }

    pub fn is_open(&self) -> bool {
        !self.open.is_empty()
    }

    /// The names of the open menus. The last one is on the screen.
    pub fn open_names(&self) -> impl Iterator<Item = &str> {
        self.open.iter().map(|open| &*open.name)
    }

    /// The buttons and saved games that are on the screen now: those of the question if
    /// there is one.
    pub fn buttons(&self, context: &dyn Context) -> Vec<Button> {
        let Some(open) = self.open.last() else {
            return Vec::new();
        };
        let ids = ids(&open.name);
        let parts = match &open.asking {
            Some(asking) => shown_parts(&asking.panel, &format!("{ids}asks"), context),
            None => parts_of_menu(&self.menus[&open.name], context, &ids),
        };
        let mut buttons = Vec::new();
        for (id, part) in parts {
            let is_enabled = draw::is_enabled(part, context);
            let mut add = |id, text| {
                buttons.push(Button {
                    id,
                    text,
                    is_enabled,
                });
            };
            match &part.kind {
                Kind::Button { text, .. } => add(id, context.translate(text).into_owned()),
                Kind::Saves { .. } => {
                    for save in context.saves() {
                        add(draw::save_id(&id, save), save.label.clone());
                    }
                }
                _ => {}
            }
        }
        buttons
    }

    /// Whether the menu or question on top has not been drawn yet. Until then, `ui` would
    /// take events for what was on the screen before.
    pub fn is_new(&self) -> bool {
        self.is_open() && self.is_new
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

    /// The pictures of the open menus, some maybe twice: see [`Menu::pictures`].
    pub fn pictures(&self) -> impl Iterator<Item = &str> {
        self.all_open().flat_map(Menu::pictures)
    }

    /// Every setting that a menu of the game shows, some maybe twice.
    pub fn settings(&self) -> impl Iterator<Item = &ShortName> {
        self.menus.values().flat_map(Menu::settings)
    }

    /// Whether the menu on top lists servers, so that someone has to look for them.
    pub fn shows_servers(&self) -> bool {
        self.all_open().last().is_some_and(Menu::has_servers)
    }

    fn all_open(&self) -> impl Iterator<Item = &Menu> {
        self.open.iter().map(|open| &self.menus[&open.name])
    }

    /// Leaves only this one open, or none. If it `stays`, people can neither close it nor
    /// go back from it. Returns whether there is such a menu.
    pub fn show_only(&mut self, name: Option<&str>, stays: bool) -> bool {
        self.first_stays = stays;
        let is_so = self.open.len() == 1 && Some(&*self.open[0].name) == name;
        if !is_so {
            self.open.clear();
            self.is_new = true;
            if let Some(name) = name {
                self.open(name);
            }
        }
        self.is_open()
    }

    /// Carries out `open`, `back` and `close`. Returns whether the request was one of
    /// these; all others are for the program.
    pub fn handle(&mut self, request: &Request) -> bool {
        match request {
            Request::Open(name) => self.open(name),
            Request::Back | Request::Close => {
                let least = usize::from(self.first_stays);
                if self.open.len() <= least {
                    return true;
                }
                let left = match request {
                    Request::Back => self.open.len() - 1,
                    _ => least,
                };
                self.open.truncate(left);
            }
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
            kept: Kept::default(),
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
        let ids = ids(&open.name);
        let own_focus = |ui: &Ui| {
            ui.focus()
                .filter(|id| id.starts_with(&ids))
                .map(String::from)
        };
        let is_answer = open.asking.is_some();
        if self.is_new {
            // Nobody should confirm something by accident.
            let no = is_answer.then(|| format!("{ids}asks 2"));
            let focus = no.or_else(|| open.focus.clone());
            // People can write at once.
            if let Some(focus) = focus.or_else(|| field_to_write(menu, context, &ids)) {
                ui.set_focus(&focus);
            }
            self.last_focus = None;
            self.is_new = false;
        } else if !is_answer {
            open.focus = own_focus(ui);
        }

        let mut painter = Painter::new(ui, context, menu, screen, &mut open.kept);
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
        let sound = menu.sounds.as_ref().and_then(|sounds| match chose {
            true => sounds.choose.clone(),
            false => sounds.moved.clone().filter(|_| is_moved),
        });
        did.extend(sound.map(Did::Heard));

        if let Some(Run { does, question }) = run {
            open.asking = question.map(|question| Asking {
                panel: ask(menu, question, does.clone()),
                offset: 0.0,
            });
            self.is_new |= is_answer || open.asking.is_some();
            if open.asking.is_none() {
                let mut is_waiting = false;
                for request in does {
                    is_waiting = is_waiting || !self.handle(&request);
                    did.push(match is_waiting {
                        true => Did::Asked(request),
                        false => Did::Went(request),
                    });
                }
            }
        } else if ui.is_back() {
            if is_answer {
                open.asking = None;
                self.is_new = true;
            } else if menu.escape_closes {
                self.handle(&Request::Back);
                did.push(Did::Went(Request::Back));
            }
        }
        did
    }
}

/// What the ids in this menu start with. No name has a space, so no other menu has such ids.
fn ids(menu: &str) -> String {
    format!("menu {menu} ")
}

/// The id of the first field to write to others.
fn field_to_write(menu: &Menu, context: &dyn Context, ids: &str) -> Option<String> {
    let mut parts = parts_of_menu(menu, context, ids).into_iter();
    let field = parts
        .find(|(_, part)| matches!(part.kind, Kind::Say { .. }) && draw::is_enabled(part, context));
    field.map(|(id, _)| id)
}

fn parts_of_menu<'a>(menu: &'a Menu, context: &dyn Context, ids: &str) -> Vec<(String, &'a Part)> {
    let panels = menu.panels.0.iter().enumerate();
    panels
        .flat_map(|(i, panel)| shown_parts(panel, &format!("{ids}{i}"), context))
        .collect()
}

/// The parts that are there now, with their ids.
fn shown_parts<'a>(panel: &'a Panel, ids: &str, context: &dyn Context) -> Vec<(String, &'a Part)> {
    let is_so = |when: &Option<Condition>| when.as_ref().is_none_or(|when| when.holds(context));
    if !is_so(&panel.when) {
        return Vec::new();
    }
    let parts = panel.parts.0.iter().map(|part| part.get_ref()).enumerate();
    parts
        .filter(|(_, part)| is_so(&part.when))
        .map(|(number, part)| (draw::part_id(ids, number), part))
        .collect()
}

/// Fills in what menus leave to those that they are `like`.
fn with_looks(menus: BTreeMap<String, Menu>) -> BTreeMap<String, Menu> {
    let mut whole = menus.clone();
    for (name, menu) in &mut whole {
        let mut like = menu.like.clone();
        // Not forever, if they name each other in a circle.
        for _ in 0..MAX_LIKE {
            let Some(other) = like else { break };
            let Some(other) = menus.get(&*other) else {
                tracing::warn!(menu = name, like = &*other, "there is no such menu");
                break;
            };
            menu.follow(other);
            like = other.like.clone();
        }
    }
    whole
}

/// The question and its two answers, as a panel like any other.
fn ask(menu: &Menu, question: Question, does: Vec<Request>) -> Panel {
    let Question { asks, yes, no } = question;
    let mut look = menu.question.clone().unwrap_or_default();
    look.fill.get_or_insert(file::Color([16, 18, 22, 255]));
    look.with_parts([
        Kind::Text(asks),
        Kind::Button {
            text: yes,
            does,
            question: None,
        },
        Kind::Button {
            text: no,
            does: Vec::new(),
            question: None,
        },
    ])
}

impl Condition {
    fn holds(&self, context: &dyn Context) -> bool {
        let is_saved = |name: &Option<ShortName>| {
            let mut saves = context.saves().iter();
            saves.any(|save| name.as_ref().is_none_or(|name| save.name == *name))
        };
        match self {
            Self::Playing => context.state().is_playing,
            Self::NotPlaying => !context.state().is_playing,
            Self::HasSave(name) => is_saved(name),
            Self::NoSave(name) => !is_saved(name),
            Self::TryingSettings => context.is_trying_settings(),
            Self::Alone => context.state().is_alone,
        }
    }
}
