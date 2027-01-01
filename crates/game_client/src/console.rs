// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The console over the game and its menus. While it is open, it gets all keys.

use crate::{Client, ListMaps, keys};
use ::console::{Ask, Console, Game, Known};
use game_shared::protocol::CheatAnswer;
use platform_api::{Event, Key, Window};
use requests::Request;
use settings::TRIAL;
use std::time::Duration;
use texts::Text;
use ui::{Rect, Ui};

pub struct Shown {
    console: Console,
    list_maps: ListMaps,
    /// The mouse looks around again after the console closes.
    pub looked: bool,
    /// Someone asked to open or close it.
    is_asked_for: bool,
    /// The key that opened or closed it also types a character.
    is_new: bool,
    /// What the console knows of the present frame.
    game: Game,
    maps: Vec<String>,
    /// The line to run after this frame.
    entered: Option<String>,
}

impl Shown {
    pub fn new(console: Console, list_maps: ListMaps) -> Self {
        Self {
            console,
            list_maps,
            looked: false,
            is_asked_for: false,
            is_new: false,
            game: Game::default(),
            maps: Vec::new(),
            entered: None,
        }
    }

    pub fn draw(&mut self, ui: &mut Ui, screen: Rect) {
        self.is_new = false;
        self.entered = self.console.draw(ui, screen, &self.game);
    }
}

/// The console, if it is open.
pub fn open(console: &mut Option<Shown>) -> Option<&mut Shown> {
    console.as_mut().filter(|shown| shown.console.is_open())
}

impl Client {
    /// `None` if the game has none.
    pub fn console(&self) -> Option<&Console> {
        self.console.as_ref().map(|shown| &shown.console)
    }

    /// Opens or closes the console in this frame or the next, if there is one.
    pub(crate) fn ask_for_console(&mut self) {
        if let Some(shown) = &mut self.console {
            shown.is_asked_for ^= true;
        }
    }

    /// Takes an event that is for the console: the key that opens it, or anything while it
    /// is open.
    pub(crate) fn in_console(&mut self, event: &Event) -> bool {
        let Some(shown) = &mut self.console else {
            return false;
        };
        let is_open = shown.console.is_open();
        let is_key = |key| *event == Event::Key { key, pressed: true };
        if is_open && (is_key(Key::Backquote) || is_key(Key::Escape))
            || !is_open && is_key(Key::Backquote) && self.screens.waiting().is_none() && {
                // A game can have another use for it.
                let key = keys::pressed_key(event);
                key.is_none_or(|key| self.keys.controls.now().with_key(key).is_none())
            }
        {
            shown.is_new = true;
            shown.is_asked_for = true;
            return true;
        }
        if matches!(event, Event::Typed(_)) && shown.is_new {
            return true;
        }
        if is_open {
            shown.console.event(&mut self.ui, event);
        }
        is_open
    }

    /// Opens or closes it if someone asked for that.
    pub(crate) fn follow_console(&mut self, window: &mut dyn Window) {
        let Some(shown) = &mut self.console else {
            return;
        };
        if !std::mem::take(&mut shown.is_asked_for) {
            return;
        }
        if shown.console.is_open() {
            shown.console.close(&mut self.ui);
            let looks = std::mem::take(&mut shown.looked) && !self.is_away;
            match self.scene() {
                Some(_) if looks => self.look(window, true),
                _ => self.looking = looks,
            }
            return;
        }
        shown.console.open(&mut self.ui);
        shown.looked = self.looking;
        shown.maps = (shown.list_maps)();
        self.keys.release_all();
        if self.seen_before_menus.is_none() && self.placement().is_some() {
            self.seen_before_menus = self.capture().and_then(Result::ok);
        }
        if self.looking {
            self.look(window, false);
        }
    }

    /// At once, while no game runs.
    pub(crate) fn close_console(&mut self) {
        if let Some(shown) = open(&mut self.console) {
            shown.console.close(&mut self.ui);
            shown.looked = false;
            shown.is_asked_for = false;
        }
    }

    /// Gathers what the console shows and completes.
    pub(crate) fn describe_game(&mut self) {
        if open(&mut self.console).is_none() {
            return;
        }
        let session = self.session();
        let settings = self.chosen.settings.list().map(|listed| Known {
            name: listed.name.into(),
            setting: listed.setting,
        });
        let actions = self.keys.controls.now().actions();
        let game = self.game.as_ref();
        let game = Game {
            map: session.and_then(|s| s.map_name()).map(String::from),
            place: session.and_then(|s| s.player()).map(|p| p.position),
            look: [self.yaw, self.pitch],
            camera: self.camera().into(),
            is_online: game.is_some_and(|game| game.companion.is_none()),
            allows_cheats: session.is_some_and(|s| s.allows_cheats()),
            settings: settings.collect(),
            actions: actions.map(|(name, _)| name.to_string()).collect(),
            ..Game::default()
        };
        if let Some(shown) = &mut self.console {
            let maps = std::mem::take(&mut shown.maps);
            shown.game = Game { maps, ..game };
            shown.maps.clone_from(&shown.game.maps);
        }
    }

    /// Runs what the person typed in this frame, and shows what the server answered.
    pub(crate) fn run_console(&mut self, now: Duration) {
        let Some(shown) = &mut self.console else {
            return;
        };
        if let Some(game) = &mut self.game {
            for answer in game.session.take_cheat_answers() {
                match answer {
                    CheatAnswer::Done => shown.console.say("done"),
                    refused => shown.console.fail(&refused.to_string()),
                }
            }
        }
        let Some(line) = shown.entered.take() else {
            return;
        };
        let game = std::mem::take(&mut shown.game);
        for ask in shown.console.run(game, &line) {
            self.do_for_console(ask, now);
        }
    }

    fn do_for_console(&mut self, ask: Ask, now: Duration) {
        let settings = &mut self.chosen.settings;
        let failed = match ask {
            Ask::Request(request) => {
                // What comes now is for people to see.
                let shows = matches!(
                    request,
                    Request::Open(_)
                        | Request::Play(_)
                        | Request::Join(_)
                        | Request::Load(_)
                        | Request::Leave
                );
                if shows && let Some(shown) = open(&mut self.console) {
                    shown.is_asked_for = true;
                }
                self.ask(request);
                None
            }
            Ask::Set(name, value) => {
                let changed = settings.change(&name, value, now);
                if changed.is_ok() && settings.trial().is_some() {
                    let seconds = TRIAL.as_secs();
                    let text =
                        format!("keep-settings keeps it; else it goes back after {seconds} s");
                    self.say_in_console(&text);
                }
                changed.err().map(|error| error.to_string())
            }
            Ask::Reset(name) => settings.reset(&name).err().map(|error| error.to_string()),
            Ask::Cheat(cheat) => {
                let game = self.game.as_mut();
                let sent = game.map_or(Ok(()), |game| game.session.cheat(cheat));
                sent.err().map(|error| error.to_string())
            }
        };
        if let (Some(why), Some(shown)) = (failed, &mut self.console) {
            shown.console.fail(&why);
        }
    }

    fn say_in_console(&mut self, text: &str) {
        if let Some(shown) = &mut self.console {
            shown.console.say(text);
        }
    }

    /// Shows a message there too, unless the log brings it.
    pub(crate) fn tell_in_console(&mut self, text: &Text) {
        if let Some(shown) = open(&mut self.console)
            && !shown.console.has_messages()
        {
            shown.console.fail(&text.to_string());
        }
    }
}
