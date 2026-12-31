// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Starts the game in any program that has its modules: the game itself, and the
//! editor to try out a map.

use assets::Assets;
use audio_api::{Audio, Group};
use camera_api::{Cameras, FIRST_PERSON};
use content::Maps;
use game_client::{Client, Companion, LoadMap};
use game_server::{Config, Server};
use glam::Vec3;
use hitboxes::Player;
use map_api::{Format, Map};
use modules::Registry;
use net_api::{LocalNetwork, Network, OnlineNetwork, SecureConnections};
use project::{MachineSettings, PlayerSettings};
use render_api::{Info, Renderers};
use std::error::Error;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};
use std::path::PathBuf;
use std::rc::Rc;
use world::EntityTypes;

const ANY_LOCAL: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);

#[derive(Default)]
pub struct Options {
    /// The server to join, perhaps with `#` and the fingerprint of its key.
    /// Without one, the player plays alone.
    pub connect: Option<String>,
    /// A server on this computer to join instead, from [`host`]. Nothing is encrypted.
    pub local_server: Option<SocketAddr>,
    /// Where to remember the keys of servers.
    pub user_folder: Option<PathBuf>,
    /// The maps of a project, or the built-in ones.
    pub maps: Maps,
    /// The map to play alone, instead of the one that opens first.
    pub map: Option<String>,
    /// Use only this renderer.
    pub renderer: Option<String>,
    pub player: PlayerSettings,
    /// Someone tries out a map: they look around at once, and Escape ends the game
    /// once the mouse is free.
    pub is_trial: bool,
    /// Where to start instead of a spawn when playing alone, if there is room.
    pub place: Option<Place>,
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
    /// With the settings of the player and this computer.
    pub fn with_settings(maps: Maps) -> Result<Self, project::Error> {
        let user_folder = project::user_folder();
        let (player, machine) = match &user_folder {
            Some(folder) => (project::load(folder)?, project::load(folder)?),
            None => (PlayerSettings::default(), MachineSettings::default()),
        };
        Ok(Self {
            user_folder,
            maps,
            renderer: machine.renderer.map(|name| name.to_string()),
            player,
            ..Self::default()
        })
    }
}

/// Prepares the client, and a server to play alone on if it needs one.
/// `on_renderer` runs when the renderer is ready.
pub fn start(
    registry: &mut Registry,
    options: Options,
    on_renderer: impl Fn(Info) + 'static,
) -> Result<Client, Box<dyn Error>> {
    let physics: physics_api::Backend = registry.take()?;
    let map_format: Format = registry.take()?;
    let renderers: Renderers = registry.take()?;
    let mut audio: Box<dyn Audio> = registry.take()?;
    let volume = options.player.volume;
    for (group, volume) in [
        (Group::Effects, volume.effects),
        (Group::Music, volume.music),
        (Group::Interface, volume.interface),
    ] {
        audio.set_volume(group, volume as f32);
    }
    let mut assets = options.maps.assets(registry.take().unwrap_or_default());
    if options.maps.project.is_some() {
        assets.watch()?;
    }
    let cameras = cameras(registry, &options.maps)?;
    let maps = Rc::new(options.maps);
    let (weapons, _) = maps.weapons();
    let (view_scripts, _) = view_scripts::load(&maps, registry);
    let mut companion: Option<Companion> = None;
    let mut pitch = 0.0;
    let (transport, server) = if let Some(server) = options.local_server {
        let OnlineNetwork(network) = registry.take()?;
        (network.open(ANY_LOCAL)?, server)
    } else if let Some(connect) = &options.connect {
        let OnlineNetwork(network) = registry.take()?;
        let SecureConnections(secure) = registry.take()?;
        let (host, fingerprint) = match connect.split_once('#') {
            Some((host, fingerprint)) => (host, Some(fingerprint)),
            None => (connect.as_str(), None),
        };
        let (server, name) = resolve(host)?;
        let any = match server {
            SocketAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
            SocketAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
        };
        let transport = network.open(SocketAddr::new(any, 0))?;
        let wanted = net_api::Server {
            address: server,
            name: &name,
            fingerprint,
            folder: options.user_folder.as_deref(),
        };
        (secure.join(transport, wanted)?, server)
    } else {
        let LocalNetwork(network) = registry.take()?;
        let game = Hosted {
            map: options.map.as_deref(),
            place: options.place,
            max_players: 1,
        };
        let loaded = (map_format, physics, &assets);
        let (mut local, address, up) = serve(registry, network.as_ref(), &maps, loaded, game)?;
        pitch = up;
        companion = Some(Box::new(move |now| {
            local.update(now);
        }));
        (network.open(ANY_LOCAL)?, address)
    };
    let mut client = Client::new(game_client::Config {
        transport,
        server,
        physics,
        load_map: load_map(map_format, physics, maps),
        assets,
        open_renderer: Box::new(move |target| {
            let renderer = renderers.open(options.renderer.as_deref(), target)?;
            on_renderer(renderer.info());
            Ok(renderer)
        }),
        audio,
        music: registry.take().unwrap_or_default(),
        companion,
        mouse_sensitivity: options.player.mouse_sensitivity as f32,
        use_hint: options.player.use_hint,
        weapons,
        view_scripts,
        cameras,
    })?;
    client.look_up(pitch);
    if options.is_trial {
        client.start_trial();
    }
    Ok(client)
}

/// What a server inside this program is for.
pub struct Hosted<'a> {
    /// Instead of the map that opens first.
    pub map: Option<&'a str>,
    /// Where the first player starts instead of a spawn, if there is room.
    pub place: Option<Place>,
    pub max_players: usize,
}

/// A server for players on this computer, with everything that the modules and the
/// project add. Also returns its address, how far up the first player looks, and the
/// assets, which someone has to keep so that the server follows a project's files.
pub fn host(
    registry: &mut Registry,
    network: &dyn Network,
    maps: &Maps,
    game: Hosted,
) -> Result<(Server, SocketAddr, f32, Assets), Box<dyn Error>> {
    let (format, physics) = (registry.take()?, registry.take()?);
    let mut assets = maps.assets(registry.take().unwrap_or_default());
    if maps.project.is_some() {
        assets.watch()?;
    }
    let loaded = (format, physics, &assets);
    let (server, address, up) = serve(registry, network, maps, loaded, game)?;
    Ok((server, address, up, assets))
}

fn serve(
    registry: &mut Registry,
    network: &dyn Network,
    maps: &Maps,
    (format, physics, assets): (Format, physics_api::Backend, &Assets),
    game: Hosted,
) -> Result<(Server, SocketAddr, f32), Box<dyn Error>> {
    let (entity_types, _) = maps.entity_types(registry);
    let map = game.map.unwrap_or(maps.start());
    let loaded = maps.load(format, physics, map)?;
    let players = game.max_players;
    let (mut server, address) = local_server(network, physics, entity_types, map, loaded, players)?;
    server.follow_player(Player::follow(assets));
    server.set_weapons(maps.weapons().0);
    let place = game.place;
    let place = place.filter(|place| server.start_first(place.eye, place.yaw));
    Ok((server, address, place.map_or(0.0, |place| place.pitch)))
}

/// Those that the project allows. That is first person only unless it says
/// otherwise, because its maps and rules may count on it.
fn cameras(registry: &mut Registry, maps: &Maps) -> Result<Cameras, Box<dyn Error>> {
    let cameras: Cameras = registry.take().unwrap_or_default();
    let allowed = match &maps.project {
        Some(project) => project.cameras(&cameras.names())?,
        None => None,
    };
    Ok(cameras.only(&allowed.unwrap_or(vec![FIRST_PERSON.name]))?)
}

/// Accepts `name`, `name:port`, `1.2.3.4:port`, `::1` and `[::1]:port`. Also
/// returns the name with its port, which is the same however it was written.
fn resolve(host: &str) -> Result<(SocketAddr, String), Box<dyn Error>> {
    let port = game_shared::DEFAULT_PORT;
    let (found, name) = match host.to_socket_addrs() {
        Ok(found) => (Ok(found), host.to_lowercase()),
        Err(_) => {
            let name = match host.contains(':') {
                true => format!("[{host}]:{port}"),
                false => format!("{host}:{port}"),
            };
            ((host, port).to_socket_addrs(), name.to_lowercase())
        }
    };
    let first = found.ok().and_then(|mut addresses| addresses.next());
    let first = first.ok_or_else(|| format!("cannot find the server {host:?}"))?;
    Ok((first, name))
}

pub fn load_map(format: Format, physics: physics_api::Backend, maps: Rc<Maps>) -> LoadMap {
    Box::new(move |name| Ok(maps.load(format, physics, name)?))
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
    let transport = network.open(ANY_LOCAL)?;
    let address = transport.address()?;
    let config = Config {
        map: &map,
        map_name: map_name.into(),
        map_checksum,
        max_players,
        entity_types,
    };
    Ok((Server::new(transport, physics, config)?, address))
}

#[cfg(test)]
mod tests {
    use super::resolve;

    /// Otherwise the key would be new again.
    #[test]
    fn a_server_has_one_name_however_it_was_written() {
        for (written, name) in [
            ("127.0.0.1", "127.0.0.1:27500"),
            ("127.0.0.1:27500", "127.0.0.1:27500"),
            ("127.0.0.1:5", "127.0.0.1:5"),
            ("::1", "[::1]:27500"),
            ("[::1]:27500", "[::1]:27500"),
            ("LocalHost", "localhost:27500"),
        ] {
            assert_eq!(resolve(written).unwrap().1, name);
        }
    }
}
