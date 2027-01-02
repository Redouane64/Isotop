// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a player hears of someone who goes around a corner and comes back, and sees of
//! someone who takes the place of another.

use animations::{Act, Acts, AnimationSet};
use game_client::session::Session;
use game_shared::gait::{Footing, Gait};
use game_shared::protocol::*;
use game_shared::{TICKS_PER_SECOND, TICKS_PER_SNAPSHOT, tick_time};
use glam::Vec3;
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use physics_api::{Command, PlayerState};
use std::net::SocketAddr;
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

const ROOM: &[u8] = b"isotope-map 1
spawn at 0 0 0
box min -50 -50 -1 max 50 50 0 texture a";
const SESSION: u64 = 5;
const SPEED: f32 = 8.0;
/// Snapshots in which packets repeat a step.
const REPEATED: usize = 10;

/// Answers a client that joins. Returns who plays, and their last command.
fn welcome(server: &mut Endpoint) -> Option<(SocketAddr, u32)> {
    let mut buffer = [0; MAX_PACKET + 1];
    let mut client = None;
    while let Some((size, from)) = server.receive(&mut buffer).unwrap() {
        let answer = match ToServer::decode(&buffer[..size]).unwrap() {
            ToServer::Hello { nonce } => ToClient::Challenge { nonce, token: 1 },
            ToServer::Join { nonce, .. } => ToClient::Welcome {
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
            ToServer::Input { last, .. } => {
                client = Some((from, last));
                continue;
            }
            _ => continue,
        };
        server.send(from, &answer.encode()).unwrap();
    }
    client
}

/// Someone who begins to join.
fn join(network: &Network, server: &Endpoint, set: &Arc<AnimationSet>) -> Session {
    let load = |_: &str| Ok((map_text::parse(ROOM).unwrap(), 1));
    let mut session = Session::new(
        Box::new(network.endpoint()),
        server.address(),
        physics_classic::BACKEND,
        Box::new(load),
    )
    .unwrap();
    session.set_animations(Arc::clone(set));
    session
}

/// All that happens is what another player does, if they are seen.
fn snapshot(tick: u32, command: u32, other: Option<&Other>) -> Snapshot {
    Snapshot {
        tick,
        base: None,
        command,
        you: PlayerState::at(Vec3::ZERO),
        jumps: 0,
        turned: 0.0,
        fallen: false,
        is_alone: false,
        others: other
            .map(|other| Change::new(None, other))
            .into_iter()
            .collect(),
        motions: Vec::new(),
        shared: Vec::new(),
        presses: Vec::new(),
        usable: None,
        carried: Vec::new(),
        doing: None,
        item: None,
        control: None,
        tilt: None,
    }
}

/// The ticks at which a player hears someone who runs past, and where that was. The runner
/// is not seen in these ticks, and shoots at the others. The snapshots of `lost` don't arrive.
fn heard(hidden: &[Range<u32>], shots: &[u32], lost: &[u32]) -> Vec<(u32, String, Vec3)> {
    let mut set = AnimationSet::default();
    let file = r#"
        [moves.run]
        events = [{ at = 0.0, sound = "left" }, { at = 0.3, sound = "right" }]
        [actions.shoot]
        events = [{ at = 0.0, sound = "shot" }]"#;
    set.change(file.as_bytes()).unwrap();
    let set = Arc::new(set);
    let network = Network::default();
    let mut server = network.endpoint();
    let mut session = join(&network, &server, &set);

    let mut gait = Gait::new(&set, Footing::Ground, false, 0.0);
    let mut acts = Acts::default();
    let mut doing = Doing::default();
    let mut told: Vec<Vec<Step>> = Vec::new();
    let mut heard = Vec::new();
    for tick in 1..=6 * TICKS_PER_SECOND {
        let now = Duration::from_secs_f64(tick_time(tick));
        let client = welcome(&mut server);
        if tick % TICKS_PER_SNAPSHOT == 0 {
            if shots.contains(&tick) {
                doing.act.number += 1;
                doing.act.action = 1;
                doing.begun = tick;
                acts.begin(doing.act, tick_time(tick));
            }
            let by = Vec3::X * SPEED / 30.0;
            gait = gait.next(Footing::Ground, false, by, 0.0, tick_time(tick));
            let place = Vec3::new(SPEED * tick_time(tick) as f32 - 24.0, 3.0, 0.0);
            let is_seen = !hidden.iter().any(|hidden| hidden.contains(&tick));
            // As the real server does.
            let last = tick_time(tick - TICKS_PER_SNAPSHOT);
            let moves = gait.animations().events().into_iter().map(|(_, name)| name);
            let names = moves.chain(acts.events(&set, last, tick_time(tick)));
            let steps = names.zip(0..).map(|(name, number)| Step {
                tick,
                number,
                by: is_seen.then_some(1),
                place,
                name: name.into(),
            });
            // All of them, as if it never knew which snapshots arrived.
            told.push(steps.collect());
            let runner = Other {
                position: place,
                stride: gait.stride(),
                doing,
                ..Other::unknown(1)
            };
            if let Some((client, last)) = client {
                let snapshot = snapshot(tick, last, is_seen.then_some(&runner));
                let steps = told.iter().rev().take(REPEATED).flatten().cloned();
                let is_lost = lost.contains(&tick);
                let packets = [
                    ToClient::Steps {
                        session: SESSION,
                        steps: steps.collect(),
                    },
                    ToClient::Snapshot {
                        session: SESSION,
                        snapshot,
                    },
                ];
                for packet in packets.iter().take(if is_lost { 1 } else { 2 }) {
                    server.send(client, &packet.encode()).unwrap();
                }
            }
        }
        session.update(now, Command::default()).unwrap();
        let steps = session.take_steps(now).into_iter();
        heard.extend(steps.map(|step| (tick, step.sound, step.place)));
    }
    heard
}

#[test]
fn someone_who_goes_out_of_sight_is_heard_as_before() {
    // Some shots are right when the runner goes out of sight or comes back, and just before.
    let shots = [90, 118, 120, 150, 178, 180, 182, 240];
    let expected = heard(&[], &shots, &[]);
    let count = |heard: &[(u32, String, Vec3)], name| {
        heard.iter().filter(|(_, sound, _)| sound == name).count()
    };
    assert_eq!(count(&expected, "shot"), shots.len(), "{expected:?}");
    assert!(count(&expected, "left") > 6);
    for hidden in [
        vec![120..180, 300..330],
        vec![122..182, 200..204],
        // Out of sight from the start on, except for one snapshot.
        vec![0..200, 202..6 * TICKS_PER_SECOND],
        // With the feet at another point of a round each time.
        (0..6).map(|i| 100 + i * 40..114 + i * 46).collect(),
    ] {
        // Snapshots around the moments at which the runner goes and comes back are lost.
        let edges = hidden.iter().flat_map(|hidden| [hidden.start, hidden.end]);
        let edges: Vec<u32> = edges.collect();
        let around = |by: u32| {
            edges
                .iter()
                .map(|edge| edge.saturating_sub(2) + by)
                .collect()
        };
        let losses: [Vec<u32>; 4] = [Vec::new(), around(0), around(2), around(4)];
        for lost in losses {
            let heard = heard(&hidden, &shots, &lost);
            let of = |heard: &[(u32, String, Vec3)], name: &str| -> Vec<(u32, Vec3)> {
                let found = heard.iter().filter(|(_, sound, _)| sound == name);
                found.map(|(tick, _, place)| (*tick, *place)).collect()
            };
            for name in ["left", "right", "shot"] {
                let (expected, heard) = (of(&expected, name), of(&heard, name));
                assert_eq!(expected.len(), heard.len(), "{name} {hidden:?} {heard:?}");
                for ((tick, place), (as_seen, seen_at)) in heard.iter().zip(&expected) {
                    // A shot right before the runner is gone waits for the last known place.
                    assert!(tick.abs_diff(*as_seen) <= 4, "{name} {tick} {as_seen}");
                    assert!(place.distance(*seen_at) < 0.6, "{name} {place} {seen_at}");
                }
            }
        }
    }
}

/// Between two snapshots, one player leaves and another gets their number.
#[test]
fn a_newcomer_does_not_go_on_with_what_the_one_before_did() {
    let mut set = AnimationSet::default();
    set.change(b"[actions.dance]").unwrap();
    let network = Network::default();
    let mut server = network.endpoint();
    let mut session = join(&network, &server, &Arc::new(set));
    let dancer = Other {
        doing: Doing {
            act: Act {
                action: 1,
                number: 1,
            },
            begun: 10,
        },
        ..Other::unknown(1)
    };
    let mut dances = |ticks: Range<u32>, other: &Other| {
        let mut now = Duration::ZERO;
        for tick in ticks {
            now = Duration::from_secs_f64(tick_time(tick));
            let client = welcome(&mut server);
            if let Some((client, last)) = client.filter(|_| tick % TICKS_PER_SNAPSHOT == 0) {
                let packet = ToClient::Snapshot {
                    session: SESSION,
                    snapshot: snapshot(tick, last, Some(other)),
                };
                server.send(client, &packet.encode()).unwrap();
            }
            session.update(now, Command::default()).unwrap();
        }
        let figures = session.figures(now);
        assert_eq!(figures.len(), 1);
        !figures[0].acting.is_empty()
    };
    assert!(dances(1..60, &dancer));
    assert!(!dances(60..120, &Other::unknown(1)));
}
