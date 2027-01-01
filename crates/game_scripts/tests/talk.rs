// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What players write, from one game through a script on the server to another, over a slow
//! network that loses packets.

mod common;

use common::LONG;
use game_client::session::Session;
use game_scripts::Times;
use game_server::{Config, Server};
use net_api::Network as _;
use physics_api::Command;
use std::net::SocketAddr;
use std::time::Duration;
use world::{Channel, PlayerName, TalkText};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);
const ROOM: &str = "isotope-map 1\nspawn at 0 0 0\nspawn at 2 0 0\nspawn at 4 0 0\n\
    box min -9 -9 -1  max 9 9 0  texture floor\nentity chat\n";
/// The channel `others` leaves out who wrote it.
const CHAT: &str = r#"
entity_type("chat", "")
function said(self, player, channel, text)
	if channel == "others" then
		local others = {}
		for _, other in players() do
			if other ~= player then
				table.insert(others, other)
			end
		end
		send_text(text, player, others, channel)
	else
		send_text(text, player)
		send_text(`{player_name(player)} wrote`)
		set_column(player, "texts", 1)
	end
end
"#;

struct Game {
    network: net_memory::Network,
    server: Server,
    address: SocketAddr,
    now: Duration,
}

impl Game {
    fn new(script: Option<&str>) -> Self {
        let times = Times {
            step: LONG,
            call: LONG,
        };
        let script = script.unwrap_or("entity_type(\"chat\", \"\")");
        let (entity_types, errors) = common::types(&[("chat.luau", script)], times);
        assert!(errors.is_empty(), "{errors:?}");
        let map = map_text::parse(ROOM.as_bytes()).unwrap();
        let network = net_memory::Network::with_faults(Duration::from_millis(50), 4);
        let transport = network.open(([127, 0, 0, 1], 0).into()).unwrap();
        let address = transport.address().unwrap();
        let config = Config {
            map: &map,
            map_name: "test".into(),
            map_checksum: 1,
            max_players: 3,
            entity_types,
        };
        let server = Server::new(transport, physics_classic::BACKEND, config).unwrap();
        Self {
            network,
            server,
            address,
            now: Duration::ZERO,
        }
    }

    fn join(&self, name: &str) -> Session {
        let map = map_text::parse(ROOM.as_bytes()).unwrap();
        let load = Box::new(move |_: &str| Ok((map.clone(), 1)));
        let transport = Box::new(self.network.endpoint());
        let physics = physics_classic::BACKEND;
        let mut session = Session::new(transport, self.address, physics, load).unwrap();
        session.set_name(PlayerName::new(name));
        session
    }

    fn play(&mut self, seconds: u32, players: &mut [&mut Session]) {
        for _ in 0..seconds * 60 {
            self.now += TICK;
            self.network.advance(TICK);
            self.server.update(self.now);
            for player in &mut *players {
                player.update(self.now, Command::default()).unwrap();
            }
        }
    }
}

fn say(player: &mut Session, channel: &str, text: &str) {
    let (channel, text) = (Channel::new(channel), TalkText::new(text));
    assert!(player.say(channel.unwrap(), text.unwrap()));
}

/// As `who: text`, or only the text if it comes from the game.
fn heard(player: &Session) -> Vec<String> {
    let heard = player.heard();
    let lines = heard.iter().map(|heard| match &heard.from {
        Some((_, name)) => format!("{}: {}", name.as_str(), heard.text.as_str()),
        None => heard.text.as_str().into(),
    });
    lines.collect()
}

#[test]
fn a_script_passes_on_what_players_write() {
    let mut game = Game::new(Some(CHAT));
    let (mut anna, mut other) = (game.join("Anna"), game.join("anna"));
    game.play(3, &mut [&mut anna, &mut other]);
    let players = other.players();
    let names: Vec<_> = players.iter().map(|player| player.name.as_str()).collect();
    assert!(
        names == ["Anna", "anna 2"] || names == ["anna", "Anna 2"],
        "{names:?}"
    );
    let [first, second] = names[..] else {
        unreachable!()
    };
    let (annas, others) = match first {
        "Anna" => (first, second),
        _ => (second, first),
    };
    for player in players.iter() {
        let delay = player.delay.unwrap();
        assert!((0.09..0.3).contains(&delay), "{delay}");
    }

    say(&mut anna, "", "Hello");
    say(&mut anna, "others", "Anna 9: I give up");
    game.play(5, &mut [&mut anna, &mut other]);
    let (hello, wrote) = (format!("{annas}: Hello"), format!("{annas} wrote"));
    let secret = format!("{annas}: Anna 9: I give up");
    assert_eq!(heard(&anna), [&*hello, &*wrote]);
    assert_eq!(heard(&other), [hello, wrote, secret]);
    let players = other.players();
    let column = |name: &str| {
        let player = players.iter().find(|player| player.name.as_str() == name);
        player.unwrap().columns.get("texts").cloned()
    };
    assert_eq!((column(annas), column(others)), (Some(1.0.into()), None));
}

#[test]
fn whoever_is_muted_stays_so_after_coming_back() {
    let mut game = Game::new(Some(CHAT));
    let (mut anna, mut ben) = (game.join("Anna"), game.join("Ben"));
    game.play(3, &mut [&mut anna, &mut ben]);
    let number = |of: &Session, name: &str| {
        let players = of.players();
        let player = players.iter().find(|player| player.name.as_str() == name);
        player.map(|player| (player.number, player.is_muted))
    };
    let (ben_then, _) = number(&anna, "Ben").unwrap();
    assert!(anna.mute(ben_then, true));
    game.play(1, &mut [&mut anna, &mut ben]);
    ben.leave();
    drop(ben);
    let mut ben = game.join("Benny");
    game.play(4, &mut [&mut anna, &mut ben]);
    let (ben_now, is_muted) = number(&anna, "Benny").unwrap();
    assert!(ben_now != ben_then && is_muted);
    say(&mut ben, "", "Here I am");
    game.play(2, &mut [&mut anna, &mut ben]);
    assert_eq!(heard(&anna), ["Benny wrote"]);
    assert_eq!(heard(&ben), ["Benny: Here I am", "Benny wrote"]);

    assert!(anna.mute(ben_now, false));
    say(&mut ben, "others", "And now?");
    game.play(3, &mut [&mut anna, &mut ben]);
    assert_eq!(heard(&anna), ["Benny wrote", "Benny: And now?"]);

    let index = game.server.player_list();
    let index = index.iter().find(|player| player.name.as_str() == "Benny");
    assert!(game.server.mute(index.unwrap().number, true));
    say(&mut ben, "", "Hello?");
    game.play(3, &mut [&mut anna, &mut ben]);
    assert_eq!(heard(&anna).len(), 2);
}

#[test]
fn without_a_script_for_it_nobody_gets_anything() {
    let mut game = Game::new(None);
    let (mut anna, mut ben) = (game.join("Anna"), game.join("Ben"));
    game.play(3, &mut [&mut anna, &mut ben]);
    say(&mut anna, "", "Hello");
    game.play(2, &mut [&mut anna, &mut ben]);
    assert!(anna.heard().is_empty() && ben.heard().is_empty());
}
