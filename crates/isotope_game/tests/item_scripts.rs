// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Items with scripts in a whole game: a player notices at once what their own item does,
//! before the server says so, and only once.

mod unreliable;

use game_client::session::Session;
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use isotope_game::{MODULES, local_server};
use item_scripts::{ItemScripts, Times};
use net_api::Transport;
use net_memory::Network;
use physics_api::Command;
use script_api::Languages;
use std::net::SocketAddr;
use std::time::Duration;
use unreliable::Unreliable;
use world::{Detail, EntityType, EntityTypes, Item, Value};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
const ACTIONS: [&str; 2] = ["other", "ring"];

/// A bell that rings with each press, at most every 12 ticks.
const BELL: &str = r#"
state("rings", 0)
state("ready", 0)

function step(now)
	if pressed("ring") and now >= get("ready") then
		set("rings", get("rings") + 1)
		set("ready", now + 12)
		play_sound("ding", 40)
		play_sound("dong", 40)
		kick(5, 0, 0.2)
		tilt(get("rings"), 0)
		tell("rang", get("rings"))
	end
end"#;

/// A rattle that sounds every 3 ticks while the key is held.
const RATTLE: &str = r#"
state("rings", 0)
state("ready", 0)

function step(now)
	if held("ring") and now >= get("ready") then
		set("rings", get("rings") + 1)
		set("ready", now + 3)
		play_sound("rattle")
		tell("rang", get("rings"))
	end
end"#;

const MAP: &str = "isotope-map 1\nbox min -60 -60 -1 max 60 60 0 texture a\n\
                   spawn at -5 0 0\nspawn at 0 0 0";
const LOOK: Command = Command {
    forward: 0,
    side: 0,
    yaw: 0.0,
    pitch: 0.0,
    jump: false,
    duck: false,
    use_key: false,
    fire: false,
    reload: false,
};

fn scripts() -> ItemScripts {
    let mut registry = modules::assemble(&[&script_luau::LuauModule]).unwrap();
    let files = [("bell.luau", BELL), ("rattle.luau", RATTLE)];
    let files = files.map(|(name, text)| (name.to_string(), text.to_string()));
    let long = Duration::from_secs(20);
    let times = Times {
        step: long,
        call: long,
        load: long,
    };
    let languages = registry.slot::<Languages>();
    let (scripts, errors) =
        ItemScripts::new(files.into(), languages, &ACTIONS.map(String::from), times);
    assert!(errors.is_empty(), "{errors:?}");
    scripts
}

/// Gives the first player an item, and counts how often it tells that it rang.
fn host() -> EntityType {
    let host = EntityType::new("host", "").property("item", "", "Which one");
    let host = host.state("rang", 0.0, "How often");
    host.logic(|world, id| {
        let first = world.players().first().map(|player| player.id);
        if let Some(player) = first.filter(|player| world.held(*player).is_none()) {
            let item: String = world.get(id, "item")?;
            world.hold(player, Some(Item::new(&item).unwrap()));
        }
        while let Some(message) = world.take_message(id)? {
            let before: f64 = world.get(id, "rang")?;
            let count = Detail::Value(Value::from(before + 1.0));
            assert_eq!(message.values()[1], count);
            world.set(id, "rang", before + 1.0)?;
        }
        Ok(())
    })
}

struct Game {
    network: Network,
    server: Server,
    address: SocketAddr,
    players: Vec<Session>,
    now: Duration,
}

impl Game {
    /// The first player holds this item. Everyone has been there for a second.
    fn new(network: Network, item: &str, players: Vec<(Box<dyn Transport>, bool)>) -> Self {
        let text = format!("{MAP}\nentity host name host item {item}");
        let map = map_text::parse(text.as_bytes()).unwrap();
        let mut registry = modules::assemble(MODULES).unwrap();
        let mut types: EntityTypes = registry.take().unwrap();
        types.register(host()).unwrap();
        let physics = physics_classic::BACKEND;
        let (mut server, address) =
            local_server(&network, physics, types, "yard", (map, 1), 2).unwrap();
        server.set_actions(ACTIONS.map(String::from));
        server.set_item_scripts(scripts());
        let mut game = Self {
            network,
            server,
            address,
            players: Vec::new(),
            now: Duration::ZERO,
        };
        for (transport, has_scripts) in players {
            let load = |_: &str| Ok((map_text::parse(MAP.as_bytes()).unwrap(), 1));
            let session = Session::new(transport, game.address, physics, Box::new(load));
            let mut session = session.unwrap();
            if has_scripts {
                session.set_item_scripts(scripts());
            }
            game.players.push(session);
            // So that they join in this order.
            game.run(60, false);
        }
        game
    }

    fn alone(network: Network, item: &str) -> Self {
        let endpoint = Box::new(network.endpoint());
        Self::new(network, item, vec![(endpoint, true)])
    }

    /// What the players hear in each tick, in which the first one holds the key or not.
    fn run(&mut self, ticks: u32, rings: bool) -> Vec<Vec<Vec<String>>> {
        let tick = |_| {
            self.now += TICK;
            self.network.advance(TICK);
            self.server.update(self.now);
            let players = self.players.iter_mut().enumerate();
            let heard = players.map(|(i, player)| {
                player.hold(if rings && i == 0 { &["ring"] } else { &[] });
                player.update(self.now, LOOK).unwrap();
                let sounds = player.take_sounds().into_iter();
                sounds.map(|sound| sound.name().to_string()).collect()
            });
            heard.collect()
        };
        (0..ticks).map(tick).collect()
    }

    /// The same for the first player.
    fn hear(&mut self, ticks: u32, rings: bool) -> Vec<Vec<String>> {
        let heard = self.run(ticks, rings).into_iter();
        heard.map(|mut players| players.remove(0)).collect()
    }

    /// How often it rang, as the first player knows it.
    fn rings(&self) -> f32 {
        let (_, values) = self.players[0].own_item().unwrap();
        assert_eq!(values[0].0, "rings");
        values[0].1
    }

    fn rang(&self) -> f32 {
        let world = self.server.world();
        let host = world.find("host").next().unwrap();
        world.get::<f64>(host, "rang").unwrap() as f32
    }
}

#[test]
fn a_player_hears_their_own_item_with_the_key_and_once() {
    // 100 ms there and back, without and with lost packets, and then in each direction.
    for (delay, loss) in [(0, 0), (50, 0), (50, 5), (50, 20), (100, 0), (100, 20)] {
        let network = Network::with_faults(Duration::from_millis(delay), loss);
        let mut game = Game::alone(network, "bell");
        assert_eq!(game.rings(), 0.0);
        for ring in 1..=8 {
            let mut now = game.hear(1, true);
            assert_eq!(now.remove(0), ["ding", "dong"], "{delay} {loss}");
            assert_eq!(game.rings(), ring as f32);
            let (kick, tilt) = game.players[0].take_item_turns();
            assert_eq!(kick.map(|kick| kick.turn.up), Some(5.0));
            assert_eq!(tilt.up, ring as f32);
            let mut later = game.hear(10, true);
            later.extend(game.hear(30, false));
            assert!(later.concat().is_empty(), "{delay} {loss}: {later:?}");
            assert_eq!(game.players[0].take_item_turns().0, None);
        }
        assert_eq!((game.rings(), game.rang()), (8.0, 8.0));
    }
}

#[test]
fn an_item_that_sounds_all_the_time_agrees_with_the_server() {
    for (delay, loss) in [(0, 0), (20, 0), (50, 5), (50, 20), (100, 20)] {
        let network = Network::with_faults(Duration::from_millis(delay), loss);
        let mut game = Game::alone(network, "rattle");
        let first = game.hear(1, true);
        assert_eq!((first.concat().len(), game.rings()), (1, 1.0));
        let mut heard = 1 + game.hear(600, true).concat().len();
        heard += game.hear(60, false).concat().len();
        let rang = game.rang();
        assert!((190.0..=202.0).contains(&rang), "{delay} {loss}: {rang}");
        assert_eq!(game.rings(), rang, "{delay} {loss}");
        assert_eq!(heard as f32, rang, "{delay} {loss}");
    }
}

#[test]
fn packets_out_of_order_and_twice_do_not_repeat_a_sound() {
    let network = Network::with_faults(Duration::from_millis(50), 0);
    let endpoint = Box::new(Unreliable::new(network.endpoint()));
    let mut game = Game::new(network, "rattle", vec![(endpoint, true)]);
    let mut heard = game.hear(300, true).concat().len();
    heard += game.hear(120, false).concat().len();
    assert_eq!((game.rings(), heard as f32), (game.rang(), game.rang()));
}

#[test]
fn others_and_a_client_without_the_script_hear_what_the_server_says() {
    let network = Network::with_faults(Duration::from_millis(50), 0);
    let players = (0..2).map(|_| (Box::new(network.endpoint()) as Box<dyn Transport>, false));
    let players = players.collect();
    let mut game = Game::new(network, "bell", players);
    assert_eq!(game.players[0].own_item(), Some(("bell", vec![])));
    assert_eq!(game.players[1].own_item(), None);
    let at_once = game.run(1, true).remove(0);
    assert!(at_once.concat().is_empty());
    let later = game.run(30, false);
    for player in 0..2 {
        let mut heard: Vec<_> = later.iter().flat_map(|tick| &tick[player]).collect();
        heard.sort();
        assert_eq!(heard, ["ding", "dong"]);
    }
    assert_eq!(game.players[0].take_item_turns().1.up, 1.0);
}
