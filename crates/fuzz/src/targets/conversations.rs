// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Whole conversations: a real server with hostile clients, and a real client
//! with a hostile server.
//!
//! Tokens, sessions and nonces are random, so an input cannot contain them. The
//! hostile side writes in what it was sent, as an attacker would.

use super::packets::{command, given, offer, piece, to_client, to_server};
use super::scripts::item_scripts;
use crate::mutate::{Frame, frame, frames};
use crate::{Shape, Target};
use game_client::session::Session;
use game_client::transfer::Transfer;
use game_server::{Config, Download, Server};
use game_shared::TICK_SECONDS;
use game_shared::protocol::*;
use map_api::Map;
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use std::net::SocketAddr;
use std::sync::LazyLock;
use std::time::Duration;
use world::{Burst, EntityType, EntityTypes, Item, Projectile};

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
    map_text::parse(&[machines, b"\nentity giver\n"].concat()).unwrap()
});

/// Of the item that everyone holds.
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

/// Gives everyone the item, and throws a ball whenever someone uses it.
fn giver() -> EntityType {
    EntityType::new("giver", "").logic(|world, id| {
        let players = world.players().to_vec();
        for player in &players {
            if world.held(player.id).is_none() {
                world.hold(player.id, Item::new("a").ok());
            }
        }
        for _ in 0..world.messages_waiting(id)? {
            world.take_message(id)?;
            for player in &players {
                let place = player.state.eye();
                // Someone can fall out of the map.
                let _ = world.launch(Projectile {
                    model: Item::new("ball").unwrap(),
                    position: place,
                    velocity: player.direction * 9.0,
                    by: Some(player.id),
                    owner: Some(id),
                    falls: true,
                    bounces: player.id.to_bits() % 2 == 0,
                    after_ticks: Some(30),
                });
                for found in world.reach_entities(place, 9.0, None) {
                    world.strike(found.who, found.share, found.way, Some(player.id));
                }
            }
        }
        while let Some((_, place)) = world.take_flight_end(id)? {
            if let Ok(burst) = Burst::new(place, 1.0, &[]) {
                world.burst(burst);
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
            from(0, 0..8),
            // Asks for the download, before and after it joins.
            [from(0, 0..1), from(0, 8..10), from(0, 1..4), from(0, 8..10)].concat(),
            // An order, which is then repeated after its answer.
            [
                from(0, 0..1),
                from(0, 2..3),
                frame(WAIT, &[9]),
                from(0, 2..3),
            ]
            .concat(),
            // All at once, and one that is dropped for its silence.
            [
                from(0, 0..2),
                from(1, 0..2),
                from(2, 0..5),
                frame(WAIT, &[255]),
                from(0, 2..8),
                from(1, 0..5),
            ]
            .concat(),
        ]
    },
    max_len: 16 << 10,
    max_memory: 2 << 20,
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
                | ToClient::Lamps { .. }
                | ToClient::Strengths { .. }
                | ToClient::Lights { .. }
                | ToClient::Bodies { .. }
                | ToClient::Flights { .. }
                | ToClient::Ongoing { .. }
                | ToClient::SoundAreas { .. }
                | ToClient::Shapes { .. }
                | ToClient::Bursts { .. }
                | ToClient::Marks { .. }
                | ToClient::Steps { .. }
                | ToClient::CheatAnswer { .. }
                | ToClient::Talked { .. }
                | ToClient::Rows { .. }
                | ToClient::Delays { .. }
                | ToClient::Offer { .. }
                | ToClient::Piece { .. }
                | ToClient::Administered { .. }
                | ToClient::Bye { .. } => {}
            }
        }
    }

    fn send(&mut self, to: SocketAddr, packet: &[u8]) {
        let mut packet = packet.to_vec();
        match packet.get(KIND) {
            // Joining, asking for the download, and orders.
            Some(1 | 4 | 5 | 7) => write(&mut packet, SECOND, self.token),
            Some(2 | 3 | 6 | 8) => write(&mut packet, FIRST, self.session),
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
    entity_types.register(giver()).unwrap();
    let config = Config {
        map: &MAP,
        map_name: "room".into(),
        map_checksum: 0,
        max_players: usize::from(HOSTILE_CLIENTS),
        entity_types,
    };
    let mut server = Server::new(Box::new(endpoint), physics_classic::BACKEND, config).unwrap();
    let actions = ["flare", "open-map"].map(String::from);
    server.set_item_scripts(item_scripts(&["a"], ITEM_SCRIPT, &actions));
    server.set_actions(actions);
    server.allow_cheats(true);
    // As in the packets.
    server.set_administration_password(Some("secret"));
    let offer = offer();
    let bytes = vec![1; offer.size as usize].into();
    server.offer(Download { offer, bytes }, 1 << 20);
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
            seen: 0,
            last,
            commands: vec![given()],
        };
        fair.send(address, &input.encode());
        server.update(now);
        for order in server.take_orders() {
            server.answer_order(order.id, &order.text.repeat(99));
        }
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
    readers: &["game_client::session::messages_from"],
    shape: Shape::Frames,
    seeds: || {
        let packets = to_client();
        let play = packets[..6].iter().map(|p| frame(0, &p.encode()));
        let others = packets.iter().filter(|packet| {
            matches!(
                packet,
                ToClient::CheatAnswer { .. }
                    | ToClient::Lights { .. }
                    | ToClient::Ongoing { .. }
                    | ToClient::SoundAreas { .. }
                    | ToClient::Bodies { .. }
            )
        });
        let play = play.chain(others.map(|p| frame(0, &p.encode())));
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
    let actions = ["flare", "open-map"].map(String::from);
    session.set_item_scripts(item_scripts(&["torch"], ITEM_SCRIPT, &actions));
    let mut now = Duration::ZERO;
    let mut nonce = [0; 8];
    let mut has_cheated = false;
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
        if session.allows_cheats() && !has_cheated {
            session.cheat(Cheat::GoTo(glam::Vec3::ZERO)).unwrap();
            has_cheated = true;
        }
        assert!(session.take_cheat_answers().len() <= 1);
        if let Some(player) = session.player() {
            assert!(player.position.is_finite() && player.velocity.is_finite());
        }
        assert!(session.eye(now).is_none_or(|e| e.is_finite()));
        let movers = session.shown_movers(now);
        assert!(movers.iter().all(|m| m.place().is_finite()));
        for figure in session.figures(now) {
            assert!(figure.position.is_finite() && figure.yaw.is_finite());
        }
        for light in session.lights(now, [1.0, 0.5]) {
            let way = light.direction.map_or(glam::Vec3::X, |(way, _)| way);
            assert!(light.place.is_finite() && light.color.is_finite() && way.is_finite());
        }
        for humming in session.ongoing(now) {
            assert!(humming.place.is_none_or(|place| place.is_finite()));
        }
    }
    session.player().is_some()
}

pub const DOWNLOAD: Target = Target {
    name: "transfer",
    readers: &["game_client::session::messages_from"],
    shape: Shape::Frames,
    seeds: || {
        let challenge = ToClient::Challenge { nonce: 7, token: 9 };
        let offer = ToClient::Offer {
            nonce: 7,
            offer: Some(offer()),
        };
        // The player has the first half.
        let pieces = [3, 2, 1].map(piece);
        let packets = [&challenge, &offer, &challenge].into_iter().chain(&pieces);
        let frames = packets.map(|p| frame(0, &p.encode()));
        vec![frames.collect::<Vec<_>>().concat()]
    },
    max_len: 16 << 10,
    max_memory: 1 << 20,
    max_time: Duration::from_secs(10),
    run: run_download,
};

/// Someone asks a hostile server what it offers, and then downloads the second half of it.
fn run_download(input: &[u8]) -> bool {
    let network = Network::default();
    let mut server = network.endpoint();
    let endpoint = network.endpoint();
    let mut client = endpoint.address();
    let mut transfer = Transfer::ask(Box::new(endpoint), server.address()).unwrap();
    let mut wanted: Option<(Offer, u64)> = None;
    let mut taken = 0;
    let mut now = Duration::ZERO;
    let mut nonce = [0; 8];
    if transfer.update(now).is_err() {
        return false;
    }
    for Frame { kind, content } in frames(input) {
        let mut buffer = [0; MAX_PACKET + 1];
        while let Some((size, _)) = server.receive(&mut buffer).unwrap() {
            let packet = ToServer::decode(&buffer[..size]).expect("the client sends valid packets");
            match (packet, &wanted) {
                (ToServer::Hello { nonce: n }, _) => nonce = n.to_le_bytes(),
                (ToServer::AskOffer { .. }, None) => {}
                (ToServer::Fetch { first, wanted, .. }, Some((offer, _))) => {
                    let last = first + (u64::BITS - 1 - wanted.leading_zeros());
                    assert!(wanted & 1 == 1 && last < offer.pieces());
                }
                (packet, _) => panic!("{packet:?} makes no sense now"),
            }
        }
        now += Duration::from_secs_f32(TICK_SECONDS);
        if kind % KINDS == WAIT {
            now += Duration::from_millis(50) * content.first().copied().unwrap_or(0).into();
        } else {
            let mut packet = content.to_vec();
            if matches!(packet.get(KIND), Some(128 | 129 | 141 | 142)) {
                write(&mut packet, FIRST, nonce);
            }
            if let (Some(142), Some((offer, _))) = (packet.get(KIND), &wanted) {
                write(&mut packet, SECOND, offer.id().to_le_bytes());
            }
            server.send(client, &packet).unwrap();
        }
        if transfer.update(now).is_err() {
            return false;
        }
        if let Some((offer, from)) = &wanted {
            taken += transfer.take().len() as u64;
            assert_eq!(from + taken, transfer.progress());
            assert_eq!(transfer.is_done(), transfer.progress() == offer.size);
        } else if let Some(Some(offer)) = transfer.offer() {
            let (offer, from) = (offer.clone(), offer.size / 2);
            let endpoint = network.endpoint();
            client = endpoint.address();
            transfer =
                Transfer::fetch(Box::new(endpoint), server.address(), offer.clone(), from).unwrap();
            wanted = Some((offer, from));
            // The greeting has to be there before the next packet.
            if transfer.update(now).is_err() {
                return false;
            }
        }
    }
    wanted.is_some() && transfer.is_done()
}
