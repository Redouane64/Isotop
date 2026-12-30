// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The game, whatever modules it is made of. Tests run it with other ones.

use audio_api::Audio;
use content::Maps;
use game_client::{Client, Companion, LoadMap};
use game_server::{Config, Server};
use map_api::{Format, Map};
use modules::{Module, Registry};
use net_api::{LocalNetwork, Network, OnlineNetwork};
use project::PlayerSettings;
use render_api::{Info, Renderers};
use std::error::Error;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};
use std::rc::Rc;
use world::EntityTypes;

/// What the game is made of. Renderers are in order of preference, and Cargo
/// features leave them and the scripting language out.
pub const MODULES: &[&dyn Module] = &[
    #[cfg(feature = "gl")]
    &render_gl::GlModule,
    #[cfg(feature = "soft")]
    &render_soft::SoftModule,
    &platform_winit::WinitModule,
    &audio_mixer::MixerModule,
    &net_udp::UdpModule,
    &net_memory::MemoryModule,
    &physics_classic::ClassicModule,
    &map_text::TextModule,
    &material_toml::MaterialModule,
    &texture_png::PngModule,
    &sound_wav::WavModule,
    &model_gltf::GltfModule,
    &ui::FontModule,
    &mechanisms::MechanismsModule,
    #[cfg(feature = "luau")]
    &script_luau::LuauModule,
];

const ANY_LOCAL: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);

#[derive(Default)]
pub struct Options {
    /// The server to join. Without one, the player plays alone.
    pub connect: Option<String>,
    /// The maps of a project, or the built-in ones.
    pub maps: Maps,
    /// The map to play alone, instead of the one that opens first.
    pub map: Option<String>,
    /// Use only this renderer.
    pub renderer: Option<String>,
    pub player: PlayerSettings,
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
    let audio: Box<dyn Audio> = registry.take()?;
    let mut assets = options.maps.assets(registry.take().unwrap_or_default())?;
    if options.maps.project.is_some() {
        assets.watch()?;
    }
    let maps = Rc::new(options.maps);
    let mut companion: Option<Companion> = None;
    let (transport, server) = if let Some(host) = &options.connect {
        let OnlineNetwork(network) = registry.take()?;
        let server = resolve(host)?;
        let any = match server {
            SocketAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
            SocketAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
        };
        (network.open(SocketAddr::new(any, 0))?, server)
    } else {
        let LocalNetwork(network) = registry.take()?;
        // A game may have no entity types.
        let entity_types: EntityTypes = registry.take().unwrap_or_default();
        let map = options.map.as_deref().unwrap_or(maps.start());
        let loaded = maps.load(map_format, physics, map)?;
        let (mut local, address) =
            local_server(network.as_ref(), physics, entity_types, map, loaded, 1)?;
        companion = Some(Box::new(move |now| {
            local.update(now);
        }));
        (network.open(ANY_LOCAL)?, address)
    };
    let client = Client::new(game_client::Config {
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
        companion,
        mouse_sensitivity: options.player.mouse_sensitivity as f32,
    })?;
    Ok(client)
}

/// Accepts `name`, `name:port`, `1.2.3.4:port`, `::1` and `[::1]:port`.
fn resolve(host: &str) -> Result<SocketAddr, Box<dyn Error>> {
    let found = match host.to_socket_addrs() {
        Ok(found) => Ok(found),
        Err(_) => (host, game_shared::DEFAULT_PORT).to_socket_addrs(),
    };
    let first = found.ok().and_then(|mut addresses| addresses.next());
    first.ok_or_else(|| format!("cannot find the server {host:?}").into())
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
