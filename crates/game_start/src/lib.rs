// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Starts the game in any program that has its modules: the game itself, and the
//! editor to try out a map.

mod crash;
mod password;
mod replay;
mod saver;
mod says;
mod servers;
mod shell;
mod visits;

use assets::Assets;
use audio_api::Audio;
use camera_api::Cameras;
use console::{Console, GameCommands};
use content::{LiveScripts, Maps, ScriptWatch};
use controls::PlayerControls;
use diagnostics::Messages;
use game_client::session::Contact;
use game_client::{Client, Companion, LoadMap, SaveReport, ScriptFiles};
use game_server::{About, Config, Server};
use glam::Vec3;
use hitboxes::Player;
use map_api::{Format, Map};
use modules::{NotRegistered, Registry};
use net_api::call::{Call, Line};
use net_api::{LocalNetwork, Network, OnlineNetwork, SecureConnections};
use project::ConsoleSettings;
use recordings::Recording;
use render_api::{Info, RenderError, Renderer, Renderers, Target};
use saves::Folder;
use script_api::Languages;
use settings::Settings;
use std::cell::RefCell;
use std::error::Error;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::rc::Rc;
use world::EntityTypes;

pub use crash::UntoldCrash;
pub use replay::doubts;
pub use says::own_texts;
pub use servers::find_servers;
pub use shell::Shell;
pub use visits::Visits;

const ANY_LOCAL: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);

#[derive(Default)]
pub struct Options {
    /// The server to join, perhaps with `#` and the fingerprint of its key.
    /// Without one, the player plays alone.
    pub connect: Option<String>,
    /// A server on this computer to join instead, from [`host`]. Nothing is encrypted.
    pub local_server: Option<SocketAddr>,
    /// What that server asks for, if the player has said it before.
    pub password: String,
    /// Where to remember the keys of servers.
    pub user_folder: Option<PathBuf>,
    /// Where the player's own files for this game are. Without it, they are in the folder
    /// that `user_folder` has for the name of the project.
    pub game_folder: Option<PathBuf>,
    /// What a [`Shell`] needs to play the games that servers offer. Without it, only
    /// those that the player has.
    pub visits: Option<Visits>,
    /// The maps of a project, or the built-in ones.
    pub maps: Maps,
    /// The map to play alone, instead of the one that opens first.
    pub map: Option<String>,
    /// Use only this renderer, whatever the settings say.
    pub renderer: Option<String>,
    pub settings: Settings,
    /// The language of the system, such as `pt-br`, for a player who has chosen none.
    pub language: Option<String>,
    /// Where the saved games are, for a [`Shell`]. Without it, there are none.
    pub saves: Option<Folder>,
    /// The files of the game never change, because it was exported.
    pub is_exported: bool,
    /// Someone tries out a map: they look around at once, and Escape ends the game
    /// once the mouse is free.
    pub is_trial: bool,
    /// Where to start instead of a spawn when playing alone, if there is room.
    pub place: Option<Place>,
    /// A folder that gets a file for each game that the player plays alone, from which it can
    /// run again.
    pub record: Option<PathBuf>,
    /// Whether the name of the player and what they write belong to it.
    pub record_texts: bool,
    /// A recorded game to watch instead.
    pub replay: Option<Recording>,
    /// Stores what the performance view measured. Without it, nothing does.
    pub save_report: Option<SaveReport>,
    /// The log of this program, for the console.
    pub messages: Option<Messages>,
    /// A [`Shell`] tells the player about it before anything else, unless the project
    /// doesn't want that or someone tries out a map.
    pub untold_crash: Option<UntoldCrash>,
}

/// Where someone looks from, and in which direction.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub eye: Vec3,
    /// In radians, as in maps.
    pub yaw: f32,
    /// How far up, in radians.
    pub pitch: f32,
}

impl Options {
    /// With the settings of the game, the player and this computer.
    pub fn with_settings(maps: Maps) -> Result<Self, project::Error> {
        maps.unread_folder();
        let user_folder = project::user_folder();
        let settings = Settings::open(user_folder.as_deref(), maps.project.as_ref())?;
        let saves = user_folder.as_deref().zip(maps.project.as_ref());
        let saves =
            saves.map(|(folder, project)| Folder::for_project(folder, &project.settings.name));
        Ok(Self {
            user_folder,
            maps,
            settings,
            language: texts::system_language(),
            saves,
            ..Self::default()
        })
    }

    /// Where the player's own files for this game are. `None` if there is no place, or for
    /// the built-in maps.
    fn player_folder(&self) -> Option<PathBuf> {
        self.game_folder.clone().or_else(|| {
            let folder = self.user_folder.as_ref()?;
            let project = self.maps.project.as_ref()?;
            Some(project::game_folder(folder, &project.settings.name))
        })
    }
}

/// `named` is the only one that may be used. One from the settings gives way to the first
/// that works, because the player could not change it without a picture.
fn open_renderer(
    renderers: &Renderers,
    named: Option<&str>,
    chosen: Option<&str>,
    target: Target,
) -> Result<Box<dyn Renderer>, RenderError> {
    if let (None, Some(chosen)) = (named, chosen) {
        match renderers.open(Some(chosen), target.clone()) {
            Ok(renderer) => return Ok(renderer),
            Err(error) => {
                tracing::warn!(renderer = chosen, %error, "the chosen renderer does not work");
            }
        }
    }
    renderers.open(named, target)
}

/// Prepares the client and starts what the options ask for. `on_renderer` runs when the
/// renderer is ready.
pub fn start(
    registry: &mut Registry,
    options: Options,
    on_renderer: impl Fn(Info) + 'static,
) -> Result<Client, Box<dyn Error>> {
    let (mut client, games) = prepare(registry, options, on_renderer)?;
    games.first(&mut client)?;
    Ok(client)
}

/// Prepares a client without a game, and what starts games in it.
pub fn prepare(
    registry: &mut Registry,
    options: Options,
    on_renderer: impl Fn(Info) + 'static,
) -> Result<(Client, Games), Box<dyn Error>> {
    let game_folder = options.player_folder();
    let physics: physics_api::Backend = registry.take()?;
    let map_format: Format = registry.take()?;
    let renderers: Renderers = registry.take()?;
    let audio: Box<dyn Audio> = registry.take()?;
    let mut settings = options.settings;
    settings.offer_renderers(renderers.0.iter().map(|backend| backend.name));
    let chosen = settings.renderer();
    let mut assets = options.maps.assets(registry.take().unwrap_or_default());
    if options.maps.project.is_some() && !options.is_exported {
        assets.watch()?;
    }
    let cameras = cameras(registry, &options.maps)?;
    let console_settings = match &options.maps.project {
        Some(project) if options.is_exported => project.settings.console.clone(),
        // Whoever makes a game needs all of it.
        _ => Some(ConsoleSettings {
            cheats: true,
            ..Default::default()
        }),
    };
    let allows_cheats = console_settings
        .as_ref()
        .is_some_and(|chosen| chosen.cheats);
    let console = match console_settings {
        Some(chosen) => console(registry, &chosen, options.messages)?,
        None => None,
    };
    let maps = Rc::new(options.maps);
    let languages: Languages = registry.take().unwrap_or_default();
    let (scripted, view_languages) = (maps.clone(), languages.clone());
    let (controlled, listed, chosen_for) = (maps.clone(), maps.clone(), maps.clone());
    let listed_maps = maps.clone();
    let (translated, language) = (maps.clone(), options.language);
    let start_menu = maps.project.as_ref();
    let start_menu = start_menu.and_then(|project| project.settings.start_menu.clone());
    let mut client = Client::new(game_client::Config {
        title: maps.title().into(),
        physics,
        load_map: load_map(map_format, physics, maps.clone(), assets.share()),
        load_view_scripts: Box::new(move |map| {
            view_scripts::load(&scripted, Some(map), &view_languages).0
        }),
        load_controls: Box::new(move |map| {
            let (name, controls, _) = controls::load(controlled.project.as_ref(), map);
            PlayerControls::new(controls, name, game_folder.clone())
        }),
        load_menus: Box::new(move || menus::load(listed.project.as_ref()).0),
        load_texts: Box::new(move || {
            texts::load(translated.project.as_ref(), language.as_deref()).0
        }),
        start_menu,
        load_play: Box::new(move |map| match &chosen_for.project {
            // No map has an empty name.
            Some(project) => project.settings.play(map.unwrap_or_default()),
            None => project::Play::default(),
        }),
        save_report: options.save_report,
        console,
        list_maps: Box::new(move || match &listed_maps.project {
            Some(project) => project.map_names().unwrap_or_default(),
            None => content::map_names().map(String::from).collect(),
        }),
        assets,
        open_renderer: Box::new(move |target| {
            let named = options.renderer.as_deref();
            let renderer = open_renderer(&renderers, named, chosen.as_deref(), target)?;
            on_renderer(renderer.info());
            Ok(renderer)
        }),
        audio,
        music: registry.take().unwrap_or_default(),
        settings,
        cameras,
        views: registry.take().unwrap_or_default(),
    })?;
    if options.is_trial {
        client.start_trial();
    }
    let watch = maps.project.as_ref().filter(|_| !options.is_exported);
    let watch = watch.map(ScriptWatch::start).transpose()?;
    if let Some(mut watch) = watch.clone() {
        let maps = maps.clone();
        client.follow_scripts(Box::new(move |map| {
            watch.has_changed().then(|| {
                let (views, mut unread) = view_scripts::files(&maps, Some(map));
                let (items, more) = maps.item_files();
                unread.extend(more);
                ScriptFiles {
                    views,
                    items,
                    unread,
                }
            })
        }));
    }
    let games = Games {
        maps,
        watch,
        map_format,
        physics,
        rigid: registry.take().ok(),
        entity_types: registry.take().unwrap_or_default(),
        languages,
        local: registry.take(),
        online: registry.take(),
        secure: registry.take(),
        user_folder: options.user_folder,
        allows_cheats,
        record: options.record,
        record_texts: options.record_texts,
        first: First {
            replay: options.replay,
            connect: options.connect,
            password: options.password,
            local_server: options.local_server,
            map: options.map,
            place: options.place,
        },
    };
    Ok((client, games))
}

/// The console of the program, as the game chose it. `None` if the program has none.
fn console(
    registry: &mut Registry,
    chosen: &ConsoleSettings,
    messages: Option<Messages>,
) -> Result<Option<Console>, Box<dyn Error>> {
    let Ok(mut console) = registry.take::<Console>() else {
        return Ok(None);
    };
    console.add(registry.take::<GameCommands>().unwrap_or_default())?;
    if let Some(commands) = &chosen.commands {
        for command in console.limit(commands.iter().map(|name| &**name)) {
            tracing::warn!(command, "the console has no such command");
        }
    }
    if let Some(messages) = messages.filter(|_| chosen.messages) {
        console.show_messages(messages);
    }
    Ok(Some(console))
}

/// The server of someone who plays alone. It runs in the frames of the client.
pub type OwnServer = Rc<RefCell<Server>>;

/// Starts one game after another in the same client. After an error, the client goes on
/// with what it did before.
pub struct Games {
    maps: Rc<Maps>,
    /// For scripts that change. `None` if they can't.
    watch: Option<ScriptWatch>,
    map_format: Format,
    physics: physics_api::Backend,
    /// A program can do without.
    rigid: Option<rigid_api::Backend>,
    /// Those of the modules.
    entity_types: EntityTypes,
    languages: Languages,
    /// A program can do without the networks that it never uses.
    local: Result<LocalNetwork, NotRegistered>,
    online: Result<OnlineNetwork, NotRegistered>,
    secure: Result<SecureConnections, NotRegistered>,
    user_folder: Option<PathBuf>,
    /// Of someone who plays alone.
    allows_cheats: bool,
    record: Option<PathBuf>,
    record_texts: bool,
    first: First,
}

/// What the options ask for.
struct First {
    replay: Option<Recording>,
    connect: Option<String>,
    password: String,
    local_server: Option<SocketAddr>,
    map: Option<String>,
    place: Option<Place>,
}

impl Games {
    /// Starts what the options ask for. Returns the server if the player is alone.
    pub fn first(&self, client: &mut Client) -> Result<Option<OwnServer>, Box<dyn Error>> {
        let First {
            replay,
            connect,
            password,
            local_server,
            map,
            place,
        } = &self.first;
        if let Some(folder) = &self.record {
            // Better now than after an hour of playing.
            let made = std::fs::create_dir_all(folder);
            made.map_err(|error| format!("the folder for recordings can't be made: {error}"))?;
        }
        if let Some(recording) = replay {
            self.replay(client, recording.clone())?;
            Ok(None)
        } else if let Some(server) = local_server {
            let OnlineNetwork(network) = found(&self.online)?;
            let transport = network.open(ANY_LOCAL)?;
            self.enter(
                client,
                Contact::new(transport, *server),
                password.clone(),
                None,
            )?;
            Ok(None)
        } else if let Some(server) = connect {
            self.join_with(client, server, password.clone())?;
            Ok(None)
        } else {
            self.play(client, map.as_deref(), *place).map(Some)
        }
    }

    /// Plays alone in this map, or in the one that opens first. The player starts at the
    /// place instead of a spawn, if there is room.
    pub fn play(
        &self,
        client: &mut Client,
        map: Option<&str>,
        place: Option<Place>,
    ) -> Result<OwnServer, Box<dyn Error>> {
        self.play_after(client, map, place, |_| Ok(()))
    }

    /// The same, after something was done with the new server, such as restoring a saved
    /// game.
    fn play_after(
        &self,
        client: &mut Client,
        map: Option<&str>,
        place: Option<Place>,
        prepare: impl FnOnce(&mut Server) -> Result<(), Box<dyn Error>>,
    ) -> Result<OwnServer, Box<dyn Error>> {
        let LocalNetwork(network) = found(&self.local)?;
        let game = Hosted {
            map,
            place,
            max_players: 1,
        };
        let backends = (self.physics, self.rigid);
        let loaded = (self.map_format, backends, client.assets());
        // The scripts can remember something, so each game gets new ones.
        let own = (self.entity_types.clone(), &self.languages);
        let watch = self.watch.clone();
        let (mut server, address, mut live) =
            serve(own, network.as_ref(), &self.maps, watch, loaded, game)?;
        server.allow_cheats(self.allows_cheats);
        prepare(&mut server)?;
        if let Some(folder) = &self.record {
            let content = self
                .maps
                .rules_checksum(&actions(&self.maps, server.map().0));
            let has_talk = self.record_texts;
            if let Err(error) = server.record_in(folder, About { content, has_talk }) {
                tracing::warn!(%error, "this game goes on without a recording");
            }
        }
        let server = Rc::new(RefCell::new(server));
        let running = Rc::clone(&server);
        let companion: Companion = Box::new(move |now| {
            let mut server = running.borrow_mut();
            follow_scripts(&mut server, live.as_mut());
            server.update(now);
            server.next_tick()
        });
        let transport = network.open(ANY_LOCAL)?;
        self.enter(
            client,
            Contact::new(transport, address),
            String::new(),
            Some(companion),
        )?;
        Ok(server)
    }

    /// Joins a server, perhaps with `#` and the fingerprint of its key. Whether it
    /// answers shows later, in the frames of the client.
    pub fn join(&self, client: &mut Client, server: &str) -> Result<(), Box<dyn Error>> {
        self.join_with(client, server, String::new())
    }

    fn join_with(
        &self,
        client: &mut Client,
        server: &str,
        password: String,
    ) -> Result<(), Box<dyn Error>> {
        let Line {
            transport, address, ..
        } = self.call(server)?;
        self.enter(client, Contact::new(transport, address), password, None)
    }

    /// Prepares to talk to a server, perhaps with `#` and the fingerprint of its key.
    fn call(&self, server: &str) -> Result<Line, Box<dyn Error>> {
        let OnlineNetwork(network) = found(&self.online)?;
        let SecureConnections(secure) = found(&self.secure)?;
        let call = Call {
            server,
            port: game_shared::DEFAULT_PORT,
            folder: self.user_folder.as_deref(),
            must_be_known: false,
        };
        net_api::call::call(&**network, &**secure, call)
    }

    fn enter(
        &self,
        client: &mut Client,
        contact: Contact,
        password: String,
        companion: Option<Companion>,
    ) -> Result<(), Box<dyn Error>> {
        client.join(game_client::Connection {
            contact,
            password,
            companion,
            // The server says which actions there are.
            item_scripts: self.maps.item_scripts(&self.languages, &[]).0,
        })
    }
}

fn found<T>(part: &Result<T, NotRegistered>) -> Result<&T, String> {
    part.as_ref().map_err(NotRegistered::to_string)
}

/// What a server inside this program is for.
pub struct Hosted<'a> {
    /// Instead of the map that opens first.
    pub map: Option<&'a str>,
    /// Where the first player starts instead of a spawn, if there is room.
    pub place: Option<Place>,
    pub max_players: usize,
}

/// A server from [`host`].
pub struct Hosting {
    pub server: Server,
    pub address: SocketAddr,
    /// For [`follow_scripts`].
    pub scripts: Option<LiveScripts>,
    pub assets: Assets,
}

/// A server for players on this computer, with everything that the modules and the
/// project add. Someone has to keep the assets, so that the server follows a project's files.
pub fn host(
    registry: &mut Registry,
    network: &dyn Network,
    maps: &Maps,
    game: Hosted,
) -> Result<Hosting, Box<dyn Error>> {
    let (format, physics) = (registry.take()?, registry.take()?);
    let mut assets = maps.assets(registry.take().unwrap_or_default());
    if maps.project.is_some() {
        assets.watch()?;
    }
    let watch = maps.project.as_ref().map(ScriptWatch::start).transpose()?;
    let types = registry.take().unwrap_or_default();
    let languages = registry.take().unwrap_or_default();
    let loaded = (format, (physics, registry.take().ok()), &assets);
    let (server, address, live) = serve((types, &languages), network, maps, watch, loaded, game)?;
    Ok(Hosting {
        server,
        address,
        scripts: live,
        assets,
    })
}

/// What moves players, and what lets them fall if the program has that.
type Backends = (physics_api::Backend, Option<rigid_api::Backend>);

/// `own` are the entity types of the modules, and the languages of scripts.
fn serve(
    own: (EntityTypes, &Languages),
    network: &dyn Network,
    maps: &Maps,
    watch: Option<ScriptWatch>,
    (format, (physics, rigid), assets): (Format, Backends, &Assets),
    game: Hosted,
) -> Result<(Server, SocketAddr, Option<LiveScripts>), Box<dyn Error>> {
    let map = game.map.unwrap_or(maps.start());
    let loaded = maps.load(format, physics, assets, map)?;
    let (ground, checksum) = (loaded.map, loaded.checksum);
    let players = game.max_players;
    let (types, languages) = own;
    let (entity_types, live) = maps.with_live_scripts(types, languages.clone(), watch);
    let loaded = (&ground, checksum);
    let (mut server, address) = new_server(network, physics, entity_types, map, loaded, players)?;
    server.follow_player(Player::follow(assets));
    if let Some(rigid) = rigid {
        server.let_fall(rigid, &ground);
    }
    let actions = actions(maps, map);
    server.set_item_scripts(maps.item_scripts(languages, &actions).0);
    server.set_actions(actions);
    if let Some(place) = game.place {
        server.start_first(place.eye, place.yaw, place.pitch);
    }
    Ok((server, address, live))
}

/// The names of those that only the game knows, on this map.
fn actions(maps: &Maps, map: &str) -> Vec<String> {
    let (_, controls, _) = controls::load(maps.project.as_ref(), Some(map));
    controls.own().map(|name| name.to_string()).collect()
}

/// Takes over the scripts that have changed. Call it before each update of the server.
pub fn follow_scripts(server: &mut Server, scripts: Option<&mut LiveScripts>) {
    let Some(scripts) = scripts else { return };
    if let Some(changed) = scripts.changed() {
        server.change_entity_types(changed.types);
        let mistakes = server.reload_item_scripts(changed.items);
        scripts.log_mistakes(mistakes);
    }
}

/// Those that the project allows.
fn cameras(registry: &mut Registry, maps: &Maps) -> Result<Cameras, Box<dyn Error>> {
    let cameras: Cameras = registry.take().unwrap_or_default();
    let allowed = match &maps.project {
        Some(project) => project.cameras(&cameras.names())?,
        None => None,
    };
    Ok(cameras.allowed(allowed)?)
}

/// `assets` are for the models of the maps.
pub fn load_map(
    format: Format,
    physics: physics_api::Backend,
    maps: Rc<Maps>,
    assets: Assets,
) -> LoadMap {
    Box::new(move |name| {
        let loaded = maps.load(format, physics, &assets, name)?;
        Ok((loaded.map, loaded.checksum))
    })
}

/// A server inside this program, and where on the network to reach it. The map
/// comes with its name and checksum.
pub fn local_server(
    network: &dyn Network,
    physics: physics_api::Backend,
    entity_types: EntityTypes,
    map_name: &str,
    (map, map_checksum): (Map, u64),
    max_players: usize,
) -> Result<(Server, SocketAddr), Box<dyn Error>> {
    let map = (&map, map_checksum);
    new_server(network, physics, entity_types, map_name, map, max_players)
}

fn new_server(
    network: &dyn Network,
    physics: physics_api::Backend,
    entity_types: EntityTypes,
    map_name: &str,
    (map, map_checksum): (&Map, u64),
    max_players: usize,
) -> Result<(Server, SocketAddr), Box<dyn Error>> {
    let transport = network.open(ANY_LOCAL)?;
    let address = transport.address()?;
    let config = Config {
        map,
        map_name: map_name.into(),
        map_checksum,
        max_players,
        entity_types,
    };
    Ok((Server::new(transport, physics, config)?, address))
}
