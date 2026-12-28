// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The parts of the game program that its tests need as well.

use game_client::LoadMap;
use game_server::{Config, Server};
use net_memory::Network;
use std::error::Error;
use std::net::SocketAddr;

pub fn load_map() -> LoadMap {
    Box::new(|name| {
        let file = content::map(name).ok_or_else(|| format!("this game has no map {name:?}"))?;
        Ok(((map_text::FORMAT.parse)(file)?, game_shared::checksum(file)))
    })
}

/// A server inside this program, and where on the network to reach it.
pub fn local_server(
    network: &Network,
    map_name: &str,
    max_players: usize,
) -> Result<(Server, SocketAddr), Box<dyn Error>> {
    let (map, map_checksum) = load_map()(map_name)?;
    let endpoint = network.endpoint();
    let address = endpoint.address();
    let config = Config {
        map: &map,
        map_name: map_name.into(),
        map_checksum,
        max_players,
    };
    let server = Server::new(Box::new(endpoint), physics_classic::BACKEND, config)?;
    Ok((server, address))
}
