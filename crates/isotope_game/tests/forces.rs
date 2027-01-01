// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Wind, conveyors, jump pads and other gravity as players meet them.

use game_client::session::Session;
use game_shared::{TICK_SECONDS, TICKS_PER_SECOND};
use isotope_game::local_server;
use net_memory::Network;
use physics_api::{Command, PlayerState};
use std::time::Duration;

const WALK: Command = Command {
    forward: 127,
    side: 0,
    yaw: 0.0,
    pitch: 0.0,
    jump: false,
    duck: false,
    use_key: false,
};

/// Plays in a hall with this in it, on a bad connection, and checks that the player never
/// sees anything else than without a network. Returns all states.
fn play(force: &str, parts: &[(u32, Command)]) -> Vec<PlayerState> {
    let text = format!(
        "isotope-map 1
        spawn at -6 0 0
        box min -10 -10 -1 max 30 10 0 texture a
        box min -10 -10 12 max 30 10 13 texture a
        {force}"
    );
    let load = move |_: &str| Ok((map_text::parse(text.as_bytes()).unwrap(), 1));
    let physics = physics_classic::BACKEND;
    let mut network = Network::with_faults(Duration::from_millis(100), 10);
    let map = load("").unwrap();
    let alone = (physics.create)(&map.0);
    let (mut server, address) =
        local_server(&network, physics, Default::default(), "hall", map, 1).unwrap();
    let endpoint = Box::new(network.endpoint());
    let mut session = Session::new(endpoint, address, physics, Box::new(load)).unwrap();
    let mut now = Duration::ZERO;
    let mut step = |command| {
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        now += tick;
        network.advance(tick);
        server.update(now);
        session.update(now, command).unwrap();
        session.player().copied()
    };
    for _ in 0..120 {
        step(Command::default());
    }
    let mut expected = step(Command::default()).expect("the player has joined");
    let commands = parts
        .iter()
        .flat_map(|(ticks, command)| (0..*ticks).map(|_| *command));
    let states = commands.map(|command| {
        let shown = step(command).unwrap();
        alone.move_player(&mut expected, &command, &[], TICK_SECONDS);
        let apart = shown.position.distance(expected.position);
        assert!(apart < 0.001, "{force}: {shown:?} is not {expected:?}");
        shown
    });
    states.collect()
}

#[test]
fn a_conveyor_is_predicted() {
    let force = "force min -4 -2 0 max 4 2 0.2 carry 0 1.5 0";
    let states = play(force, &[(30, WALK), (60, Command::default())]);
    assert!(states.last().unwrap().position.y > 1.0);
}

#[test]
fn a_jump_pad_is_predicted() {
    let force = "force min 0 -2 0 max 1 2 0.1 throw 6 0 12";
    let states = play(force, &[(60, WALK), (120, Command::default())]);
    let top = states.iter().map(|state| state.position.z);
    assert!(top.fold(0.0, f32::max) > 3.0);
    let last = states.last().unwrap();
    assert!(last.on_ground && last.position.x > 5.0, "{last:?}");
}

#[test]
fn wind_is_predicted() {
    let force = "force min -3 -5 0 max 3 5 8 push 0 3 26";
    let states = play(force, &[(45, WALK), (60, Command::default()), (60, WALK)]);
    let top = states.iter().map(|state| state.position.z);
    assert!(top.fold(0.0, f32::max) > 1.0);
}

#[test]
fn other_gravity_is_predicted() {
    let jump = Command { jump: true, ..WALK };
    let states = play(
        "force min -5 -5 0 max 30 5 11 gravity 0.2",
        &[(20, WALK), (100, jump), (60, WALK)],
    );
    let top = states.iter().map(|state| state.position.z);
    assert!(top.fold(0.0, f32::max) > 4.0);
}
