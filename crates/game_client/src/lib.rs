// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The player's side of the game: input, the connection to a server, and the
//! picture. One window can play one game after another. It only knows interfaces; the
//! program hands it the modules.

mod air;
mod bodies;
pub mod burst;
mod cameras;
pub mod carried_lights;
mod changing_light;
mod choices;
mod console;
mod control;
pub mod effects;
pub mod flights;
pub mod fonts;
mod glide;
pub mod hands;
mod health;
pub mod invisible;
pub mod item_file;
pub mod items;
mod keys;
pub mod loading;
pub mod marks;
pub mod model;
pub mod movers;
mod moving_lights;
mod neighbors;
mod network;
mod news;
pub mod ongoing;
pub mod outlines;
mod panel;
mod performance;
mod pictures;
pub mod pieces;
mod props;
pub mod scene;
pub mod screens;
pub mod session;
mod shapes;
mod sharing;
mod showing;
mod sky;
mod sounds;
mod talk;
mod text_blocks;
pub mod transfer;
mod turning;
pub mod versions;
pub mod view;
pub mod views;
mod watching;
mod water;
pub mod wireframe;

use crate::fonts::Fonts;
use ::console::Console;
use animations::Ground;
use assets::Assets;
use audio_api::{Audio, MusicFormats};
use camera_api::{Aim, Cameras, Placement, Player};
use cameras::Chosen;
use choices::Choices;
use content::Mistakes;
use controls::{Does, PlayerControls, Refused};
use effects::Effects;
use flights::Shown;
use glam::{Vec3, vec2};
use hands::Hands;
use invisible::Moment;
use item_scripts::ItemScripts;
use keys::Keys;
use loading::Loading;
use map_api::Map;
use measurements::Recorder;
use menus::{Did, Heard, Menu, Save, State};
use net_api::slow::Faults;
use physics_api::Command;
use pieces::Pieces;
use platform_api::*;
use project::{Play, ShortName};
use render_api::{Frame, Image, RenderError, Renderer, Target};
use requests::Request;
use scene::{Figure, Scene};
use screens::{Known, Screens};
use session::{Contact, Past, Session, SessionError};
use settings::{Settings, name};
use showing::{InGame, Showing};
use sounds::Sounds;
use std::collections::{BTreeMap, VecDeque};
use std::error::Error;
use std::f32::consts::{PI, TAU};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use texts::{Text, Texts};
use ui::Ui;
use versions::LastVersions;
use view::View;
use view_scripts::ViewScripts;
use views::{DebugView, Shows};
use watching::Watching;
use wireframe::Wireframe;
use world::PlayerName;

pub use keys::{OwnActions, pressed_key};
pub use performance::SaveReport;
pub use sounds::{open_music, own_sounds};
pub use views::{Notice, crosshair};
pub use watching::{Replayed, Seen};

/// Straight up would leave "forward" undefined.
const MAX_PITCH: f32 = 89.0 * PI / 180.0;
/// Goes through the debug views.
const DEBUG_KEY: Key = Key::Function(3);
/// Nobody asks for more between two frames.
const MAX_REQUESTS: usize = 64;
const NO_ACTION: &str = "The game has no such action.";
const FIXED_KEYS: &str = "The keys of \"{action}\" can't be changed.";
/// All that the client itself says, for whoever translates a game.
pub const OWN_TEXTS: [&str; 4] = [views::LOADING, NO_ACTION, FIXED_KEYS, WRONG_ADDRESS];
const WRONG_ADDRESS: &str = "This is not the address of a server.";
const RUN: i8 = 127;
const WALK: i8 = 50;

pub type OpenRenderer = Box<dyn Fn(Target) -> Result<Box<dyn Renderer>, RenderError>>;
/// Finds a map by the name a server gives, with its `game_shared::checksum`.
/// Nothing is sent before it returns, so it must not take seconds.
pub type LoadMap = Box<dyn Fn(&str) -> Result<(Map, u64), Box<dyn Error>>>;
/// Something to run along with the client, such as a server for playing alone. Returns when
/// its next tick is due, so that both have theirs together.
pub type Companion = Box<dyn FnMut(Duration) -> Option<Duration>>;
/// Loads the scripts that run in this client while a map is open, by the name a server
/// gives. The connection waits meanwhile, so it must not take many seconds.
pub type LoadViewScripts = Box<dyn Fn(&str) -> ViewScripts>;
/// Tells which scripts there are for a map, once they have changed.
pub type FollowScripts = Box<dyn FnMut(&str) -> Option<ScriptFiles>>;

/// The names and texts of all scripts that run in a client.
pub struct ScriptFiles {
    pub views: Vec<(String, String)>,
    pub items: Vec<(String, String)>,
    /// Files that can't be read.
    pub unread: Vec<project::Error>,
}

/// Loads the keys for a map, by the name a server gives, or those for all maps.
pub type LoadControls = Box<dyn Fn(Option<&str>) -> PlayerControls>;

/// Loads the menus of the game, by name. This happens again whenever the first one opens,
/// so that a change of their files shows.
pub type LoadMenus = Box<dyn Fn() -> BTreeMap<String, Menu>>;
/// Loads the translations of the game, as often as the menus.
pub type LoadTexts = Box<dyn Fn() -> Texts>;
/// The names of the maps of the game.
pub type ListMaps = Box<dyn Fn() -> Vec<String>>;
/// Says what the game chose for a map, by the name a server gives, or for all maps.
pub type LoadPlay = Box<dyn Fn(Option<&str>) -> Play>;

/// What stays the same from one game to the next.
pub struct Config {
    /// What the window is called.
    pub title: String,
    pub physics: physics_api::Backend,
    pub load_map: LoadMap,
    /// The materials and textures of maps, the fonts and the sounds.
    pub assets: Assets,
    pub open_renderer: OpenRenderer,
    pub audio: Box<dyn Audio>,
    /// The types of files that music can have.
    pub music: MusicFormats,
    pub settings: Settings,
    pub load_view_scripts: LoadViewScripts,
    pub load_controls: LoadControls,
    pub load_menus: LoadMenus,
    pub load_texts: LoadTexts,
    /// See [`Client::open_start_menu`].
    pub start_menu: Option<ShortName>,
    pub load_play: LoadPlay,
    /// Without it, nothing stores what the performance view measured.
    pub save_report: Option<SaveReport>,
    /// Without it, the player can't open one.
    pub console: Option<Console>,
    pub list_maps: ListMaps,
    /// Those that the player can choose from. The first game starts with the first.
    pub cameras: Cameras,
    /// The debugging views that can be shown where the server allows cheats.
    pub views: debug_shapes::Views,
}

/// To the server of a game to join.
pub struct Connection {
    pub contact: Contact,
    /// See [`Session::set_password`].
    pub password: String,
    pub companion: Option<Companion>,
    /// The scripts of the project's items, for this game only. See [`Session::set_item_scripts`].
    pub item_scripts: ItemScripts,
}

/// Everything that ends with a game.
struct Present {
    session: Session,
    companion: Option<Companion>,
    view_scripts: ViewScripts,
    /// What the game chose for this map.
    play: Play,
    loading: Option<Loading>,
    scene: Option<Scene>,
    /// What the last frame showed of its models.
    versions: LastVersions,
    pieces: Pieces,
    flights: Shown,
    effects: Effects,
    hands: Hands,
    showing: InGame,
    /// If this is a recorded game.
    watching: Option<Watching>,
}

pub struct Client {
    title: String,
    physics: physics_api::Backend,
    load_map: Rc<LoadMap>,
    load_view_scripts: LoadViewScripts,
    follow_scripts: Option<FollowScripts>,
    script_mistakes: Mistakes,
    load_controls: LoadControls,
    load_play: LoadPlay,
    save_report: Option<SaveReport>,
    console: Option<console::Shown>,
    start_menu: Option<ShortName>,
    game: Option<Present>,
    /// See [`Client::set_faults`].
    faults: Faults,
    clock: Clock,
    /// The window has not been told yet that a game began or ended.
    is_new: bool,
    assets: Arc<Assets>,
    open_renderer: OpenRenderer,
    renderer: Option<Box<dyn Renderer>>,
    sounds: Sounds,
    /// Of the picture, in pixels.
    size: [u32; 2],
    ui: Ui,
    fonts: Fonts,
    debug_view: DebugView,
    showing: Showing,
    recorder: Recorder,
    is_measured: bool,
    camera: Chosen,
    keys: Keys,
    screens: Screens,
    notice: Option<Notice>,
    /// What was typed in the game last.
    typed: Option<char>,
    /// The last key that was pressed in the game, with what it types, until it is up. It can
    /// have opened a menu, and what it types repeats.
    opener: Option<(Key, char)>,
    /// Whether a menu was open when the window heard of it last.
    has_menu: bool,
    /// What the player saw of the game before a menu or the console covered it, until they see the game
    /// again.
    seen_before_menus: Option<Image>,
    /// What the game asked for, in this order.
    asked: VecDeque<Request>,
    /// See [`Client::take_favored`].
    favored: Vec<(String, bool)>,
    looking: bool,
    /// The person went to another window, and has pressed nothing in this one since.
    is_away: bool,
    /// See [`Client::end_on_escape`].
    is_trial: bool,
    chosen: Choices,
    yaw: f32,
    pitch: f32,
    /// Where it was last in the window.
    pointer: Option<Event>,
}

/// The time of the games, which stands still during a pause, also while nobody sees the
/// window of someone who plays alone. So nothing in them notices one. It also does while
/// the map is loading, if the server is inside this program: the world then waits for
/// whoever plays alone.
#[derive(Clone, Default)]
struct Clock {
    time: Duration,
    /// By the clock of the platform.
    last: Duration,
}

impl Clock {
    /// With a `pace` of 1, it goes as fast as the one of the platform. `is_own` says that the
    /// server is inside this program, so the game can wait for it.
    fn follow(&mut self, now: Duration, pace: f32, is_own: bool) -> Duration {
        /// Without a frame for this long, the whole program stood still, as when the
        /// computer sleeps.
        const FREEZE: Duration = Duration::from_secs(1);
        /// What counts of that, so that a very slow computer still gets on.
        const AFTER_FREEZE: Duration = Duration::from_millis(16);
        let mut passed = now.saturating_sub(std::mem::replace(&mut self.last, now));
        if is_own && passed > FREEZE {
            passed = AFTER_FREEZE;
        }
        self.time += match pace {
            1.0 => passed,
            _ => passed.mul_f32(pace),
        };
        self.time
    }
}

impl Client {
    /// Without a game, the window stays black until [`Client::join`] or
    /// [`Client::open_start_menu`].
    pub fn new(config: Config) -> Result<Self, Box<dyn Error>> {
        let mut fonts = Fonts::new(&config.assets);
        let mut ui = Ui::new();
        fonts.refresh(&mut ui);
        let mut sounds = Sounds::new(config.audio, config.music, &config.assets)?;
        let chosen = Choices::new(config.settings, config.load_texts, &mut sounds);
        Ok(Self {
            title: config.title,
            physics: config.physics,
            load_map: Rc::new(config.load_map),
            load_view_scripts: config.load_view_scripts,
            follow_scripts: None,
            script_mistakes: Mistakes::default(),
            keys: Keys::new((config.load_controls)(None)),
            load_controls: config.load_controls,
            load_play: config.load_play,
            save_report: config.save_report,
            console: config
                .console
                .map(|c| console::Shown::new(c, config.list_maps)),
            start_menu: config.start_menu,
            screens: Screens::new(config.load_menus),
            notice: None,
            typed: None,
            opener: None,
            has_menu: false,
            seen_before_menus: None,
            asked: VecDeque::new(),
            favored: Vec::new(),
            game: None,
            faults: Faults::default(),
            clock: Clock::default(),
            is_new: true,
            sounds,
            assets: Arc::new(config.assets),
            open_renderer: config.open_renderer,
            renderer: None,
            size: [1; 2],
            ui,
            fonts,
            debug_view: DebugView::default(),
            showing: Showing::new(config.views),
            recorder: Recorder::default(),
            is_measured: false,
            camera: Chosen::new(&config.cameras),
            looking: false,
            is_away: false,
            is_trial: false,
            chosen,
            yaw: 0.0,
            pitch: 0.0,
            pointer: None,
        })
    }

    /// Takes the window over from another client, which knows what the person did in it.
    pub fn follow(&mut self, before: &Self) {
        self.is_away = before.is_away;
        self.pointer = before.pointer;
        // What the player goes on with has times by it.
        self.clock = before.clock.clone();
        self.set_faults(before.faults);
        self.showing.follow(&before.showing);
        if let Some(pointer) = &self.pointer {
            self.ui.event(pointer);
        }
    }

    /// Starts to join a game, instead of the present one, and closes all menus. What the
    /// player holds down and the camera they chose stay. After an error, everything goes
    /// on as before.
    ///
    /// Later problems come from [`App::frame`]. If one is a [`SessionError`], only the
    /// game has ended: the client can [`leave`](Self::leave) or join another.
    pub fn join(&mut self, game: Connection) -> Result<(), Box<dyn Error>> {
        let load_map = self.load_map.clone();
        let load_map: LoadMap = Box::new(move |name| load_map(name));
        let mut session = Session::with(game.contact, self.physics, load_map)?;
        // What the players look like is known once the scene is there.
        session.set_item_scripts(game.item_scripts);
        session.set_password(game.password);
        session.set_faults(self.faults);
        // Of an empty one, nothing is left.
        session.set_name(PlayerName::new(
            &self.chosen.settings.text(name::PLAYER_NAME),
        ));
        self.end_game();
        if self.notice.take().is_some() {
            // As after a menu.
            self.looking = !self.is_away;
        }
        self.game = Some(Present {
            session,
            companion: game.companion,
            view_scripts: ViewScripts::default(),
            play: (self.load_play)(None),
            loading: None,
            scene: None,
            versions: LastVersions::default(),
            pieces: Pieces::default(),
            flights: Shown::default(),
            effects: Effects::default(),
            hands: Hands::default(),
            showing: InGame::default(),
            watching: None,
        });
        let menu = (self.load_play)(None).loading_menu;
        self.screens.show_only(menu.as_ref(), true);
        Ok(())
    }

    /// Makes the connection of this player worse, to test with: in the present game and all
    /// later ones, until this is called again. Downloads stay as fast as they are.
    pub fn set_faults(&mut self, faults: Faults) {
        self.faults = faults;
        if let Some(game) = &mut self.game {
            game.session.set_faults(faults);
        }
    }

    /// Ends the present game, if there is one, but not its connection, to join again
    /// through it. What the player wrote and read goes along.
    pub fn take_contact(&mut self) -> Option<Contact> {
        self.end_game().map(Session::into_contact)
    }

    /// What the player wrote and read in the present game, for
    /// [`go_on_from`](Self::go_on_from).
    pub fn past(&self) -> Option<Past> {
        self.game.as_ref()?.session.past()
    }

    /// Goes on from there in the game that just began, which is on the same server or on one
    /// that expects the player.
    pub fn go_on_from(&mut self, past: Option<Past>) {
        if let Some((game, past)) = self.game.as_mut().zip(past) {
            game.session.go_on_from(past);
        }
    }

    /// Ends the present game, if there is one, and closes all menus. The window stays.
    pub fn leave(&mut self) {
        self.end_game();
        self.screens.show_only(None, true);
        self.keys.release_all();
        self.keys.controls = (self.load_controls)(None);
        self.looking = false;
        if let Some(console) = &mut self.console {
            console.looked = false;
        }
    }

    /// Shows only the menu that the project chose for the time without a game. Returns
    /// false if there is none, or if its file has a mistake.
    pub fn open_start_menu(&mut self) -> bool {
        self.start_menu.is_some() && self.screens.show_only(self.start_menu.as_ref(), true)
    }

    /// The saved games that menus show, in this order. Their pictures come with
    /// [`set_save_picture`](Self::set_save_picture).
    pub fn set_saves(&mut self, saves: Vec<Save>) {
        self.screens.set_saves(saves);
    }

    /// The servers that menus list, in this order. Call it again whenever something about
    /// them changes, as long as [`shows_servers`](Self::shows_servers).
    pub fn set_servers(&mut self, servers: Vec<menus::Server>) {
        self.screens.set_servers(servers);
    }

    /// Whether a list of servers is on the screen.
    pub fn shows_servers(&self) -> bool {
        self.screens.menus().shows_servers()
    }

    /// The addresses of servers that the person made their favorites since the last call, or
    /// no longer wants to be.
    pub fn take_favored(&mut self) -> Vec<(String, bool)> {
        std::mem::take(&mut self.favored)
    }

    /// Call it after [`set_saves`](Self::set_saves), which forgets all pictures.
    pub fn set_save_picture(&mut self, save: ShortName, picture: Image) {
        self.screens.set_save_picture(save, picture);
    }

    /// Shows a text above everything else, for some seconds or until the person presses
    /// something. The player reads the translation that the game has, if any.
    pub fn tell(&mut self, text: impl Into<Text>) {
        let text = text.into();
        self.tell_in_console(&text);
        self.screens.tell(text);
    }

    /// Shows this in the middle of the window, above any menu, until it changes or a game
    /// begins. It only shows while no game runs, and menus then get no events. The caller
    /// decides what keys do.
    pub fn show_notice(&mut self, notice: Option<Notice>) {
        if self.notice.is_none() && notice.is_some() {
            // Menus would not notice when something held is let go.
            self.screens.start_anew(&mut self.ui);
            // What someone types into the console must not answer a question.
            self.close_console();
        }
        self.notice = notice;
    }

    /// Whether the game stands still, because an open menu wants it to and the player is
    /// alone.
    pub fn is_paused(&self) -> bool {
        self.scene().is_some() && self.screens.menus().pauses() && self.is_alone()
    }

    fn is_alone(&self) -> bool {
        let game = self.game.as_ref();
        game.is_some_and(|game| game.companion.is_some() && game.session.is_alone())
    }

    /// Tells the server that the player leaves, and stores their settings. What they saw
    /// last stays known.
    fn say_goodbye(&mut self) {
        // Not every system lets a program end by itself after this.
        self.chosen.settings.save();
        self.save_measurements();
        if let Some(game) = &mut self.game {
            game.session.leave();
        }
    }

    fn end_game(&mut self) -> Option<Session> {
        let mut game = self.game.take()?;
        self.save_measurements();
        game.session.leave();
        if let (Some(scene), Some(renderer)) = (game.scene, &mut self.renderer) {
            scene.destroy(renderer.as_mut());
        }
        self.sounds.end_game();
        self.seen_before_menus = None;
        self.camera.restart();
        self.keys.end_game();
        (self.yaw, self.pitch) = (0.0, 0.0);
        self.is_new = true;
        Some(game.session)
    }

    /// For someone who tries out a map: they look around as soon as they see it, and
    /// Escape ends the game once the mouse is free.
    pub fn start_trial(&mut self) {
        self.end_on_escape();
        self.looking = true;
    }

    /// Escape ends the game once the mouse is free.
    pub fn end_on_escape(&mut self) {
        self.is_trial = true;
    }

    /// What the player chose. The next frame applies what changes.
    pub fn settings(&self) -> &Settings {
        &self.chosen.settings
    }

    pub fn settings_mut(&mut self) -> &mut Settings {
        &mut self.chosen.settings
    }

    /// Measures all frames from the next one on, or none. What was measured stays.
    pub fn measure(&mut self, is_measured: bool) {
        self.is_measured = is_measured;
        if !is_measured {
            self.recorder.pause();
        }
    }

    pub fn measurements(&self) -> &Recorder {
        &self.recorder
    }

    /// What the window is called.
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn assets(&self) -> &Assets {
        &self.assets
    }

    /// The connection of the present game.
    pub fn session(&self) -> Option<&Session> {
        self.game.as_ref().map(|game| &game.session)
    }

    /// The actions of the present map and their keys. Before the first game and between
    /// two, those for all maps.
    pub fn controls(&self) -> &PlayerControls {
        &self.keys.controls
    }

    /// See [`PlayerControls::change_key`]. [`pressed_key`] says which one a player
    /// presses.
    pub fn change_key(
        &mut self,
        action: &ShortName,
        key: controls::Key,
    ) -> Result<Option<ShortName>, Refused> {
        self.keys.controls.change_key(action, key)
    }

    /// Returns to the keys that the game chose.
    pub fn reset_controls(&mut self) {
        self.keys.controls.reset();
    }

    /// Presses and releases an action, whether or not it has a key. The next command to
    /// the server carries it.
    pub fn press(&mut self, action: &ShortName) -> AppResult<()> {
        if self.game.is_none() {
            return Ok(());
        }
        let does = self.keys.tap(action);
        self.begin(does)
    }

    /// Does what the game asks for, such as a script, in its turn: at once or in the next
    /// frame, or [`take_requests`](Self::take_requests) returns it.
    pub fn ask(&mut self, request: Request) {
        if self.asked.len() < MAX_REQUESTS {
            self.asked.push_back(request);
        }
    }

    /// What the player asked for with keys and menus, and view scripts too, for the program to do now. The
    /// client does the rest by itself, such as opening a menu. If that comes later in the
    /// list of a button, it waits until the program has taken what is before it, so call
    /// this after every event and frame.
    pub fn take_requests(&mut self) -> Vec<Request> {
        let own = self.asked.iter().position(is_own);
        let end = own.unwrap_or(self.asked.len());
        self.asked.drain(..end).collect()
    }

    /// Whether more follow what [`take_requests`](Self::take_requests) gave.
    pub fn has_requests(&self) -> bool {
        !self.asked.is_empty()
    }

    /// Leaves out what is still to do, because what came before it went wrong.
    pub fn forget_requests(&mut self) {
        self.asked.clear();
    }

    /// Does what the client can do itself, up to the first request for the program.
    fn carry_out(&mut self) -> AppResult<()> {
        while let Some(request) = self.asked.pop_front_if(|request| is_own(request)) {
            match &request {
                Request::Press(action) => self.press(action)?,
                Request::ResetControls => self.reset_controls(),
                Request::ResetSettings => {
                    for name in self.screens.menus().settings() {
                        // A menu can name one that the game doesn't have.
                        let _ = self.chosen.settings.reset(name);
                    }
                }
                Request::KeepSettings => self.chosen.settings.keep(),
                Request::ShowPerformance => self.toggle_performance(),
                Request::ShowNetwork => self.toggle_network(),
                Request::ShowConsole => self.ask_for_console(),
                Request::ShowShapes(view) => self.toggle_shapes(view),
                _ => {
                    self.screens.handle(&request);
                }
            }
        }
        Ok(())
    }

    /// Carries out what the person did in a menu.
    fn act(&mut self, did: Vec<Did>, now: Duration) -> AppResult<()> {
        for did in did {
            match did {
                Did::Asked(request) => self.ask(request),
                Did::Went(_) => {}
                Did::Changed { setting, value } => {
                    let changed = self.chosen.settings.change(&setting, value, now);
                    if let Err(error) = changed {
                        tracing::warn!(setting = &*setting, %error, "a setting stays as it is");
                    }
                }
                Did::ChangeKey(action) => self.screens.wait_for_key(&mut self.ui, action),
                Did::Said { channel, text } => {
                    let game = self.game.as_mut();
                    if !game.is_some_and(|game| game.session.say(channel, text)) {
                        tracing::warn!("a text could not be sent to the other players");
                    }
                }
                Did::Muted { player, is_muted } => {
                    let game = self.game.as_mut();
                    if !game.is_some_and(|game| game.session.mute(player, is_muted)) {
                        tracing::warn!("a player could not be muted or heard again");
                    }
                }
                Did::Favored {
                    address,
                    is_favorite,
                } => self.favored.push((address, is_favorite)),
                Did::WrongAddress => self.tell(WRONG_ADDRESS),
                Did::Heard(sound) => self.sounds.play_menu(&self.assets, &sound)?,
            }
        }
        Ok(())
    }

    /// Frees the mouse for the first menu, and takes it again after the last one.
    fn follow_menus(&mut self, window: &mut dyn Window) {
        self.follow_console(window);
        let is_open = self.screens.menus().is_open();
        if std::mem::replace(&mut self.has_menu, is_open) == is_open {
            return;
        }
        self.screens.start_anew(&mut self.ui);
        if is_open {
            // Without a frame since the last menu, that one would be in the picture.
            if self.seen_before_menus.is_none() && self.placement().is_some() {
                self.seen_before_menus = self.capture().and_then(Result::ok);
            }
            self.keys.release_all();
            self.chosen.read_texts();
        }
        let mut looking = !is_open && !self.is_away;
        if let Some(console) = console::open(&mut self.console) {
            console.looked = std::mem::take(&mut looking);
        }
        match self.scene() {
            Some(_) => self.look(window, looking),
            // It counts as soon as there is something to see.
            None => {
                self.looking = looking;
                window.capture_mouse(false);
            }
        }
    }

    /// What the player does now of the actions that only the game knows.
    pub fn own_actions(&self) -> OwnActions {
        match self.scene() {
            Some(_) => self.keys.own(),
            None => OwnActions::default(),
        }
    }

    /// What follows as soon as an action is pressed.
    fn begin(&mut self, does: Option<Does>) -> AppResult<()> {
        for request in self.keys.take_requests() {
            self.ask(request);
        }
        match does.filter(|_| self.scene().is_some()) {
            Some(Does::NextCamera) if self.next_watched() => {}
            _ if self.watching().is_some() => {}
            Some(Does::Use) => self.sounds.use_key()?,
            Some(Does::NextCamera) => self.camera.next(),
            _ => {}
        }
        Ok(())
    }

    /// What the player sees of the map, once it is loaded.
    fn scene(&self) -> Option<&Scene> {
        self.game.as_ref()?.scene.as_ref()
    }

    /// The name of the camera that the player has chosen.
    pub fn camera(&self) -> &'static str {
        self.camera.name()
    }

    /// Where the camera of the last picture was. `None` before the first one.
    pub fn placement(&self) -> Option<&Placement> {
        self.camera.last()
    }

    /// What the player stands on, such as `metal`, for sounds and effects.
    pub fn stands_on(&self) -> Option<&str> {
        let ground = self.session()?.ground()?;
        self.scene()?.made_of(ground)
    }

    /// The last picture, for tests and coding agents.
    pub fn capture(&mut self) -> Option<Result<Image, RenderError>> {
        self.renderer.as_mut().map(|r| r.capture())
    }

    /// What the player sees of the map, or saw before a menu opened. `None` as long as
    /// that is nothing.
    pub fn capture_game(&mut self) -> Option<Result<Image, RenderError>> {
        self.placement()?;
        match self.seen_before_menus.clone() {
            Some(seen) => Some(Ok(seen)),
            None if self.has_menu => None,
            None if self.console().is_some_and(|c| c.is_open()) => None,
            None => self.capture(),
        }
    }

    /// Whether a menu is open.
    pub fn has_menu(&self) -> bool {
        self.screens.menus().is_open()
    }

    /// Places the camera for this moment. Returns the eyes of this player too,
    /// and how others would see them. `None` until there is something to see.
    fn see(&mut self, now: Duration) -> Option<(Vec3, Placement, Figure)> {
        self.scene()?;
        if let Some(placement) = self.watch_now(now) {
            let session = &self.game.as_ref()?.session;
            let figure = session.own_figure(now, self.yaw, self.pitch)?;
            return Some((placement.position, placement, figure));
        }
        let session = &self.game.as_ref()?.session;
        let figure = session.own_figure(now, self.yaw, self.pitch)?;
        let player = Player {
            feet: figure.position,
            eye: session.eye(now)?,
            yaw: self.yaw,
            pitch: self.pitch,
        };
        let placement = match session.controlled_camera(now) {
            Some(position) => self
                .camera
                .stand_at(position, [self.yaw, self.pitch], now, true),
            None => self.camera.place(&player, session.physics()?, now),
        };
        Some((player.eye, placement, figure))
    }

    /// To the right and down, in radians.
    fn turn(&mut self, right: f32, down: f32) {
        // Wrapping keeps the angle precise after many turns.
        self.yaw = (self.yaw - right).rem_euclid(TAU);
        self.pitch = (self.pitch - down).clamp(-MAX_PITCH, MAX_PITCH);
    }

    /// Keeps the look of someone who controls something within its limits.
    fn limit_look(&mut self) {
        if let Some(game) = &self.game
            && game.session.is_controlling()
        {
            let (yaw, pitch) = game.session.limit_look(self.yaw, self.pitch);
            (self.yaw, self.pitch) = (yaw.rem_euclid(TAU), pitch);
        }
    }

    /// Looks in this direction, in radians as in maps. Without one of the two, that stays.
    pub fn look_to(&mut self, yaw: Option<f32>, pitch: Option<f32>) {
        self.yaw = yaw.unwrap_or(self.yaw).rem_euclid(TAU);
        self.pitch = (pitch.unwrap_or(self.pitch)).clamp(-MAX_PITCH, MAX_PITCH);
    }

    /// Where the player looks, in radians as in maps.
    pub fn yaw(&self) -> f32 {
        self.yaw
    }

    fn command(&self) -> Command {
        if self.watching().is_some() {
            return Command::default();
        }
        // Nobody should walk before they can see.
        let on = |does| self.scene().is_some() && self.keys.is_on(does);
        let speed = if on(Does::Walk) { WALK } else { RUN };
        let [ahead, aside] = match self.scene() {
            Some(_) => self.keys.walk(),
            None => [0.0; 2],
        };
        let axis = |plus, minus, stick: f32| {
            let keys = f32::from(i8::from(on(plus)) - i8::from(on(minus)));
            ((keys + stick).clamp(-1.0, 1.0) * f32::from(speed)).round() as i8
        };
        let command = Command {
            forward: axis(Does::Forward, Does::Back, ahead),
            side: axis(Does::Right, Does::Left, aside),
            yaw: self.yaw,
            pitch: self.pitch,
            jump: on(Does::Jump),
            duck: on(Does::Duck),
            use_key: on(Does::Use),
        };
        let controls = self.session().is_some_and(Session::is_controlling);
        let aims = command.use_key || self.session().is_some_and(Session::uses_item);
        match self.aim().filter(|_| controls || aims) {
            // They don't walk, and scripts get the keys as they are.
            Some(aim) if controls => Command {
                yaw: aim.yaw,
                pitch: aim.pitch,
                ..command
            },
            Some(aim) => looking(command, aim.yaw, aim.pitch),
            None => command,
        }
    }

    /// What is under the crosshair, for a camera that is not at the eyes.
    fn aim(&self) -> Option<Aim> {
        // From elsewhere, the player looks where the view does.
        let session = self.session().filter(|session| !session.sees_elsewhere())?;
        let eye = session.player()?.eye();
        self.camera.aim(eye, session.physics()?)
    }

    /// Lets every game take over scripts that change while it runs. `follow` is asked
    /// before each picture.
    pub fn follow_scripts(&mut self, follow: FollowScripts) {
        self.follow_scripts = Some(follow);
    }

    fn take_changed_scripts(&mut self) {
        let (Some(game), Some(follow)) = (&mut self.game, &mut self.follow_scripts) else {
            return;
        };
        // Before that, neither has all of its scripts.
        if game.scene.is_none() && game.loading.is_none() {
            return;
        }
        let changed = game.session.map_name().and_then(follow);
        if let Some(files) = changed {
            let mut mistakes = game.view_scripts.reload(files.views);
            mistakes.extend(game.session.reload_item_scripts(files.items));
            self.script_mistakes.log(files.unread, mistakes);
        }
    }

    /// Starts to prepare the map once it is known, shows how far that is, and
    /// opens the map when it is done.
    fn load(&mut self, window: &mut dyn Window) -> AppResult<()> {
        let Some(game) = &mut self.game else {
            return Ok(());
        };
        if game.scene.is_none()
            && game.loading.is_none()
            && let (Some((map, [yaw, pitch])), Some(name)) =
                (game.session.map(), game.session.map_name())
        {
            (self.yaw, self.pitch) = (yaw, pitch.clamp(-MAX_PITCH, MAX_PITCH));
            game.view_scripts = (self.load_view_scripts)(name);
            self.keys.controls = (self.load_controls)(Some(name));
            game.play = (self.load_play)(Some(name));
            self.screens
                .show_only(game.play.loading_menu.as_ref(), true);
            let loading = Loading::start(map.clone(), self.assets.clone());
            game.loading = Some(loading.map_err(|e| SessionError::Loading(e.to_string()))?);
        }
        if let Some(loading) = game.loading.take_if(|loading| loading.is_finished()) {
            let contents = loading.finish().map_err(SessionError::Loading)?;
            if let Some(renderer) = &mut self.renderer {
                game.scene = Some(Scene::new(renderer.as_mut(), contents)?);
                self.keys.start();
            }
            self.screens.show_only(None, false);
            match self.has_menu {
                true => self.follow_menus(window),
                false => self.look(window, self.looking),
            }
        } else if let Some(percent) = game.loading.as_mut().and_then(Loading::new_percent) {
            window.set_title(&format!("{} - loading {percent}%", self.title));
        }
        Ok(())
    }

    fn look(&mut self, window: &mut dyn Window, looking: bool) {
        self.looking = looking;
        window.capture_mouse(looking);
        if self.has_menu {
            window.set_title(&self.title);
            return;
        }
        let hint = match (looking, self.is_trial) {
            (true, _) => "Esc frees the mouse",
            (false, false) => "click to look around",
            (false, true) => "click to look around, Esc goes back",
        };
        window.set_title(&format!("{} - {hint}", self.title));
    }

    /// Tells the window once when a game begins or ends.
    fn announce(&mut self, window: &mut dyn Window) {
        if !std::mem::take(&mut self.is_new) {
            return;
        }
        if self.game.is_some() {
            window.set_title(&format!("{} - connecting", self.title));
        } else {
            window.capture_mouse(false);
            window.set_title(&self.title);
        }
    }

    /// The picture without a game. Returns what the person did in a menu.
    fn show_nothing(&mut self, window: &dyn Window, now: Duration) -> AppResult<Vec<Did>> {
        let Some(renderer) = &mut self.renderer else {
            return Ok(Vec::new());
        };
        self.sounds.refresh()?;
        self.fonts.refresh(&mut self.ui);
        let screen = self
            .ui
            .begin(self.size, window.scale() * self.chosen.text_size);
        let known = Known {
            state: State::default(),
            loading: 0.0,
            settings: &self.chosen.settings,
            controls: &self.keys.controls,
            translation: &self.chosen.translation,
            players: &[],
            heard: Heard::default(),
        };
        let renderer = renderer.as_mut();
        let ui = &mut self.ui;
        let did = match console::open(&mut self.console) {
            Some(_) => Vec::new(),
            None => self
                .screens
                .draw(ui, screen, renderer, &self.assets, known, now)?,
        };
        if let Some(notice) = &self.notice {
            views::notice(ui, screen, notice, &self.chosen.translation);
        }
        if self.debug_view.shows == Shows::Performance {
            let view = &mut self.debug_view.performance;
            view.draw(ui, screen, 8.0, now, &self.recorder);
        }
        if let Some(console) = console::open(&mut self.console) {
            console.draw(ui, screen);
        }
        let overlay = self.ui.finish(renderer)?;
        let frame = Frame {
            camera: scene::camera(Vec3::ZERO, 0.0, 0.0),
            fog: None,
            area: None,
            clear: [0.0; 3],
            sky: None,
            draws: &[],
            sprites: &[],
            overlay,
            lights: &[],
        };
        show(renderer, &frame)?;
        Ok(did)
    }

    /// Whether this is only the repeated letter of the held key that opened the menu.
    fn is_repeated(&mut self, event: &Event) -> bool {
        let has_menu = self.screens.menus().is_open();
        match *event {
            // It comes before its key.
            Event::Typed(c) if !has_menu => self.typed = Some(c),
            Event::Typed(c) => return self.opener.is_some_and(|(_, typed)| typed == c),
            Event::Key { key, pressed: true } if !has_menu => {
                self.opener = self.typed.take().map(|typed| (key, typed));
            }
            Event::Key {
                key,
                pressed: false,
            } => {
                self.opener.take_if(|(opener, _)| *opener == key);
            }
            Event::FocusLost => self.opener = None,
            _ => {}
        }
        false
    }

    /// Takes an event while a menu is open. Nothing of it reaches the game.
    fn in_menu(&mut self, event: &Event) {
        let Some((action, key)) = self.screens.event(&mut self.ui, event) else {
            return;
        };
        if let Err(refused) = self.change_key(&action, key) {
            self.tell(self::refused(&refused));
        }
    }

    /// Escape was pressed while no menu is open.
    fn pause(&mut self, window: &mut dyn Window) {
        let name = match self.scene() {
            Some(_) => self.session().and_then(Session::map_name),
            None => None,
        };
        let menu = name.and_then(|name| (self.load_play)(Some(name)).pause_menu);
        let is_open = menu.is_some_and(|menu| {
            self.screens.handle(&Request::Open(menu));
            self.screens.menus().is_open()
        });
        if !is_open {
            self.look(window, false);
        }
    }

    /// Whether the server is inside this program. The game can then wait for the player.
    fn has_own_server(&self) -> bool {
        self.game.as_ref().is_some_and(|g| g.companion.is_some())
    }

    /// The time of the game goes on, unless it is paused.
    fn follow_clock(&mut self, now: Duration, is_paused: bool) -> Duration {
        self.sounds.pause(is_paused);
        let waits = |game: &Present| game.companion.is_some() && game.loading.is_some();
        let stands_still = is_paused || self.game.as_ref().is_some_and(waits);
        let time = self.clock.time;
        let game = self.game.as_mut();
        let pace = match game.and_then(|game| game.watching.as_mut()) {
            _ if stands_still => 0.0,
            Some(watching) => watching.pace(time),
            None => 1.0,
        };
        self.clock.follow(now, pace, self.has_own_server())
    }

    /// The game goes on until `now`, by its own time, unless it is paused.
    fn advance(
        &mut self,
        window: &mut dyn Window,
        now: Duration,
        is_paused: bool,
    ) -> AppResult<()> {
        if let Some(game) = &mut self.game {
            // Nobody should do anything before they can see.
            let held = match game.scene {
                Some(_) if game.watching.is_none() => self.keys.own_names(),
                _ => Vec::new(),
            };
            game.session.hold(&held);
        }
        self.limit_look();
        let command = self.command();
        if let Some(game) = &mut self.game
            && !is_paused
        {
            let last = game.session.last_command();
            let beside = vec2(self.yaw - command.yaw, self.pitch - command.pitch);
            game.session.look_beside(beside);
            match &mut game.companion {
                Some(companion) => game.session.update_beside(now, command, companion)?,
                None => game.session.update(now, command)?,
            }
            let turn = game.session.take_turn(now);
            let pitch = game.session.take_pitch(self.pitch);
            if game.watching.is_none() {
                self.yaw = (self.yaw + turn).rem_euclid(TAU);
                self.pitch = pitch.clamp(-MAX_PITCH, MAX_PITCH);
            }
            if game.session.last_command() != last || game.session.is_waiting(now) {
                self.keys.end_taps();
            }
            self.load(window)?;
            self.take_changed_scripts();
        }
        self.limit_look();
        Ok(())
    }

    /// The player hears what happens on a server while nobody sees the window.
    fn hear_unseen(&mut self, now: Duration) -> AppResult<()> {
        let Some(game) = &mut self.game else {
            return Ok(());
        };
        let eye = game.session.eye(now);
        let (Some(scene), Some(eye)) = (&game.scene, eye) else {
            game.session.forget_news(now);
            return Ok(());
        };
        game.effects.follow(&mut game.session, now);
        let (session, pieces) = (&mut game.session, &mut game.pieces);
        let ear = (eye, self.yaw);
        hear(
            &mut self.sounds,
            &self.assets,
            session,
            pieces,
            scene,
            ear,
            now,
        )
    }

    fn game_frame(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Vec<Did>> {
        let (real_time, is_paused) = (now, self.is_paused());
        let now = self.follow_clock(now, is_paused);
        self.fly(real_time);
        let mut board = self.begin_shapes(now);
        let did = board.collect(|| self.play_frame(window, [now, real_time], is_paused));
        if let Some(game) = &mut self.game {
            game.showing.board = board;
        }
        did
    }

    /// `now` is the time of the game.
    fn play_frame(
        &mut self,
        window: &mut dyn Window,
        [now, real_time]: [Duration; 2],
        is_paused: bool,
    ) -> AppResult<Vec<Did>> {
        self.advance(window, now, is_paused)?;
        let is_alone = self.is_alone();
        let seen = self.see(now);
        let (Some(renderer), Some(game)) = (&mut self.renderer, &mut self.game) else {
            return Ok(Vec::new());
        };
        if let Some(scene) = &mut game.scene {
            scene.refresh(renderer.as_mut(), &self.assets)?;
            // Both have to mean the same by the number of an action.
            game.session.set_animations(scene.animations());
            game.session.set_body(&scene.body());
        }
        self.sounds.refresh()?;
        self.fonts.refresh(&mut self.ui);
        let screen = self
            .ui
            .begin(self.size, window.scale() * self.chosen.text_size);
        let (posed, collected);
        let progress = match (&game.scene, &game.loading) {
            (Some(_), _) => 1.0,
            (None, loading) => loading.as_ref().map_or(0.0, Loading::progress),
        };
        let (camera, draws, sprites, fog, sky, lights) = match (&mut game.scene, seen) {
            (Some(scene), Some((eye, placement, own_figure))) => {
                game.effects.follow(&mut game.session, now);
                game.effects.draw_flash(&mut self.ui, screen, now);
                let is_free = !self.screens.menus().is_open() && game.watching.is_none();
                if is_free && game.play.crosshair != Some(false) {
                    views::crosshair(&mut self.ui, screen);
                }
                if is_free
                    && self.chosen.use_hint
                    && game.play.use_hint != Some(false)
                    && game.session.usable().is_some()
                    && let Some(key) = self.keys.controls.now().key_that(Does::Use)
                {
                    // At once, before the server knows of the key.
                    let is_held = self.keys.is_on(Does::Use);
                    let key = self.chosen.translation.translate(key.name());
                    views::use_hint(&mut self.ui, screen, &key, is_held);
                }
                let translation = &self.chosen.translation;
                views::texts(&mut self.ui, screen, game.session.texts(), translation);
                if game.watching.is_none() && game.view_scripts.is_due(now) {
                    let (actions, settings) = (self.keys.take_known(), &self.chosen.settings);
                    let menu = self.screens.menus().open_names().last();
                    let window = view_scripts::Screen {
                        size: screen.size(),
                        scale: self.ui.scale(),
                        fonts: self.fonts.now(),
                    };
                    let known =
                        views::known(&game.session, menu, actions, settings, translation, window);
                    if let Some(known) = known {
                        game.view_scripts.run(known, now);
                    }
                    let room = MAX_REQUESTS.saturating_sub(self.asked.len());
                    let asked = game.view_scripts.take_requests().into_iter();
                    // They have no way into the network, also not through an action.
                    let asked = asked.filter(|request| !self.keys.joins(request));
                    self.asked.extend(asked.take(room));
                }
                let shapes = game.view_scripts.shapes();
                views::shapes(&mut self.ui, screen, shapes, translation);
                game.effects
                    .draw_messages(&mut self.ui, screen, now, translation);
                for name in game.view_scripts.take_sounds() {
                    self.sounds.play_alone(&self.assets, &name)?;
                }
                // The player hears with their own ears, whatever the camera does.
                let ear = (eye, self.yaw);
                let (session, pieces) = (&mut game.session, &mut game.pieces);
                hear(
                    &mut self.sounds,
                    &self.assets,
                    session,
                    pieces,
                    scene,
                    ear,
                    now,
                )?;
                let mut camera = game.effects.camera(eye, &placement, now);
                camera.fov_y = self.chosen.field_of_view;
                let [width, height] = self.size.map(|n| n as f32);
                let view = View::new(&camera, width / height).with_rows(height);
                let view = view.after(&game.versions);
                let (mut figures, movers) =
                    (game.session.figures(now), game.session.shown_movers(now));
                let own = std::slice::from_ref(&own_figure);
                scene.load_items(renderer.as_mut(), &self.assets, own)?;
                scene.load_items(renderer.as_mut(), &self.assets, &figures)?;
                game.flights.follow(&game.session, now);
                scene.load_flights(renderer.as_mut(), &self.assets, &game.flights)?;
                let incoming_marks = game.session.take_marks();
                scene.load_marks(renderer.as_mut(), &self.assets, &incoming_marks, now)?;
                scene.load_view_sprites(
                    renderer.as_mut(),
                    &self.assets,
                    game.view_scripts.sprites(),
                )?;
                let item = own_figure.item.as_ref();
                let (kick, tilt) = game.session.take_item_turns();
                game.hands.use_item(kick, tilt);
                game.hands.follow(item, self.yaw, self.pitch, now);
                let held = scene.held_draws(&game.hands, &own_figure, eye, &placement, &camera);
                figures.extend(placement.shows_player.then_some(own_figure));
                if game.watching.is_some() {
                    watching::hide_watched(&mut figures, &game.session, eye);
                }
                scene.set_time(now);
                let lamps = game.session.lamps();
                scene.set_light(renderer.as_mut(), &lamps, &movers)?;
                let heard = game.session.lights(now, [self.yaw, self.pitch]);
                scene.set_moving_lights(&heard, &view);
                let scene = &*scene;
                let ground = game.session.map_ground(now);
                let ground = ground.as_ref().map(|ground| ground as &dyn Ground);
                posed = scene.pose(&figures, ground);
                let mut draws = scene.draws(Some(&view), &posed, &movers, now);
                draws.extend(held);
                draws.extend(scene.piece_draws(Some(&view), &game.pieces));
                draws.extend(scene.flight_draws(Some(&view), &game.flights));
                if debug_shapes::is_any_on()
                    && let Some((map, _)) = game.session.map()
                {
                    game.showing.invisible.draw(&Moment {
                        map,
                        movers: &movers,
                        lamps: &lamps,
                        strengths: &game.session.strengths(),
                        figures: &figures,
                        body: &hitboxes::Player::follow(&self.assets).get().body,
                        ground,
                        eye: camera.position,
                    });
                    collected = debug_shapes::collected();
                    let shapes = || collected.iter().chain(game.session.shapes());
                    if shapes().next().is_some() {
                        let wireframe = match &mut self.showing.wireframe {
                            Some(wireframe) => wireframe,
                            none => none.insert(Wireframe::new(renderer.as_mut())?),
                        };
                        draws.extend(wireframe.draws(&camera, height, width / height, shapes()));
                        wireframe::labels(&mut self.ui, screen, &camera, shapes());
                    }
                }
                let fog = scene.fog(camera.position);
                let sprites = scene.sprites(Some(&view), game.view_scripts.sprites());
                (
                    camera,
                    draws,
                    sprites,
                    fog,
                    scene.sky,
                    scene.moving_lights(),
                )
            }
            _ => {
                // Whoever still waits for the map hears and sees nothing.
                game.session.forget_news(now);
                if let Some(loading) = &game.loading
                    && !self.screens.menus().is_open()
                {
                    let translation = &self.chosen.translation;
                    views::loading(&mut self.ui, screen, loading.progress(), translation);
                }
                let scene = game.scene.as_ref();
                let camera = scene::camera(Vec3::ZERO, 0.0, 0.0);
                let fog = scene.and_then(|scene| scene.fog(camera.position));
                let sky = scene.and_then(|scene| scene.sky);
                (camera, Vec::new(), Vec::new(), fog, sky, [].as_slice())
            }
        };
        let players = game.session.players();
        let (texts, muted) = (game.session.heard(), game.session.muted());
        let known = Known {
            state: State {
                is_playing: true,
                is_alone,
            },
            loading: progress,
            settings: &self.chosen.settings,
            controls: &self.keys.controls,
            translation: &self.chosen.translation,
            players: &players,
            heard: Heard {
                texts: &texts,
                forgotten: game.session.forgotten_texts(),
                muted: &muted,
                now,
            },
        };
        // The console has the keyboard and the mouse, so a menu waits below it.
        let did = match console::open(&mut self.console) {
            Some(_) => Vec::new(),
            None => self.screens.draw(
                &mut self.ui,
                screen,
                renderer.as_mut(),
                &self.assets,
                known,
                real_time,
            )?,
        };
        if let Some(watching) = game.watching.as_ref().filter(|_| progress == 1.0) {
            watching.draw(&mut self.ui, screen, real_time);
        }
        self.debug_view.count_frame(real_time);
        self.debug_view.draw(
            &mut self.ui,
            screen,
            real_time,
            &self.recorder,
            &game.session,
            game.companion.is_some(),
        );
        if let Some(console) = console::open(&mut self.console) {
            console.draw(&mut self.ui, screen);
        }
        let overlay = self.ui.finish(renderer.as_mut())?;
        let frame = Frame {
            camera,
            fog,
            area: None,
            clear: [0.0; 3],
            sky,
            draws: &draws,
            sprites: &sprites,
            overlay,
            lights,
        };
        show(renderer.as_mut(), &frame)?;
        if !self.has_menu && console::open(&mut self.console).is_none() {
            self.seen_before_menus = None;
        }
        Ok(did)
    }
}

/// Plays what is heard of the game now. `ear` is where the player hears, and the yaw.
fn hear(
    sounds: &mut Sounds,
    assets: &Assets,
    session: &mut Session,
    pieces: &mut Pieces,
    scene: &Scene,
    (eye, yaw): (Vec3, f32),
    now: Duration,
) -> AppResult<()> {
    if let Some(physics) = session.physics() {
        sounds.listen(eye, yaw, physics, now);
        let (ongoing, areas) = (session.ongoing(now), session.sound_areas());
        invisible::show_ongoing(&ongoing, areas);
        sounds.go_on(physics, assets, &ongoing, areas)?;
    }
    sounds.play_music(assets, session.music())?;
    if let Some((map, movers)) = session.machines() {
        sounds.follow(session.physics(), map, movers)?;
    }
    for sound in session.take_sounds() {
        sounds.play(session.physics(), assets, &sound)?;
    }
    for step in session.take_steps(now) {
        let surface = step.ground.and_then(|ground| scene.made_of(ground));
        sounds.step(session.physics(), assets, &step.sound, step.place, surface)?;
    }
    let made_of = |texture| scene.made_of(texture);
    for (kind, at) in pieces.follow(session, now, made_of) {
        sounds.shatter(session.physics(), kind, at)?;
    }
    Ok(())
}

/// Draws the picture and lets the screen take it.
fn show(renderer: &mut dyn Renderer, frame: &Frame) -> Result<(), RenderError> {
    {
        let _time = measurements::is_on().then(|| measurements::time(renderer.info().backend));
        renderer.render(frame)?;
    }
    let _time = measurements::time(measurements::WAITING);
    renderer.present()
}

/// Why an action can't get a key, for the player.
fn refused(refused: &Refused) -> Text {
    match refused {
        Refused::NoAction => NO_ACTION.into(),
        Refused::Fixed(action) => Text::new(FIXED_KEYS).with("action", &**action),
    }
}

/// Whether the client carries it out itself.
fn is_own(request: &Request) -> bool {
    match request {
        Request::Open(_)
        | Request::Back
        | Request::Close
        | Request::Press(_)
        | Request::ResetControls
        | Request::ResetSettings
        | Request::KeepSettings
        | Request::ShowPerformance
        | Request::ShowNetwork
        | Request::ShowConsole
        | Request::ShowShapes(_) => true,
        Request::Play(_)
        | Request::Join(_)
        | Request::Leave
        | Request::Quit
        | Request::Save(_)
        | Request::Load(_)
        | Request::Delete(_) => false,
    }
}

/// The same command for a player who looks elsewhere but walks the same way.
fn looking(command: Command, yaw: f32, pitch: f32) -> Command {
    let (sin, cos) = (command.yaw - yaw).sin_cos();
    let way = vec2(command.forward.into(), command.side.into());
    // Diagonally, both can be at their most. No player gets faster by that.
    let way = way.clamp_length_max(RUN.into());
    Command {
        forward: (way.x * cos + way.y * sin).round() as i8,
        side: (way.y * cos - way.x * sin).round() as i8,
        yaw,
        pitch,
        ..command
    }
}

impl App for Client {
    fn start(&mut self, window: &mut dyn Window) -> AppResult<()> {
        let target = window.target();
        self.size = target.size();
        let renderer = (self.open_renderer)(target)?;
        let info = renderer.info();
        tracing::info!(
            renderer = info.backend,
            device = info.device,
            "renderer ready"
        );
        self.renderer = Some(renderer);
        self.showing.wireframe = None;
        self.chosen.start(window);
        self.announce(window);
        Ok(())
    }

    fn event(&mut self, window: &mut dyn Window, event: Event) -> AppResult<Flow> {
        if let Event::Key { pressed: true, .. }
        | Event::MouseButton { pressed: true, .. }
        | Event::Controller { pressed: true, .. } = event
        {
            self.is_away = false;
            self.screens.hide_message();
        }
        self.is_away |= event == Event::FocusLost;
        if matches!(event, Event::PointerMoved { .. }) {
            self.pointer = Some(event);
        }
        if self.is_repeated(&event) {
            return Ok(Flow::Continue);
        }
        match event {
            Event::Resized { width, height } => {
                self.size = [width, height];
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(width, height)?;
                }
            }
            Event::CloseRequested => {
                self.say_goodbye();
                return Ok(Flow::Exit);
            }
            _ if self.notice.is_some()
                && self.game.is_none()
                && !matches!(event, Event::PointerMoved { .. }) => {}
            _ if self.in_console(&event) => {}
            _ if self.screens.menus().is_open() => self.in_menu(&event),
            // So that a menu knows where it is as soon as it opens.
            Event::PointerMoved { .. } => self.ui.event(&event),
            Event::Key {
                key: Key::Escape,
                pressed: true,
            } if self.is_trial && !self.looking => {
                self.say_goodbye();
                return Ok(Flow::Exit);
            }
            _ if self.game.is_none() => {}
            _ if self.in_replay(&event) => {}
            Event::Key {
                key: Key::Escape,
                pressed: true,
            } => self.pause(window),
            Event::Key {
                key: DEBUG_KEY,
                pressed: true,
            } => self.step_debug_view(),
            Event::MouseButton { pressed: true, .. } if !self.looking => self.look(window, true),
            Event::Key { .. } | Event::MouseButton { .. } | Event::Controller { .. } => {
                match keys::key_of(&event) {
                    Some((key, true)) => {
                        let does = self.keys.press(key);
                        self.begin(does)?;
                    }
                    Some((key, false)) => self.keys.release(key),
                    None => {}
                }
            }
            Event::ControllerStick { stick, x, y } => self.keys.push_stick(stick, vec2(x, y)),
            Event::Scrolled { dy, .. } => {
                if self.looking
                    && let Some(key) = self.keys.turn_wheel(dy)
                {
                    let does = self.keys.press(key);
                    self.keys.release(key);
                    self.begin(does)?;
                }
            }
            Event::Typed(_) | Event::Shortcut(_) => {}
            Event::MouseMoved { dx, dy } => {
                if self.looking {
                    let [turn, tilt] = self.chosen.mouse_speed;
                    self.turn(dx * turn, dy * tilt);
                }
            }
            Event::FocusLost => {
                self.keys.release_all();
                if self.looking {
                    self.look(window, false);
                }
            }
        }
        self.carry_out()?;
        self.follow_menus(window);
        Ok(Flow::Continue)
    }

    fn frame(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        if self.is_measured {
            self.recorder.begin("game_client");
        }
        self.announce(window);
        // What had to wait for the program.
        self.carry_out()?;
        self.follow_menus(window);
        self.chosen.apply(window, &mut self.sounds, now);
        self.ui.repeat(now);
        self.ui.exchange(window);
        let by = self.keys.turn(now);
        if self.scene().is_some() {
            let [turn, tilt] = self.chosen.controller_speed;
            self.turn(by.x * turn, by.y * tilt);
        }
        self.sounds.pause_menu_music(false);
        let music = self.screens.menus().music();
        self.sounds.play_menu_music(&self.assets, music)?;
        self.describe_game();
        let did = match self.game {
            Some(_) => self.game_frame(window, now)?,
            None => self.show_nothing(window, now)?,
        };
        self.screens.end_frame(&mut self.ui);
        self.act(did, now)?;
        self.run_console(now);
        self.carry_out()?;
        self.follow_menus(window);
        self.recorder.end();
        Ok(Flow::Continue)
    }

    /// Whoever plays alone finds the game as they left it. A server doesn't wait, so there
    /// everything but the picture goes on.
    fn unseen(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        self.announce(window);
        self.carry_out()?;
        self.follow_menus(window);
        // Or the next picture counts as a slow one.
        self.recorder.pause();
        if self.game.is_some() && !self.has_own_server() {
            let is_paused = self.is_paused();
            let now = self.follow_clock(now, is_paused);
            self.advance(window, now, is_paused)?;
            self.hear_unseen(now)?;
        } else {
            self.sounds.pause(true);
            self.sounds.pause_menu_music(true);
            self.clock.follow(now, 0.0, true);
        }
        Ok(Flow::Continue)
    }

    fn is_loading(&self) -> bool {
        let game = self.game.as_ref();
        game.is_some_and(|game| game.loading.is_some())
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.say_goodbye();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_game_alone_waits_while_the_program_stands_still() {
        let ms = Duration::from_millis;
        let times = [0, 20, 60_020, 60_040].map(ms);
        let after = |pace, is_own| {
            let mut clock = Clock::default();
            times.map(|now| clock.follow(now, pace, is_own))
        };
        assert_eq!(after(1.0, true), [0, 20, 36, 56].map(ms));
        assert_eq!(after(2.0, true), [0, 40, 72, 112].map(ms));
        assert_eq!(after(0.0, true), [Duration::ZERO; 4]);
        // Others went on meanwhile.
        assert_eq!(after(1.0, false), times);
    }

    #[test]
    fn whoever_looks_elsewhere_walks_the_same_way() {
        // As the physics does it.
        let way = |command: &Command| {
            let (sin, cos) = command.yaw.sin_cos();
            let forward = vec2(cos, sin) * f32::from(command.forward);
            let side = vec2(sin, -cos) * f32::from(command.side);
            ((forward + side) / 127.0).clamp_length_max(1.0)
        };
        for (forward, side) in [(127, 0), (0, -127), (127, 127), (-50, 50), (50, 0), (0, 0)] {
            let command = Command {
                forward,
                side,
                yaw: 1.0,
                ..Default::default()
            };
            for yaw in [-3.0, 0.0, 0.8, 1.0, 1.2, 2.5, 6.0] {
                let other = looking(command, yaw, 0.5);
                assert_eq!((other.yaw, other.pitch), (yaw, 0.5));
                assert!(way(&other).distance(way(&command)) < 0.01, "{other:?}");
            }
        }
    }
}
