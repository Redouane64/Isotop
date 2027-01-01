// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Servers to choose from, in menus and on the command line.

use crate::found;
use crate::says::*;
use game_client::Client;
use modules::Registry;
use net_api::OnlineNetwork;
use server_list::{Listed, ServerList};
use std::error::Error;
use std::fmt::Write;
use std::time::{Duration, Instant};
use texts::Text;

/// How long the command line waits for answers.
const WAIT: Duration = Duration::from_secs(3);

/// Gives a menu the servers, as long as it shows them. `game` is the name of this one.
pub fn follow(
    list: &mut ServerList,
    client: &mut Client,
    network: Option<&OnlineNetwork>,
    game: &str,
    now: Duration,
) {
    for (address, is_favorite) in client.take_favored() {
        list.set_favorite(&address, is_favorite);
    }
    if !client.shows_servers() {
        return list.stop();
    }
    if let Some(OnlineNetwork(network)) = network {
        list.update(&**network, now);
    }
    let servers = list.list().into_iter().map(|listed| for_menu(listed, game));
    client.set_servers(servers.collect());
}

fn for_menu(listed: Listed, game: &str) -> menus::Server {
    let state = state(&listed);
    let is_known = listed.is_favorite || listed.is_recent;
    let about = listed.about.as_ref();
    menus::Server {
        state,
        players: about.map(|about| [about.players, about.places]),
        // One that doesn't answer may only not want to.
        can_join: about.is_none_or(|about| about.can_be_joined()),
        is_same_game: is_known || about.is_some_and(|about| about.is_of(game)),
        game: about.map(|about| about.game.clone()).unwrap_or_default(),
        map: about.map(|about| about.map.clone()).unwrap_or_default(),
        address: listed.address,
        name: listed.name,
        delay: listed.delay,
        is_favorite: listed.is_favorite,
        is_recent: listed.is_recent,
        is_nearby: listed.is_nearby,
    }
}

fn state(listed: &Listed) -> Text {
    match &listed.about {
        None if listed.is_silent => NO_ANSWER,
        None => "",
        Some(about) if !about.can_be_joined() => OTHER_VERSION,
        Some(about) if about.players == about.places => IS_FULL,
        Some(about) if about.has_password => HAS_PASSWORD,
        Some(_) => "",
    }
    .into()
}

/// Looks for servers on the network for some seconds. Returns a text for the terminal, with
/// those of all games.
pub fn find_servers(registry: &mut Registry) -> Result<String, Box<dyn Error>> {
    let network = registry.take::<OnlineNetwork>();
    let OnlineNetwork(network) = found(&network)?;
    let mut list = ServerList::default();
    let start = Instant::now();
    while start.elapsed() < WAIT {
        list.update(&**network, start.elapsed());
        std::thread::sleep(Duration::from_millis(1));
    }
    let list = list.list();
    if list.is_empty() {
        return Ok("found no servers on this network".into());
    }
    let mut text = String::new();
    for listed in &list {
        let Some(about) = &listed.about else { continue };
        // Strangers wrote these, and the quotation marks show where they end.
        write!(
            text,
            "{}  {:?}  game {:?}, map {:?}, players {}/{}, delay {} ms",
            listed.address,
            about.name,
            about.game,
            about.map,
            about.players,
            about.places,
            listed.delay.unwrap_or_default().as_millis()
        )?;
        let state = state(listed).to_string();
        let comma = if state.is_empty() { "" } else { ", " };
        writeln!(text, "{comma}{state}")?;
    }
    Ok(text.trim_end().into())
}
