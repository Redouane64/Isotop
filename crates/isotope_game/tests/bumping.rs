// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What players see of themselves when they run into each other, far from the server.

use game_client::session::Session;
use game_shared::TICKS_PER_SECOND;
use glam::Vec3;
use isotope_game::local_server;
use net_memory::Network;
use physics_api::Command;
use std::time::Duration;

const FIELD: &[u8] = b"isotope-map 1
    spawn at -6 0 0
    spawn at 6 0.2 0 facing 180
    box min -60 -60 -1 max 60 60 0 texture a";

const TOWER: &[u8] = b"isotope-map 1
    spawn at 0 0 0
    spawn at 0.1 0 2
    box min -60 -60 -1 max 60 60 0 texture a";

const RUN: Command = Command {
    forward: 127,
    side: 0,
    yaw: 0.0,
    pitch: 0.0,
    jump: false,
    duck: false,
    use_key: false,
};

const ALL_AROUND: f32 = 2.0 * std::f32::consts::PI;

/// Two players, each `delay` away from the server, do this. It gets the tick, the number of
/// the player and where both are. Returns the longest way of anyone's own view in one tick.
fn play(
    delay: u64,
    loss_percent: u64,
    map: &'static [u8],
    moves: impl Fn(u32, usize, [Vec3; 2]) -> Command,
) -> f32 {
    /// Until both have joined and stand still.
    const START: u32 = 120;
    let network = Network::with_faults(Duration::from_millis(delay), loss_percent);
    let load = move |_: &str| Ok((map_text::parse(map).unwrap(), 1));
    let physics = physics_classic::BACKEND;
    let field = load("").unwrap();
    let server = local_server(&network, physics, Default::default(), "field", field, 2);
    let (mut server, address) = server.unwrap();
    let mut players = [(); 2].map(|()| {
        let endpoint = Box::new(network.endpoint());
        Session::new(endpoint, address, physics, Box::new(load)).unwrap()
    });
    let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
    let mut longest = 0.0f32;
    for i in 1..START + 1800 {
        let now = tick * i;
        network.advance(tick);
        server.update(now);
        let places = [0, 1].map(|player: usize| {
            let player = players[player].player();
            player.map_or(Vec3::ZERO, |player| player.position)
        });
        for (index, player) in players.iter_mut().enumerate() {
            let before = player.eye(now - tick);
            let command = match i.checked_sub(START) {
                Some(i) => moves(i, index, places),
                None => Command { forward: 0, ..RUN },
            };
            player.update(now, command).unwrap();
            if i > START {
                let way = before.unwrap().distance(player.eye(now).unwrap());
                longest = longest.max(way);
            }
        }
    }
    longest
}

fn toward(player: usize, places: [Vec3; 2]) -> Command {
    let way = places[1 - player] - places[player];
    Command {
        yaw: way.y.atan2(way.x),
        ..RUN
    }
}

#[test]
fn the_view_never_jumps_when_players_bump_into_each_other() {
    for (delay, loss) in [(50, 0), (100, 0), (100, 5), (150, 0)] {
        // The second one runs away and turns often.
        let hunt = play(delay, loss, FIELD, |i, player, places| match player {
            0 => toward(0, places),
            _ => Command {
                yaw: (i / 45) as f32 * 2.4,
                ..RUN
            },
        });
        // Around each other, back and forth.
        let dance = play(delay, loss, FIELD, |i, player, places| {
            let pace = 8 * player as u32;
            let mut command = toward(player, places);
            if (i / (37 + pace)).is_multiple_of(3) {
                command.side = 127;
            }
            if (i / (51 + pace)).is_multiple_of(3) {
                command.forward = -127;
            }
            command
        });
        println!("{delay} ms, {loss} % lost: {hunt} m and {dance} m in one tick");
        // Running takes 0.14 m. Without a guess where others go, it was more than 2 m.
        assert!(hunt < 0.6 && dance < 0.6, "{hunt} {dance}");
    }
}

/// The one below runs in rings.
#[test]
fn whoever_stands_on_a_head_is_carried_smoothly() {
    let longest = play(100, 0, TOWER, |i, player, _| match player {
        0 => Command {
            yaw: i as f32 / 100.0 % ALL_AROUND,
            ..RUN
        },
        _ => Command { forward: 0, ..RUN },
    });
    println!("{longest} m in one tick");
    assert!(longest < 0.2, "{longest}");
}
