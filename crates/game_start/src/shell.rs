// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::crash::Question;
use crate::password::{Entered, Prompt};
use crate::saver::Saver;
use crate::says::*;
use crate::servers;
use crate::visits::{Visit, Visits, in_words};
use crate::{Games, Options, OwnServer, prepare};
use diagnostics::Messages;
use game_client::Client;
use game_client::session::SessionError;
use game_server::Server;
use game_shared::protocol::Refusal;
use modules::Registry;
use net_api::limit::{Allowance, Rate};
use platform_api::{App, AppResult, ControllerButton, Event, Flow, Key, Window};
use project::{Line, MapPath, ShortName};
use render_api::{Image, Info};
use requests::Request;
use saves::Listed;
use server_list::ServerList;
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::fs::File;
use std::rc::Rc;
use std::time::{Duration, SystemTime};
use texts::Text;
use world::Ask;

/// The game as a program runs it: a client, and whatever the game asks for with keys,
/// menus and scripts. It starts one game after another, saves and loads.
/// Maps to which a server can send the player on. Each closes the menus, so more could keep
/// someone from leaving.
const NEXT_MAPS: Rate = Rate {
    burst: 10.0,
    per_second: 0.2,
};

pub struct Shell {
    client: Client,
    games: Games,
    playing: Playing,
    /// `None` if the game doesn't have one. The program then ends with its game.
    start_menu: Option<ShortName>,
    /// `None` if there is no place for saved games.
    saver: Option<Saver>,
    /// The last text for the player, for tests.
    told: Option<String>,
    /// The menus may show other saved games than there are.
    has_new_saves: bool,
    on_renderer: Rc<dyn Fn(Info)>,
    /// For the console of the player's own game.
    messages: Option<Messages>,
    visits: Option<Visits>,
    /// Those that the player knows from their own game, also while visiting another.
    servers: ServerList,
    /// The player has to answer it before anything else.
    crash: Option<Question>,
    /// What the options ask for, after that question.
    first: Option<Remote>,
    /// Gets the game of a server that the player doesn't have.
    visit: Option<Visit>,
    /// The player has to enter the password of the server.
    prompt: Option<Prompt>,
    /// The game came from a server, and the player's own waits.
    is_visiting: bool,
}

enum Playing {
    Nothing,
    /// On a server that somebody else runs, or that others can join.
    Joined(Remote),
    Alone(Alone),
}

struct Remote {
    /// As the player wrote it. `None` for [`Options::local_server`].
    server: Option<String>,
    /// Empty until the server asks for it. It goes to no other server, and is stored
    /// nowhere.
    password: String,
    next_maps: Allowance,
    /// It is in the list of servers.
    is_remembered: bool,
}

impl Remote {
    fn new(server: Option<String>, password: String) -> Self {
        Self {
            server,
            password,
            next_maps: Allowance::new(NEXT_MAPS, Duration::ZERO),
            is_remembered: false,
        }
    }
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
        options: Options,
        on_renderer: impl Fn(Info) + 'static,
    ) -> Result<Self, Box<dyn Error>> {
        Self::build(registry, options, Rc::new(on_renderer))
    }

    fn build(
        registry: &mut Registry,
        mut options: Options,
        on_renderer: Rc<dyn Fn(Info)>,
    ) -> Result<Self, Box<dyn Error>> {
        let visits = options.visits.take();
        let remote = Remote::new(options.connect.clone(), options.password.clone());
        let messages = options.messages.clone();
        // Without a project, they belong to no game.
        let folder = options.player_folder().or(options.user_folder.clone());
        let servers = ServerList::open(folder.as_deref());
        let saver = options.saves.take().map(Saver::new).transpose()?;
        let project = options.maps.project.as_ref();
        let is_asked = !options.is_trial
            && project.is_none_or(|project| project.settings.crash_question != Some(false));
        let crash = options.untold_crash.take();
        let crash = crash.inspect(|crash| {
            tracing::warn!(report = &*crash.report, "the game crashed earlier");
        });
        let crash = crash.filter(|_| is_asked).map(Question::new);
        let start_menu = project.and_then(|project| project.settings.start_menu.clone());
        let names_game = options.is_trial
            || options.map.is_some()
            || options.connect.is_some()
            || options.replay.is_some()
            || options.local_server.is_some();
        let (mut client, games) = prepare(registry, options, {
            let on_renderer = on_renderer.clone();
            move |info| on_renderer(info)
        })?;
        let is_open = start_menu.is_some() && !names_game && client.open_start_menu();
        if let Some(question) = &crash {
            client.show_notice(Some(question.notice()));
        }
        let mut shell = Self {
            client,
            games,
            playing: Playing::Nothing,
            start_menu,
            saver,
            told: None,
            has_new_saves: true,
            on_renderer,
            messages,
            visits,
            servers,
            crash,
            first: (!is_open).then_some(remote),
            visit: None,
            prompt: None,
            is_visiting: false,
        };
        if shell.crash.is_none() {
            shell.start_first()?;
        }
        // Its first button may only be there with a saved game, and gets the focus then.
        shell.show_saves();
        Ok(shell)
    }

    /// Starts what the options ask for, if it was not done yet.
    fn start_first(&mut self) -> Result<(), Box<dyn Error>> {
        if let Some(remote) = self.first.take() {
            self.playing = match self.games.first(&mut self.client)? {
                Some(server) => Playing::Alone(Alone::new(server, Duration::ZERO)),
                None => Playing::Joined(remote),
            };
        }
        Ok(())
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    pub fn client_mut(&mut self) -> &mut Client {
        &mut self.client
    }

    /// The last thing that the player was told, in plain words, such as why a saved game
    /// can't be loaded.
    pub fn take_told(&mut self) -> Option<String> {
        self.told.take()
    }

    /// What the player has to answer before the game goes on, in plain words: whether to
    /// download something, the password of a server, or whether to show a crash report.
    pub fn question(&self) -> Option<String> {
        if let Some(question) = &self.crash {
            return Some(in_words(&question.notice()));
        }
        match &self.prompt {
            Some(prompt) => Some(in_words(&prompt.notice())),
            None => self.visit.as_ref()?.question(),
        }
    }

    /// The saved games of this project, the newest first, and those that can't be loaded
    /// last. This reads files, so don't call it for every frame.
    pub fn saves(&mut self) -> Vec<Listed> {
        self.finish_saving();
        let list = self.saver.as_ref().map(|saver| saver.folder().list());
        match list.transpose() {
            Ok(list) => list.unwrap_or_default(),
            Err(why) => {
                self.tell(failed(CANT_LIST, why));
                Vec::new()
            }
        }
    }

    fn tell(&mut self, text: Text) {
        tracing::warn!("{text}");
        self.told = Some(text.to_string());
        self.client.tell(text);
    }

    /// Gives the menus the saved games that there are now, once one of them is open.
    fn show_saves(&mut self) {
        let is_done = self.saver.as_ref().is_none_or(Saver::is_done);
        if !self.has_new_saves || !is_done || !self.client.has_menu() {
            return;
        }
        self.has_new_saves = false;
        let mut pictures = Vec::new();
        let mut save = |Listed { name, info }: Listed| {
            let (time, map) = match info {
                Ok(info) => {
                    pictures.extend(info.picture.map(|picture| (name.clone(), picture)));
                    (ago(info.saved), info.map.to_string())
                }
                Err(why) => (why.to_string().into(), String::new()),
            };
            menus::Save {
                label: name.to_string(),
                name,
                time,
                map,
                picture: None,
            }
        };
        let saves = self.saves().into_iter().map(&mut save).collect();
        self.client.set_saves(saves);
        for (name, picture) in pictures {
            self.client.set_save_picture(name, to_image(&picture));
        }
    }

    fn carry_out(&mut self, window: &mut dyn Window, request: Request) -> AppResult<Flow> {
        match request {
            // The menus are those of a stranger.
            Request::Play(_) if self.is_visiting => self.tell(failed(CANT_START, NOT_VISITING)),
            Request::Join(_) if self.is_visiting => self.tell(failed(CANT_JOIN, NOT_VISITING)),
            // A script of a stranger may have asked, and must not end the player's program.
            Request::Leave | Request::Quit if self.goes_home() => self.go_home(window)?,
            Request::Play(map) => {
                if let Err(why) = self.play(map.as_ref()) {
                    self.tell(failed(CANT_START, why));
                }
            }
            Request::Join(server) => match self.games.join(&mut self.client, &server) {
                Ok(()) => {
                    self.playing = Playing::Joined(Remote::new(Some(server), String::new()));
                }
                Err(why) => self.tell(failed(CANT_JOIN, why)),
            },
            Request::Leave if self.leave() => {}
            // Without a menu, there is nothing to go back to.
            Request::Leave | Request::Quit => return self.event(window, Event::CloseRequested),
            Request::Save(name) => {
                self.save(name);
            }
            Request::Load(name) => {
                self.load(name);
            }
            Request::Delete(name) => match &mut self.saver {
                Some(saver) => {
                    saver.delete(name);
                    self.has_new_saves = true;
                }
                None => self.tell(failed(CANT_DELETE, NO_PLACE).with("name", &*name)),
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

    /// Ends the game but not the program. Returns `false` if there is no menu to go back
    /// to.
    fn leave(&mut self) -> bool {
        if self.start_menu.is_none() {
            return false;
        }
        self.client.leave();
        self.playing = Playing::Nothing;
        self.finish_saving();
        let is_open = self.client.open_start_menu();
        self.show_saves();
        is_open
    }

    /// Whether the player's own game has a menu to go back to from that of a server.
    fn goes_home(&self) -> bool {
        self.is_visiting && self.visits.as_ref().is_some_and(|visits| visits.has_menu)
    }

    /// Opens the start menu of the player's own game again.
    fn go_home(&mut self, window: &mut dyn Window) -> AppResult<()> {
        let visits = self.visits.as_ref().ok_or(NOT_PLAYING)?;
        let options = Options {
            connect: None,
            map: None,
            replay: None,
            messages: self.messages.clone(),
            ..(visits.home)()?
        };
        let mut registry = (visits.assemble)()?;
        let home = Self::build(&mut registry, options, self.on_renderer.clone())?;
        self.turn_into(home, window)
    }

    /// Plays the game that a server gave, on that server.
    fn go_visiting(&mut self, window: &mut dyn Window, content: File) -> AppResult<()> {
        let visits = self.visits.as_ref().ok_or(NOT_PLAYING)?;
        let server = self.visit.as_ref().ok_or(NOT_PLAYING)?.server().clone();
        let password = match &self.playing {
            Playing::Joined(remote) => remote.password.clone(),
            _ => String::new(),
        };
        let mut registry = (visits.assemble)()?;
        // The next game reads them.
        self.client.settings_mut().save();
        let user_folder = self.games.user_folder.as_deref();
        let options = visits.options(&mut registry, content, server, password, user_folder)?;
        let mut shell = Self::build(&mut registry, options, self.on_renderer.clone())?;
        let past = self.visit.as_mut().and_then(Visit::take_past);
        shell.client.go_on_from(past);
        // Leaving leads home, and not to a menu of this game.
        shell.start_menu = None;
        shell.is_visiting = true;
        if self.visits.as_ref().is_some_and(|visits| visits.has_menu) {
            // This works also if the game has no menu for it.
            shell.client.end_on_escape();
        }
        self.turn_into(shell, window)
    }

    fn turn_into(&mut self, mut other: Self, window: &mut dyn Window) -> AppResult<()> {
        other.visits = self.visits.take();
        other.servers = std::mem::take(&mut self.servers);
        other.messages = self.messages.take();
        other.client.follow(&self.client);
        // This drops the old one first, so the window is free for another renderer.
        *self = other;
        self.client.start(window)
    }

    /// The game has ended, because of this. The player gets back to a menu if there is
    /// one.
    fn end(&mut self, window: &mut dyn Window, why: Box<dyn Error>) -> AppResult<Flow> {
        tracing::info!(%why, "the game has ended");
        self.stop_asking();
        if self.goes_home() {
            self.go_home(window)?;
        } else if !self.leave() {
            return Err(why);
        }
        self.tell(failed(HAS_ENDED, why));
        Ok(Flow::Continue)
    }

    fn stop_asking(&mut self) {
        self.visit = None;
        self.prompt = None;
        self.client.show_notice(None);
    }

    /// Joins the server again after it ended the game with this, if that helps.
    fn go_on(&mut self, why: SessionError, now: Duration) -> Result<(), Box<dyn Error>> {
        let Playing::Joined(remote) = &mut self.playing else {
            return Err(why.into());
        };
        let was_wrong = match why {
            SessionError::NextMap if !remote.next_maps.take(NEXT_MAPS, now) => {
                return Err(TOO_MANY_MAPS.into());
            }
            SessionError::NextMap => None,
            SessionError::Refused(Refusal::Password) => Some(false),
            SessionError::Refused(Refusal::WrongPassword) => Some(true),
            _ => return self.start_visit(why),
        };
        let Some(contact) = self.client.take_contact() else {
            return Err(why.into());
        };
        match was_wrong {
            None => {
                let password = remote.password.clone();
                self.games.enter(&mut self.client, contact, password, None)
            }
            Some(was_wrong) => {
                let server = remote.server.as_deref();
                self.prompt = Some(Prompt::new(server, was_wrong, contact));
                self.client.leave();
                Ok(())
            }
        }
    }

    /// Shows the question for the password, and joins with the answer.
    fn follow_prompt(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<()> {
        let Some(prompt) = &mut self.prompt else {
            return Ok(());
        };
        prompt.show(now);
        let notice = prompt.notice();
        self.client.show_notice(Some(notice));
        let entered = self.prompt.take_if(|prompt| prompt.is_entered());
        let (Some(prompt), Playing::Joined(remote)) = (entered, &mut self.playing) else {
            return Ok(());
        };
        let Entered { password, contact } = prompt.finish(now);
        remote.password.clone_from(&password);
        let client = &mut self.client;
        let joined = match (contact, &remote.server) {
            (Some(contact), _) => self.games.enter(client, contact, password, None),
            (None, Some(server)) => self.games.join_with(client, server, password),
            (None, None) => Err(SessionError::Lost.into()),
        };
        if let Err(why) = joined {
            self.end(window, why)?;
        }
        Ok(())
    }

    /// Asks the server for its game, if the map is the only problem.
    fn start_visit(&mut self, why: SessionError) -> Result<(), Box<dyn Error>> {
        let has_no_map = matches!(why, SessionError::Map(_) | SessionError::OtherMap(_));
        let Playing::Joined(Remote {
            server: Some(server),
            ..
        }) = &self.playing
        else {
            return Err(why.into());
        };
        if self.is_visiting || self.visits.is_none() {
            return Err(why.into());
        }
        if !has_no_map {
            return Err(why.into());
        }
        self.visit = Some(Visit::new(
            &self.games,
            server.clone(),
            why,
            self.client.past(),
        )?);
        self.client.leave();
        Ok(())
    }

    fn follow_visit(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        let (Some(visit), Some(visits)) = (&mut self.visit, &self.visits) else {
            return Ok(Flow::Continue);
        };
        match visit.update(&self.games, &visits.downloads, now) {
            Ok(None) => {
                self.client.show_notice(Some(visit.notice()));
                Ok(Flow::Continue)
            }
            Ok(Some(content)) => {
                let started = self.go_visiting(window, content);
                match started {
                    Err(why) if !self.is_visiting => self.end(window, why),
                    started => started.map(|()| Flow::Continue),
                }
            }
            Err(why) => self.end(window, why),
        }
    }

    /// What the player answers while nothing but a notice is there. `None` if the event is
    /// for somebody else.
    fn answer(&mut self, window: &mut dyn Window, event: Event) -> AppResult<Option<Flow>> {
        if let Some(question) = &self.crash {
            let Some(wants_folder) = question.answer(event) else {
                return Ok(None);
            };
            self.client.show_notice(None);
            let question = self.crash.take().filter(|_| wants_folder);
            if let Some(question) = question {
                question.show_folder();
            }
            self.start_first()?;
            return Ok(Some(Flow::Continue));
        }
        if let Some(prompt) = &mut self.prompt {
            if prompt.edit(window, event) {
                return Ok(Some(Flow::Continue));
            }
        } else if self.visit.is_none() {
            return Ok(None);
        }
        match event {
            Event::Key {
                key: Key::Enter | Key::NumpadEnter,
                pressed: true,
            }
            | Event::Controller {
                button: ControllerButton::South,
                pressed: true,
            } => {
                if let Some(prompt) = &mut self.prompt {
                    prompt.enter();
                } else if let Some(visit) = &mut self.visit {
                    visit.accept();
                }
            }
            Event::Key {
                key: Key::Escape,
                pressed: true,
            }
            | Event::Controller {
                button: ControllerButton::East,
                pressed: true,
            } => {
                self.stop_asking();
                if self.goes_home() {
                    self.go_home(window)?;
                } else if !self.leave() {
                    // Without a menu, nothing is left to do.
                    return Ok(Some(Flow::Exit));
                }
            }
            _ => return Ok(None),
        }
        Ok(Some(Flow::Continue))
    }

    /// Shows servers in menus, and remembers the one where the player is now.
    fn follow_servers(&mut self, now: Duration) {
        if let Playing::Joined(remote) = &mut self.playing
            && !remote.is_remembered
            && let Some(address) = &remote.server
            && let Some(session) = self.client.session()
            && session.map_name().is_some()
        {
            let name = session.server_name().unwrap_or_default().to_string();
            self.servers.remember(address, &name);
            remote.is_remembered = true;
        }
        // The menus of a stranger must not look around in the network of the player.
        if !self.is_visiting {
            let (network, game) = (self.games.online.as_ref().ok(), self.games.maps.title());
            servers::follow(&mut self.servers, &mut self.client, network, game, now);
        }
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
                        Some(name) => {
                            self.save(name);
                        }
                        None => self.tell(failed(CANT_SAVE_AS, WRONG_NAME).with("name", name)),
                    }
                    false
                }
                Ask::Load(name) => match name.map(|name| ShortName::new(&name).ok_or(name)) {
                    None => self.load(None),
                    Some(Ok(name)) => self.load(Some(name)),
                    Some(Err(name)) => {
                        self.tell(failed(CANT_LOAD_NAME, saves::Error::Missing).with("name", name));
                        false
                    }
                },
                Ask::ChangeMap { map, place } => {
                    let changed = self.change_map(&map, place.as_deref());
                    if let Err(why) = &changed {
                        self.tell(failed(CANT_CHANGE_MAP, why).with("map", &map));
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
        let (before, past) = (Rc::clone(&game.server), self.client.past());
        let arrive = |server: &mut Server| {
            server.receive_traveler(traveler, place)?;
            server.expect_players_of(&before.borrow());
            Ok(())
        };
        let server = self
            .games
            .play_after(&mut self.client, Some(map), None, arrive)?;
        self.client.go_on_from(past);
        self.playing = Playing::Alone(Alone::new(server, played));
        Ok(())
    }

    /// Returns whether the file is on its way.
    fn save(&mut self, name: ShortName) -> bool {
        let started = self.start_saving(name);
        if let Err(why) = &started {
            self.tell(failed(CANT_SAVE, why));
        }
        started.is_ok()
    }

    /// The file is written beside the game. What goes wrong there is told later.
    fn start_saving(&mut self, name: ShortName) -> Result<(), Box<dyn Error>> {
        let game = match &self.playing {
            Playing::Nothing => return Err(NOT_PLAYING.into()),
            Playing::Joined(_) => return Err(NOT_ALONE.into()),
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
        let seen = self.client.capture_game();
        let warn = |error: &_| tracing::warn!(%error, "a saved game gets no picture");
        let seen = seen.and_then(|seen| seen.inspect_err(warn).ok());
        saver.write(name, info, state, seen);
        self.has_new_saves = true;
        Ok(())
    }

    /// Returns whether another game runs now. Otherwise the present one goes on.
    fn load(&mut self, name: Option<ShortName>) -> bool {
        self.finish_saving();
        let loaded = self.start_saved(name.clone());
        if let Err(why) = &loaded {
            self.tell(match name {
                Some(name) => failed(CANT_LOAD_NAME, why).with("name", &*name),
                None => failed(CANT_LOAD, why),
            });
        }
        loaded.is_ok()
    }

    fn start_saved(&mut self, name: Option<ShortName>) -> Result<(), Box<dyn Error>> {
        if matches!(self.playing, Playing::Joined(_)) {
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

    /// Waits until every saved game is on the disk. Returns whether all of them are.
    fn finish_saving(&mut self) -> bool {
        let problems = self.saver.as_mut().map(Saver::finish).unwrap_or_default();
        let is_done = problems.is_empty();
        for problem in problems {
            self.tell(problem);
        }
        is_done
    }
}

/// `text` has the changing part `why`.
pub fn failed(text: &'static str, why: impl fmt::Display) -> Text {
    Text::new(text).with_text("why", why.to_string())
}

/// How long ago that was, as a person says it.
fn ago(time: SystemTime) -> Text {
    let minutes = time.elapsed().unwrap_or_default().as_secs() / 60;
    let (count, one, more) = match minutes {
        0 => return JUST_NOW.into(),
        1..60 => (minutes, MINUTE_AGO, MINUTES_AGO),
        60..1440 => (minutes / 60, HOUR_AGO, HOURS_AGO),
        _ => (minutes / 1440, DAY_AGO, DAYS_AGO),
    };
    Text::new(if count == 1 { one } else { more }).with("count", count)
}

fn to_image(picture: &saves::Picture) -> Image {
    let (pixels, _) = picture.pixels.as_chunks::<3>();
    Image {
        width: picture.width,
        height: picture.height,
        rgba: pixels
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect(),
    }
}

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
        let answered = self.answer(window, event)?;
        if answered == Some(Flow::Continue) {
            return Ok(Flow::Continue);
        }
        let event = match answered {
            Some(Flow::Exit) => Event::CloseRequested,
            _ => event,
        };
        let flow = self.client.event(window, event)?;
        if flow == Flow::Exit && event != Event::CloseRequested && self.goes_home() {
            self.go_home(window)?;
            return Ok(Flow::Continue);
        }
        if flow == Flow::Exit {
            // Not every system lets a program end by itself after this.
            self.finish_saving();
        }
        Ok(flow)
    }

    fn frame(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        let result = self.client.frame(window, now);
        self.follow(window, result, now)
    }

    fn unseen(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        let result = self.client.unseen(window, now);
        self.follow(window, result, now)
    }

    fn rest(&mut self, now: Duration) -> AppResult<Duration> {
        self.client.rest(now)
    }

    fn is_loading(&self) -> bool {
        self.client.is_loading()
    }
}

impl Shell {
    /// Does what the client can't do itself, after it did its part.
    fn follow(
        &mut self,
        window: &mut dyn Window,
        result: AppResult<Flow>,
        now: Duration,
    ) -> AppResult<Flow> {
        match result {
            Ok(Flow::Continue) => {}
            Ok(Flow::Exit) => return Ok(Flow::Exit),
            Err(error) => {
                let why = *error.downcast::<SessionError>()?;
                if let Err(why) = self.go_on(why, now) {
                    self.end(window, why)?;
                }
            }
        }
        if let Some(question) = &mut self.crash {
            question.show(now);
        }
        if self.follow_visit(window, now)? == Flow::Exit {
            return Ok(Flow::Exit);
        }
        self.follow_prompt(window, now)?;
        let problems = self.saver.as_mut().map(Saver::problems);
        for problem in problems.unwrap_or_default() {
            self.tell(problem);
        }
        self.show_saves();
        self.follow_servers(now);
        self.hear_asks();
        let mut requests = self.client.take_requests().into_iter().peekable();
        while let Some(request) = requests.next() {
            let is_last = requests.peek().is_none() && !self.client.has_requests();
            if let (Request::Save(name), false) = (&request, is_last) {
                // What comes next may end the game, so the save has to be there first.
                if !self.save(name.clone()) || !self.finish_saving() {
                    self.client.forget_requests();
                    break;
                }
            } else {
                let was_visiting = self.is_visiting;
                if self.carry_out(window, request)? == Flow::Exit {
                    return Ok(Flow::Exit);
                }
                if self.is_visiting != was_visiting {
                    // The rest is from the game of a server, and must not reach the
                    // player's own.
                    break;
                }
            }
        }
        Ok(Flow::Continue)
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        // To log what goes wrong with the last ones.
        self.finish_saving();
    }
}
