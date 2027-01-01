// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Logic that pushes players, while nothing arrives from one of them.

use game_server::{Config, Server};
use game_shared::protocol::{ToClient, ToServer};
use net_api::{MAX_PACKET, Transport};
use std::time::Duration;
use world::{EntityType, EntityTypes, MAX_PUSH, Vec3};

#[test]
fn endless_pushes_never_make_a_packet_that_cannot_be_read() {
    let storm = EntityType::new("storm", "Pushes everyone").logic(|world, _| {
        let players: Vec<_> = world.players().iter().map(|player| player.id).collect();
        for player in players {
            assert!(world.push_player(player, Vec3::splat(f32::MAX)));
        }
        Ok(())
    });
    let mut entity_types = EntityTypes::default();
    entity_types.register(storm).unwrap();
    let map = b"isotope-map 1\nspawn at 0 0 0\nentity storm";
    let config = Config {
        map: &map_text::parse(map).unwrap(),
        map_name: "test".into(),
        map_checksum: 0,
        max_players: 1,
        entity_types,
    };
    let network = net_memory::Network::default();
    let endpoint = network.endpoint();
    let address = endpoint.address();
    let mut server = Server::new(Box::new(endpoint), physics_classic::BACKEND, config).unwrap();

    let mut client = network.endpoint();
    let hello = ToServer::Hello { nonce: 1 };
    client.send(address, &hello.encode()).unwrap();
    let mut snapshots = 0;
    for tick in 0..300 {
        server.update(Duration::from_secs(tick) / 60);
        let mut buffer = [0; MAX_PACKET];
        while let Some((size, _)) = client.receive(&mut buffer).unwrap() {
            let answer = match ToClient::decode(&buffer[..size]).unwrap() {
                ToClient::Challenge { nonce, token } => ToServer::Join {
                    nonce,
                    token,
                    password: String::new(),
                    name: None,
                    previous: None,
                },
                // The last that the server hears of this player.
                ToClient::Welcome { session, .. } => ToServer::Input {
                    session,
                    seen: 0,
                    last: 0,
                    commands: vec![],
                },
                ToClient::Snapshot { snapshot, .. } => {
                    snapshots += 1;
                    assert!(snapshot.you.velocity.max_element() <= MAX_PUSH);
                    continue;
                }
                ToClient::Rows { .. } | ToClient::Delays { .. } => continue,
                other => panic!("{other:?}"),
            };
            client.send(address, &answer.encode()).unwrap();
        }
    }
    assert!(snapshots > 100, "{snapshots}");
}
