// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Presses the buttons of a project's menus without a window, and says what they ask for.

use commands::{Command, Context, Error};
use content::Maps;
use map_api::Format;
use menus::Did;
use platform_api::Key;
use project::{MapPath, ShortName};
use requests::Request;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::command_line::wrong;
use crate::menu_picture::{Opened, Stage, Wanted, open};

const MAX_PRESSES: usize = 100;
/// The smallest that shows everything as large as it is meant. Nobody sees it.
const SIZE: [u32; 2] = [480, 270];
/// Can be pressed like a button.
const ESCAPE: &str = "Escape";

pub fn commands() -> [Command; 1] {
    [Command::read_only(
        "try-menu",
        "Presses buttons in the menus of a project without a window, as a player would, and says \
         what each one asks the game to do, which menus are open then and what can be pressed \
         there. Says which map a button such as Play starts, and fails if that map can't be \
         read. Nothing is really played, saved or joined.",
        try_menu,
    )]
}

#[derive(Deserialize, JsonSchema)]
struct TryMenu {
    /// Name of the project's folder.
    folder: String,
    /// The menu to begin with: main is the file menus/main.toml. The start_menu of
    /// isotope.toml unless given.
    #[serde(default)]
    menu: Option<String>,
    /// Whether a game runs behind the menu. Unless given, only if isotope.toml names it
    /// as a pause_menu.
    #[serde(default)]
    playing: Option<bool>,
    /// The texts of the buttons to press, in this order, as the player reads them, also
    /// the answers to questions. Of two with the same text, the first is pressed. Escape
    /// presses that key, which goes back or opens the pause menu.
    #[serde(default)]
    #[schemars(length(max = MAX_PRESSES))]
    press: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
struct Tried {
    /// Before anything was pressed.
    first: Screen,
    /// What each press did, in their order.
    pressed: Vec<Pressed>,
}

#[derive(Serialize, JsonSchema)]
struct Pressed {
    /// What was pressed.
    button: String,
    /// What the game was asked to do, as menus write it, such as play or open options.
    /// Empty if the button asks a question first.
    requests: Vec<String>,
    /// The map that starts.
    starts: Option<String>,
    /// What is on the screen after that.
    then: Screen,
}

#[derive(Serialize, JsonSchema)]
struct Screen {
    /// Whether a game runs.
    playing: bool,
    /// The names of the open menus. The last one is on the screen.
    menus: Vec<String>,
    /// The texts of the buttons that can be pressed now, and the names of example saved
    /// games. While there is a question, only its answers.
    buttons: Vec<String>,
}

fn try_menu(context: &Context, input: TryMenu) -> Result<Tried, Error> {
    if input.press.len() > MAX_PRESSES {
        let expected = format!("at most {MAX_PRESSES} texts");
        return Err(wrong("press", &expected, &input.press.len().to_string()));
    }
    let Opened {
        stage,
        maps,
        mut registry,
    } = open(
        context,
        Wanted {
            folder: &input.folder,
            menu: input.menu.as_deref(),
            size: SIZE,
            playing: input.playing,
            language: None,
            renderer: None,
        },
    )?;
    let settings = maps.project.as_ref().map(|project| &project.settings);
    let mut game = Game {
        start_menu: settings.and_then(|settings| settings.start_menu.clone()),
        map: maps.start().into(),
        format: registry.take().map_err(Error::failed)?,
        physics: registry.take().map_err(Error::failed)?,
        folder: input.folder,
        stage,
        maps,
    };
    game.stage.settle()?;
    let first = game.screen();
    let mut pressed = Vec::new();
    for (i, button) in input.press.into_iter().enumerate() {
        pressed.push(game.press(i, button)?);
    }
    Ok(Tried { first, pressed })
}

/// Stands for the program around the menus.
struct Game {
    stage: Stage,
    maps: Maps,
    folder: String,
    start_menu: Option<ShortName>,
    /// The one that runs, or ran last.
    map: String,
    format: Format,
    physics: physics_api::Backend,
}

impl Game {
    fn screen(&self) -> Screen {
        let buttons = self.stage.buttons().into_iter();
        let buttons = buttons.filter(|button| button.is_enabled);
        Screen {
            playing: self.stage.around.is_playing,
            menus: self.open_menus(),
            buttons: buttons.map(|button| button.text).collect(),
        }
    }

    fn open_menus(&self) -> Vec<String> {
        let names = self.stage.screens.menus().open_names();
        names.map(String::from).collect()
    }

    fn press(&mut self, number: usize, text: String) -> Result<Pressed, Error> {
        let buttons = self.stage.buttons();
        let mut enabled = buttons.iter().filter(|button| button.is_enabled);
        let button = enabled.find(|button| button.text == text);
        let has_menu = self.stage.screens.menus().is_open();
        let is_playing = self.stage.around.is_playing;
        let mut requests = Vec::new();
        let mut starts = None;
        if let Some(button) = button {
            self.stage.ui.set_focus(&button.id);
            let did = self.stage.press(Key::Enter)?;
            starts = self.carry_out(&text, did, &mut requests)?;
        } else if text == ESCAPE && has_menu {
            let did = self.stage.press(Key::Escape)?;
            self.carry_out(&text, did, &mut requests)?;
        } else if text == ESCAPE && is_playing {
            let settings = self.maps.project.as_ref().map(|project| &project.settings);
            if let Some(menu) = settings.and_then(|all| all.play(&self.map).pause_menu) {
                let request = Request::Open(menu);
                self.stage.screens.handle(&request);
                requests.push(request.to_string());
            }
        } else {
            let found = match buttons.iter().any(|button| button.text == text) {
                true => format!("{text:?}, which is gray now"),
                false => format!("{text:?}"),
            };
            let expected = match (has_menu, is_playing) {
                (true, _) => {
                    let texts = self.screen().buttons.into_iter();
                    let texts = texts.map(|text| format!("{text:?}"));
                    let all: Vec<_> = texts.chain([ESCAPE.into()]).collect();
                    format!("one of {}", all.join(", "))
                }
                (false, true) => format!("{ESCAPE}, because the game runs without a menu"),
                (false, false) => "nothing more, because no menu is open and no game runs".into(),
            };
            return Err(wrong(&format!("press[{number}]"), &expected, &found));
        }
        self.stage.settle()?;
        Ok(Pressed {
            button: text,
            requests,
            starts,
            then: self.screen(),
        })
    }

    /// Does to the menus what the game would do, and leaves out the rest. Returns the map
    /// that starts.
    fn carry_out(
        &mut self,
        button: &str,
        did: Vec<Did>,
        requests: &mut Vec<String>,
    ) -> Result<Option<String>, Error> {
        let mut asked = Vec::new();
        for did in did {
            match did {
                Did::Went(request) => requests.push(request.to_string()),
                Did::Asked(request) => {
                    requests.push(request.to_string());
                    asked.push(request);
                }
                _ => {}
            }
        }
        for request in asked {
            match request {
                // The menus close once the map is loaded, so nothing after this matters.
                Request::Play(map) => return self.play(button, map).map(Some),
                Request::Load(_) => {
                    self.show_game();
                    return Ok(None);
                }
                Request::Leave if self.start_menu.is_some() => {
                    self.stage.around.is_playing = false;
                    let start = self.start_menu.as_ref();
                    self.stage.screens.show_only(start, true);
                }
                Request::Leave | Request::Quit => {
                    self.stage.around.is_playing = false;
                    self.stage.screens.show_only(None, true);
                    return Ok(None);
                }
                request => {
                    self.stage.screens.handle(&request);
                }
            }
        }
        Ok(None)
    }

    fn play(&mut self, button: &str, map: Option<MapPath>) -> Result<String, Error> {
        let map = map.map_or_else(|| self.maps.start().into(), |map| map.to_string());
        let assets = &self.stage.assets;
        let loaded = (self.maps).load(self.format, self.physics, assets, &map);
        loaded.map_err(|error| {
            let error = error.inside(&self.folder);
            let message = format!("{button:?} can't start {map}: {}", error.message);
            project::Error { message, ..error }
        })?;
        self.map.clone_from(&map);
        self.show_game();
        Ok(map)
    }

    fn show_game(&mut self) {
        self.stage.around.is_playing = true;
        self.stage.screens.show_only(None, false);
    }
}
