// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A player with a name joins, writes to others, and learns who plays.

use game_client::session::Session;
use game_shared::protocol::*;
use net_api::{MAX_PACKET, Transport};
use net_memory::Network;
use physics_api::Command;
use std::time::Duration;
use world::{Channel, Columns, PlayerName, TalkText};

const ROOM: &[u8] = b"isotope-map 1
spawn at 0 0 0
box min -50 -50 -1 max 50 50 0 texture a";
const SESSION: u64 = 5;

#[test]
fn a_player_has_a_name_and_talks() {
    let network = Network::default();
    let mut server = network.endpoint();
    let load = |_: &str| Ok((map_text::parse(ROOM).unwrap(), 1));
    let mut session = Session::new(
        Box::new(network.endpoint()),
        server.address(),
        physics_classic::BACKEND,
        Box::new(load),
    )
    .unwrap();
    let anna = PlayerName::new("Anna").unwrap();
    session.set_name(Some(anna.clone()));
    let text = TalkText::new("hello").unwrap();
    assert!(!session.say(Channel::default(), text.clone()));
    assert!(session.players().is_empty());

    let mut packets = Vec::new();
    for tick in 1..60 {
        let now = Duration::from_millis(tick * 16);
        let mut buffer = [0; MAX_PACKET + 1];
        while let Some((size, from)) = server.receive(&mut buffer).unwrap() {
            let answers = match ToServer::decode(&buffer[..size]).unwrap() {
                ToServer::Hello { nonce } => vec![ToClient::Challenge { nonce, token: 1 }],
                ToServer::Join { nonce, name, .. } => {
                    assert_eq!(name.as_ref(), Some(&anna));
                    let row = Row {
                        number: 4,
                        name: anna.clone(),
                        is_you: true,
                        is_muted: false,
                        columns: Columns::new(),
                    };
                    vec![
                        ToClient::Welcome {
                            nonce,
                            session: SESSION,
                            server: "Friday".into(),
                            map: "room".into(),
                            checksum: 1,
                            yaw: 0.0,
                            pitch: 0.0,
                            allows_cheats: false,
                            actions: Vec::new(),
                            goes_on: false,
                        },
                        ToClient::Rows {
                            session: SESSION,
                            after: 0,
                            upto: 1,
                            rows: vec![(0, Some(row))],
                        },
                        // Of another game.
                        ToClient::Rows {
                            session: SESSION + 1,
                            after: 0,
                            upto: 2,
                            rows: vec![(0, None)],
                        },
                    ]
                }
                ToServer::Talk {
                    session,
                    heard,
                    listed,
                    ask,
                } => {
                    assert_eq!(session, SESSION);
                    let answer = ask.as_ref().map(|(number, _)| ToClient::Talked {
                        session,
                        asked: *number,
                        first: 1,
                        lines: vec![TalkLine {
                            from: None,
                            channel: Channel::default(),
                            text: text.clone(),
                        }],
                    });
                    packets.push((heard, listed, ask));
                    answer.into_iter().collect()
                }
                _ => continue,
            };
            for answer in answers {
                server.send(from, &answer.encode()).unwrap();
            }
        }
        let had = session.players().len();
        session.update(now, Command::default()).unwrap();
        if had == 0 && session.players().len() == 1 {
            assert!(session.say(Channel::default(), text.clone()));
        }
    }
    let ask = TalkAsk::Say {
        channel: Channel::default(),
        text: text.clone(),
    };
    // Who plays, the player's text, and the answer with a text.
    assert_eq!(
        packets,
        [(0, 1, None), (0, 1, Some((1, ask))), (1, 1, None)]
    );
    assert_eq!(session.players()[0].name, anna);
    assert_eq!(session.heard()[0].text, text);
}
