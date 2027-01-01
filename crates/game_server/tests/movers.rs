// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! When players are told that something moves, among a lot that is gone.

use game_server::{Config, Server};
use game_shared::TICKS_PER_SECOND;
use game_shared::protocol::{Given, Moment, ToClient, ToServer};
use net_api::{MAX_PACKET, Transport};
use net_memory::Network;
use physics_api::{Command, Motion, Pose};
use std::time::Duration;
use world::{EntityType, EntityTypes, Vec3};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
/// Several times as many as fit in one snapshot.
const GONE: usize = 200;
/// The tick at which the lift starts.
const START: u32 = 100;

/// How many ticks after its start a new player is told about a lift nearby, if everything
/// else in the map was removed before. The player says that a snapshot arrived this many
/// ticks later, or never.
fn told_after(answer: Option<usize>) -> Option<u32> {
    let mut text = String::from(
        "isotope-map 1\nspawn at 0 0 0\nbox min -9 -9 -1 max 90 90 0 texture a\n\
         entity lift name lift\nbox min 3 0 0 max 4 1 0.2 texture a entity lift\n",
    );
    for i in 0..GONE {
        let (x, y) = (20 + i % 20 * 2, 20 + i / 20 * 2);
        let (right, back) = (x + 1, y + 1);
        text += &format!(
            "entity coin name coin{i}\n\
             box min {x} {y} 0 max {right} {back} 1 texture a entity coin{i}\n"
        );
    }
    let map = map_text::parse(text.as_bytes()).unwrap();
    let mut entity_types = EntityTypes::default();
    let coin = EntityType::new("coin", "").logic(|world, id| world.remove(id));
    let lift = EntityType::new("lift", "").logic(|world, id| {
        if world.tick() == START {
            let motion = Motion::line(Pose::HOME, Vec3::Z * 50.0, START, 0.01);
            world.body_mut(id)?.motion = motion;
        }
        Ok(())
    });
    entity_types.register(coin).unwrap();
    entity_types.register(lift).unwrap();
    let network = Network::default();
    let endpoint = network.endpoint();
    let address = endpoint.address();
    let config = Config {
        map: &map,
        map_name: "test".into(),
        map_checksum: 0,
        max_players: 1,
        entity_types,
    };
    let mut server = Server::new(Box::new(endpoint), physics_classic::BACKEND, config).unwrap();
    let mut now = Duration::ZERO;
    while server.world().tick() < START - 5 {
        server.update(now);
        now += TICK;
    }

    let mut client = network.endpoint();
    let mut packet = ToServer::Hello { nonce: 1 };
    // The last snapshot after each tick.
    let mut arrived = vec![0];
    for last in 1..10 * TICKS_PER_SECOND {
        client.send(address, &packet.encode()).unwrap();
        server.update(now);
        now += TICK;
        let mut newest = *arrived.last().unwrap();
        let mut buffer = [0; MAX_PACKET];
        while let Some((size, _)) = client.receive(&mut buffer).unwrap() {
            match ToClient::decode(&buffer[..size]).unwrap() {
                ToClient::Challenge { nonce, token } => {
                    packet = ToServer::Join {
                        nonce,
                        token,
                        password: String::new(),
                        name: None,
                        previous: None,
                    }
                }
                ToClient::Welcome { session, .. } => {
                    packet = ToServer::Input {
                        session,
                        seen: 0,
                        last: 0,
                        commands: Vec::new(),
                    }
                }
                ToClient::Snapshot { snapshot, .. } => {
                    newest = snapshot.tick;
                    // The first in the map.
                    if snapshot.motions.iter().any(|(mover, _)| *mover == 0) {
                        return Some(newest - START);
                    }
                }
                _ => {}
            }
        }
        arrived.push(newest);
        if let ToServer::Input {
            seen,
            last: number,
            commands,
            ..
        } = &mut packet
        {
            let ago = answer.and_then(|answer| arrived.len().checked_sub(1 + answer));
            *seen = ago.map_or(0, |i| arrived[i]);
            *number = last;
            *commands = vec![Given {
                command: Command::default(),
                view: Moment::default(),
                actions: 0,
            }];
        }
    }
    None
}

#[test]
fn what_is_gone_does_not_keep_a_lift_from_being_told() {
    // Without delay, after a tenth of a second, half of one, longer than a server
    // remembers, and never.
    for answer in [Some(0), Some(6), Some(30), Some(70), None] {
        let after = told_after(answer).unwrap_or_else(|| panic!("{answer:?}: never"));
        assert!(after <= TICKS_PER_SECOND, "{answer:?}: {after} ticks");
    }
}
