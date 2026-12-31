// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Whole conversations: a real server with hostile clients, and a real client
//! with a hostile server.
//!
//! Tokens, sessions and nonces are random, so an input cannot contain them. The
//! hostile side writes in what it was sent, as an attacker would.

use super::packets::{command, given, to_client, to_server};
use crate::mutate::{Frame, frame, frames};
use crate::{Shape, Target};
use game_client::session::Session;
use game_server::{Config, Server};
use game_shared::protocol::*;
use game_shared::{TICK_SECONDS, TICKS_PER_SECOND};
use item_scripts::{ItemScripts, Times};
use map_api::Map;
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use script_api::Languages;
use std::net::SocketAddr;
use std::sync::LazyLock;
use std::time::Duration;
use weapons::Weapon;
use world::{EntityType, EntityTypes};

const HOSTILE_CLIENTS: u8 = 3;
/// A frame of this kind lets time pass. The others hold a packet, from the
/// hostile client of that number.
const WAIT: u8 = 3;
const KINDS: u8 = 4;
/// Where every packet has its kind, and the two numbers behind it.
const KIND: usize = 4;
const FIRST: usize = 5;
const SECOND: usize = 13;

static MAP: LazyLock<Map> = LazyLock::new(|| {
    let machines = content::map("machines").unwrap();
    map_text::parse(&[machines, b"\nentity armer\n"].concat()).unwrap()
});

/// One of each kind, for as many players.
const WEAPONS: [&str; 4] = [
    "kind = \"bullets\"\nmodel = \"a\"\npellets = 9\nspread = 20\nspare = 90\nsounds.fire = \"a\"",
    "kind = \"melee\"\nmodel = \"a\"\nautomatic = true\nactions.fire = \"a\"",
    "kind = \"projectile\"\nmodel = \"a\"\ndamage = 9\nautomatic = true\nsounds.empty = \"a\"",
    "kind = \"thrown\"\nmodel = \"a\"\nbounces = true\nspare = 90\nreload_seconds = 0.1\n\
     explosion = { after = 0.5, radius = 9, damage = 9 }",
];

/// Of the item `a`, which comes with every weapon.
const ITEM_SCRIPT: &str = "
state('uses', 0)
function step(now)
	if pressed('flare') or held('open-map') then
		set('uses', get('uses') + 1)
		tilt(9, now % 90)
		act('wave')
		play_sound('click')
		tell('used', get('uses'))
	end
end";

/// Gives everyone a weapon.
fn armer() -> EntityType {
    EntityType::new("armer", "").logic(|world, _| {
        let players: Vec<_> = world.players().iter().map(|player| player.id).collect();
        for player in players {
            if world.weapon(player).is_none() {
                let number = player.to_bits() as usize % WEAPONS.len();
                world.arm(player, Some(&number.to_string()))?;
            }
        }
        Ok(())
    })
}

pub const SERVER: Target = Target {
    name: "server",
    readers: &["game_server::Server::receive"],
    shape: Shape::Frames,
    seeds: || {
        let packets = to_server();
        let from = |client, range| -> Vec<u8> {
            let packets: &[ToServer] = &packets[range];
            let frames = packets.iter().map(|p| frame(client, &p.encode()));
            frames.collect::<Vec<_>>().concat()
        };
        vec![
            from(0, 0..5),
            // All at once, and one that is dropped for its silence.
            [
                from(0, 0..2),
                from(1, 0..2),
                from(2, 0..4),
                frame(WAIT, &[255]),
                from(0, 2..5),
                from(1, 0..4),
            ]
            .concat(),
        ]
    },
    max_len: 16 << 10,
    max_memory: 1 << 20,
    max_time: Duration::from_secs(10),
    run: run_server,
};

struct Client {
    endpoint: Endpoint,
    token: [u8; 8],
    session: [u8; 8],
    last_snapshot: Option<Snapshot>,
}

impl Client {
    fn new(network: &Network) -> Self {
        Self {
            endpoint: network.endpoint(),
            token: [0; 8],
            session: [0; 8],
            last_snapshot: None,
        }
    }

    /// Reads what the server sent, which must always be valid.
    fn receive(&mut self) {
        let mut buffer = [0; MAX_PACKET + 1];
        while let Some((size, _)) = self.endpoint.receive(&mut buffer).unwrap() {
            match ToClient::decode(&buffer[..size]).expect("the server sends valid packets") {
                ToClient::Challenge { token, .. } => self.token = token.to_le_bytes(),
                ToClient::Welcome { session, .. } => self.session = session.to_le_bytes(),
                ToClient::Snapshot { snapshot, .. } => self.last_snapshot = Some(snapshot),
                ToClient::Refused { .. }
                | ToClient::Sounds { .. }
                | ToClient::Effects { .. }
                | ToClient::Texts { .. }
                | ToClient::Items { .. }
                | ToClient::Music { .. }
                | ToClient::Flights { .. }
                | ToClient::Bursts { .. }
                | ToClient::Bye { .. } => {}
            }
        }
    }

    fn send(&mut self, to: SocketAddr, packet: &[u8]) {
        let mut packet = packet.to_vec();
        match packet.get(KIND) {
            Some(1) => write(&mut packet, SECOND, self.token),
            Some(2 | 3) => write(&mut packet, FIRST, self.session),
            _ => {}
        }
        self.endpoint.send(to, &packet).unwrap();
    }
}

fn write(packet: &mut [u8], at: usize, value: [u8; 8]) {
    if let Some(place) = packet.get_mut(at..at + 8) {
        place.copy_from_slice(&value);
    }
}

/// Whatever the others do, someone who plays fair must stay in the game.
fn run_server(input: &[u8]) -> bool {
    let network = Network::default();
    let endpoint = network.endpoint();
    let address = endpoint.address();
    let mut registry = modules::assemble(&[&mechanisms::MechanismsModule]).unwrap();
    let mut entity_types: EntityTypes = registry.take().unwrap();
    entity_types.register(armer()).unwrap();
    let config = Config {
        map: &MAP,
        map_name: "room".into(),
        map_checksum: 0,
        max_players: usize::from(HOSTILE_CLIENTS),
        entity_types,
    };
    let mut server = Server::new(Box::new(endpoint), physics_classic::BACKEND, config).unwrap();
    let weapons = WEAPONS.iter().enumerate().map(|(number, text)| {
        let weapon = Weapon::read(text.as_bytes(), TICKS_PER_SECOND).unwrap();
        (number.to_string(), weapon)
    });
    server.set_weapons(weapons.collect());
    let actions = ["flare", "open-map"].map(String::from);
    let files = vec![("a.luau".into(), ITEM_SCRIPT.into())];
    let mut registry = modules::assemble(&[&script_luau::LuauModule]).unwrap();
    let languages = registry.slot::<Languages>();
    let (scripts, errors) = ItemScripts::new(files, languages, &actions, Times::default());
    assert!(errors.is_empty(), "{errors:?}");
    server.set_actions(actions);
    server.set_item_scripts(scripts);
    let mut now = Duration::ZERO;
    let mut fair = Client::new(&network);
    for message in &to_server()[..2] {
        fair.send(address, &message.encode());
        server.update(now);
        fair.receive();
    }
    let mut clients: Vec<Client> = (0..HOSTILE_CLIENTS)
        .map(|_| Client::new(&network))
        .collect();
    let mut last = 0;
    // The end leaves time for a snapshot after the last frame.
    let end = [&[0][..]; 4].map(|content| Frame {
        kind: WAIT,
        content,
    });
    for Frame { kind, content } in frames(input).into_iter().chain(end) {
        now += Duration::from_secs_f32(TICK_SECONDS);
        match kind % KINDS {
            WAIT => now += Duration::from_millis(50) * content.first().copied().unwrap_or(0).into(),
            client => clients[usize::from(client)].send(address, content),
        }
        last += 1;
        let input = ToServer::Input {
            session: 0,
            last,
            commands: vec![given()],
        };
        fair.send(address, &input.encode());
        server.update(now);
        clients.iter_mut().for_each(Client::receive);
        fair.receive();
    }
    assert!(server.player_count() <= usize::from(HOSTILE_CLIENTS));
    let snapshot = fair.last_snapshot.expect("a snapshot arrived");
    assert!(last - snapshot.command < 20, "{last} {}", snapshot.command);
    server.malformed_packets() == 0
}

pub const CLIENT: Target = Target {
    name: "client",
    readers: &["game_client::session::Session::receive"],
    shape: Shape::Frames,
    seeds: || {
        let packets = to_client();
        let play = packets[..6].iter().map(|p| frame(0, &p.encode()));
        vec![play.collect::<Vec<_>>().concat()]
    },
    max_len: 16 << 10,
    max_memory: 1 << 20,
    max_time: Duration::from_secs(10),
    run: run_client,
};

fn run_client(input: &[u8]) -> bool {
    let network = Network::default();
    let mut server = network.endpoint();
    let endpoint = network.endpoint();
    let client = endpoint.address();
    let mut session = Session::new(
        Box::new(endpoint),
        server.address(),
        physics_classic::BACKEND,
        Box::new(|name| match name {
            "room" => Ok((MAP.clone(), 0)),
            _ => Err("no such map".into()),
        }),
    )
    .unwrap();
    let pistol = b"kind = \"bullets\"\nmodel = \"pistol\"\nautomatic = true\nsounds.fire = \"a\"";
    let pistol = Weapon::read(pistol, TICKS_PER_SECOND).unwrap();
    session.set_weapons([("pistol".into(), pistol)].into());
    let mut now = Duration::ZERO;
    let mut nonce = [0; 8];
    if session.update(now, command()).is_err() {
        return false;
    }
    for Frame { kind, content } in frames(input) {
        let mut buffer = [0; MAX_PACKET + 1];
        while let Some((size, _)) = server.receive(&mut buffer).unwrap() {
            let packet = ToServer::decode(&buffer[..size]).expect("the client sends valid packets");
            if let ToServer::Hello { nonce: n } = packet {
                nonce = n.to_le_bytes();
            }
        }
        now += Duration::from_secs_f32(TICK_SECONDS);
        if kind % KINDS == WAIT {
            now += Duration::from_millis(50) * content.first().copied().unwrap_or(0).into();
        } else {
            let mut packet = content.to_vec();
            if matches!(packet.get(KIND), Some(128..=130)) {
                write(&mut packet, FIRST, nonce);
            }
            server.send(client, &packet).unwrap();
        }
        if session.update(now, command()).is_err() {
            return false;
        }
        if let Some(player) = session.player() {
            assert!(player.position.is_finite() && player.velocity.is_finite());
        }
        assert!(session.eye(now).is_none_or(|e| e.is_finite()));
        for figure in session.figures(now) {
            assert!(figure.position.is_finite() && figure.yaw.is_finite());
        }
    }
    session.player().is_some()
}
