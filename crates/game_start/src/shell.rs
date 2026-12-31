// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::saver::Saver;
use crate::{Games, Options, OwnServer, prepare};
use game_client::Client;
use game_client::session::SessionError;
use game_server::Server;
use modules::Registry;
use platform_api::{App, AppResult, Event, Flow, Window};
use project::{Line, MapPath, ShortName};
use render_api::Info;
use requests::Request;
use saves::Listed;
use std::collections::BTreeMap;
use std::error::Error;
use std::time::{Duration, SystemTime};
use world::Ask;

/// The game as a program runs it: a client, and whatever the game asks for with keys,
/// menus and scripts. It starts one game after another, saves and loads.
pub struct Shell {
    client: Client,
    games: Games,
    playing: Playing,
    /// `None` if the game doesn't have one. The program then ends with its game.
    start_menu: Option<ShortName>,
    /// `None` if there is no place for saved games.
    saver: Option<Saver>,
    told: Option<String>,
}

enum Playing {
    Nothing,
    /// On a server that somebody else runs, or that others can join.
    Joined,
    Alone(Alone),
}

struct Alone {
    server: OwnServer,
    /// How long the game was played before this server.
    earlier: Duration,
    /// Those that the world had made then.
    first_step: u64,
}

impl Alone {
    fn new(server: OwnServer, earlier: Duration) -> Self {
        let first_step = server.borrow().world().steps();
        Self {
            server,
            earlier,
            first_step,
        }
    }

    /// Without the time in which the world stood still.
    fn played(&self) -> Duration {
        let server = self.server.borrow();
        let world = server.world();
        let steps = world.steps().saturating_sub(self.first_step);
        let seconds = steps as f64 * world.step_length().as_secs_f64();
        self.earlier + Duration::from_secs_f64(seconds)
    }
}

impl Shell {
    /// Starts what the options ask for, or else what the project begins with: its start
    /// menu or its first map. `on_renderer` runs when the renderer is ready.
    pub fn new(
        registry: &mut Registry,
        mut options: Options,
        on_renderer: impl Fn(Info) + 'static,
    ) -> Result<Self, Box<dyn Error>> {
        let saver = options.saves.take().map(Saver::new).transpose()?;
        let project = options.maps.project.as_ref();
        let start_menu = project.and_then(|project| project.settings.start_menu.clone());
        let names_game = options.is_trial
            || options.map.is_some()
            || options.connect.is_some()
            || options.local_server.is_some();
        let (mut client, games) = prepare(registry, options, on_renderer)?;
        let playing = if start_menu.is_some() && !names_game {
            Playing::Nothing
        } else {
            match games.first(&mut client)? {
                Some(server) => Playing::Alone(Alone::new(server, Duration::ZERO)),
                None => Playing::Joined,
            }
        };
        let mut shell = Self {
            client,
            games,
            playing,
            start_menu,
            saver,
            told: None,
        };
        if matches!(shell.playing, Playing::Nothing) {
            shell.open_start_menu();
        }
        Ok(shell)
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    pub fn client_mut(&mut self) -> &mut Client {
        &mut self.client
    }

    /// The last thing that the player should hear about, in plain words, such as why a
    /// saved game can't be loaded.
    pub fn take_told(&mut self) -> Option<String> {
        self.told.take()
    }

    /// The saved games of this project, the newest first, and those that can't be loaded
    /// last. This reads files, so don't call it for every frame.
    pub fn saves(&mut self) -> Vec<Listed> {
        self.finish_saving();
        let list = self.saver.as_ref().map(|saver| saver.folder().list());
        match list.transpose() {
            Ok(list) => list.unwrap_or_default(),
            Err(why) => {
                self.tell(format!("The saved games can't be listed: {why}."));
                Vec::new()
            }
        }
    }

    fn tell(&mut self, text: String) {
        tracing::warn!("{text}");
        self.told = Some(text);
    }

    /// No game runs now.
    fn open_start_menu(&mut self) {
        // The client can't show menus yet.
        tracing::info!(menu = self.start_menu.as_deref(), "back at the start menu");
    }

    fn carry_out(&mut self, window: &mut dyn Window, request: Request) -> AppResult<Flow> {
        match request {
            Request::Play(map) => {
                if let Err(why) = self.play(map.as_ref()) {
                    self.tell(format!("The game can't start: {why}."));
                }
            }
            Request::Join(server) => match self.games.join(&mut self.client, &server) {
                Ok(()) => self.playing = Playing::Joined,
                Err(why) => self.tell(format!("Joining the server failed: {why}.")),
            },
            Request::Leave if self.start_menu.is_some() => self.leave(),
            // Without a menu, there is nothing to go back to.
            Request::Leave | Request::Quit => return self.event(window, Event::CloseRequested),
            Request::Save(name) => self.save(name),
            Request::Load(name) => {
                self.load(name);
            }
            Request::Delete(name) => match &mut self.saver {
                Some(saver) => saver.delete(name),
                None => self.tell(format!("Nothing can be deleted: {NO_PLACE}.")),
            },
            for_client => tracing::debug!(?for_client, "the client has to do this"),
        }
        Ok(Flow::Continue)
    }

    fn play(&mut self, map: Option<&MapPath>) -> Result<(), Box<dyn Error>> {
        let map = map.map(|map| &**map);
        let server = self.games.play(&mut self.client, map, None)?;
        self.playing = Playing::Alone(Alone::new(server, Duration::ZERO));
        Ok(())
    }

    fn leave(&mut self) {
        self.client.leave();
        self.playing = Playing::Nothing;
        self.open_start_menu();
    }

    /// What scripts have asked for in the last step of the world.
    fn hear_asks(&mut self) {
        let Playing::Alone(game) = &self.playing else {
            return;
        };
        let mut asks = game.server.borrow_mut().take_asks();
        // The others end this world.
        asks.sort_by_key(|ask| !matches!(ask, Ask::Save(_)));
        for ask in asks {
            let has_ended = match ask {
                Ask::Save(name) => {
                    match ShortName::new(&name) {
                        Some(name) => self.save(name),
                        None => self.tell(format!("The game can't be saved as {name:?}.")),
                    }
                    false
                }
                Ask::Load(name) => match name.map(|name| ShortName::new(&name).ok_or(name)) {
                    None => self.load(None),
                    Some(Ok(name)) => self.load(Some(name)),
                    Some(Err(name)) => {
                        self.tell(format!("There is no saved game {name:?}."));
                        false
                    }
                },
                Ask::ChangeMap { map, place } => {
                    let changed = self.change_map(&map, place.as_deref());
                    if let Err(why) = &changed {
                        self.tell(format!("The game can't go on in {map:?}: {why}."));
                    }
                    changed.is_ok()
                }
            };
            if has_ended {
                return;
            }
        }
    }

    fn change_map(&mut self, map: &str, place: Option<&str>) -> Result<(), Box<dyn Error>> {
        let Playing::Alone(game) = &self.playing else {
            return Err(NOT_ALONE.into());
        };
        let traveler = game.server.borrow().traveler()?;
        let played = game.played();
        let arrive = |server: &mut Server| Ok(server.receive_traveler(traveler, place)?);
        let server = self
            .games
            .play_after(&mut self.client, Some(map), None, arrive)?;
        self.playing = Playing::Alone(Alone::new(server, played));
        Ok(())
    }

    fn save(&mut self, name: ShortName) {
        if let Err(why) = self.start_saving(name) {
            self.tell(format!("The game can't be saved: {why}."));
        }
    }

    /// The file is written beside the game. What goes wrong there is told later.
    fn start_saving(&mut self, name: ShortName) -> Result<(), Box<dyn Error>> {
        let game = match &self.playing {
            Playing::Nothing => return Err("no game is running".into()),
            Playing::Joined => return Err(NOT_ALONE.into()),
            Playing::Alone(game) => game,
        };
        let (Some(saver), Some(project)) = (&mut self.saver, &self.games.maps.project) else {
            return Err(NO_PLACE.into());
        };
        let server = game.server.borrow();
        let (map, map_checksum) = server.map();
        let info = saves::Info {
            project_version: project.settings.version.clone(),
            engine: saves::engine(),
            map: Line::new(map).ok_or("the name of its map is too long")?,
            map_checksum,
            saved: SystemTime::now(),
            played: game.played(),
            picture: None,
            values: kept(server.world().kept()),
        };
        let state = server.save()?;
        drop(server);
        // Before the map is loaded, there is nothing to see.
        let has_seen = self.client.placement().is_some();
        let seen = has_seen.then(|| self.client.capture()).flatten();
        let warn = |error: &_| tracing::warn!(%error, "a saved game gets no picture");
        let seen = seen.and_then(|seen| seen.inspect_err(warn).ok());
        saver.write(name, info, state, seen);
        Ok(())
    }

    /// Returns whether another game runs now. Otherwise the present one goes on.
    fn load(&mut self, name: Option<ShortName>) -> bool {
        self.finish_saving();
        let what = name.as_ref().map(|name| format!(" {:?}", &**name));
        let loaded = self.start_saved(name);
        if let Err(why) = &loaded {
            let what = what.unwrap_or_default();
            self.tell(format!("The saved game{what} can't be loaded: {why}."));
        }
        loaded.is_ok()
    }

    fn start_saved(&mut self, name: Option<ShortName>) -> Result<(), Box<dyn Error>> {
        if matches!(self.playing, Playing::Joined) {
            return Err(NOT_ALONE.into());
        }
        let (Some(saver), Some(project)) = (&self.saver, &self.games.maps.project) else {
            return Err(NO_PLACE.into());
        };
        let folder = saver.folder();
        let name = match name {
            Some(name) => name,
            None => folder.newest()?.ok_or(saves::Error::Missing)?.0,
        };
        let saves::Save { info, state } = folder.read(&name)?;
        if info.project_version != project.settings.version {
            tracing::warn!(
                saved = &*info.project_version,
                present = &*project.settings.version,
                "the game was saved by another version of the project"
            );
        }
        let restore = |server: &mut Server| {
            if server.map().1 != info.map_checksum {
                tracing::warn!(
                    map = &*info.map,
                    "the map has changed since the game was saved"
                );
            }
            for (name, value) in info.values {
                server.keep(&name, to_world(value))?;
            }
            Ok(server.restore(&state)?)
        };
        let map = Some(&*info.map);
        let server = self
            .games
            .play_after(&mut self.client, map, None, restore)?;
        self.playing = Playing::Alone(Alone::new(server, info.played));
        Ok(())
    }

    /// Waits until every saved game is on the disk.
    fn finish_saving(&mut self) {
        let problems = self.saver.as_mut().map(Saver::finish);
        for problem in problems.unwrap_or_default() {
            self.tell(problem);
        }
    }
}

const NOT_ALONE: &str = "this only works for someone who plays alone";
const NO_PLACE: &str = "there is no place for saved games";

fn kept(values: &BTreeMap<String, world::Value>) -> BTreeMap<ShortName, saves::Value> {
    let values = values.iter().filter_map(|(name, value)| {
        let value = match value.clone() {
            world::Value::Bool(value) => saves::Value::Bool(value),
            world::Value::Number(value) => saves::Value::Number(value),
            world::Value::Text(value) => saves::Value::Text(value),
            world::Value::Vector(value) => saves::Value::Vector(value.to_array()),
            // The world keeps none.
            world::Value::Entity(_) => return None,
        };
        Some((ShortName::new(name)?, value))
    });
    values.collect()
}

fn to_world(value: saves::Value) -> world::Value {
    match value {
        saves::Value::Bool(value) => world::Value::Bool(value),
        saves::Value::Number(value) => world::Value::Number(value),
        saves::Value::Text(value) => world::Value::Text(value),
        saves::Value::Vector(value) => world::Value::Vector(value.into()),
    }
}

impl App for Shell {
    fn start(&mut self, window: &mut dyn Window) -> AppResult<()> {
        self.client.start(window)
    }

    fn event(&mut self, window: &mut dyn Window, event: Event) -> AppResult<Flow> {
        let flow = self.client.event(window, event)?;
        if flow == Flow::Exit {
            // Not every system lets a program end by itself after this.
            self.finish_saving();
        }
        Ok(flow)
    }

    fn frame(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        match self.client.frame(window, now) {
            Ok(Flow::Continue) => {}
            Ok(Flow::Exit) => return Ok(Flow::Exit),
            Err(error) if self.start_menu.is_some() && error.is::<SessionError>() => {
                self.leave();
                self.tell(format!("The game has ended: {error}."));
            }
            Err(error) => return Err(error),
        }
        let problems = self.saver.as_mut().map(Saver::problems);
        for problem in problems.unwrap_or_default() {
            self.tell(problem);
        }
        self.hear_asks();
        for request in self.client.take_requests() {
            if self.carry_out(window, request)? == Flow::Exit {
                return Ok(Flow::Exit);
            }
        }
        Ok(Flow::Continue)
    }

    fn rest(&mut self, now: Duration) -> AppResult<Duration> {
        self.client.rest(now)
    }

    fn is_loading(&self) -> bool {
        self.client.is_loading()
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        // To log what goes wrong with the last ones.
        self.finish_saving();
    }
}
