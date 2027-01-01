// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Wind, conveyors, jump pads, currents and other gravity as players meet them, also while
//! they are switched, change and move.

use game_client::session::Session;
use game_shared::{TICK_SECONDS, TICKS_PER_SECOND};
use isotope_game::local_server;
use net_memory::Network;
use physics_api::{Command, PlayerState};
use std::time::Duration;
use world::EntityTypes;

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
    let network = Network::with_faults(Duration::from_millis(100), 10);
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

/// A player far away in a hall with this in it. Returns what the player saw at each step, and
/// what was true for the server, a fixed time later.
fn watch(map: &str, commands: &[(u32, Command)]) -> Vec<PlayerState> {
    let text = format!(
        "isotope-map 1
        box min -20 -20 -1 max 20 20 0 texture a
        box min -20 -20 20 max 20 20 21 texture a
        {map}"
    );
    let load = move |_: &str| Ok((map_text::parse(text.as_bytes()).unwrap(), 1));
    let physics = physics_classic::BACKEND;
    let network = Network::with_faults(Duration::from_millis(100), 0);
    let mut registry = modules::assemble(&[&mechanisms::MechanismsModule]).unwrap();
    let types: EntityTypes = registry.take().unwrap();
    let (mut server, address) =
        local_server(&network, physics, types, "hall", load("").unwrap(), 1).unwrap();
    let endpoint = Box::new(network.endpoint());
    let mut session = Session::new(endpoint, address, physics, Box::new(load)).unwrap();
    let mut now = Duration::ZERO;
    let (mut seen, mut real) = (Vec::new(), Vec::new());
    let commands = commands.iter();
    let commands = commands.flat_map(|(ticks, command)| (0..*ticks).map(|_| *command));
    let waiting = std::iter::repeat_n(Command::default(), 60);
    for command in waiting.chain(commands) {
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        now += tick;
        network.advance(tick);
        server.update(now);
        session.update(now, command).unwrap();
        seen.extend(session.player().copied());
        // As the last step of the world found them.
        real.extend(server.world().players().first().map(|player| player.state));
    }
    let real = &real[real.len() - seen.len()..];
    let largest = |late: usize| {
        let pairs = seen.iter().zip(&real[late..]).skip(20);
        let apart = pairs.map(|(seen, real)| seen.position.distance(real.position));
        apart.fold(0.0, f32::max)
    };
    let apart = (0..40).map(largest).fold(f32::MAX, f32::min);
    assert!(apart < 0.01, "what the player saw was wrong by {apart} m");
    seen
}

fn top(states: &[PlayerState]) -> f32 {
    states.iter().map(|s| s.position.z).fold(0.0, f32::max)
}

const STAND: Command = Command { forward: 0, ..WALK };

#[test]
fn a_fan_that_is_switched_is_predicted() {
    // The blades don't touch anyone. The second trigger stops them again, in the air.
    let map = "spawn at 0 0 0
        entity rotor name fan on false settle 1
        box min -1 -0.1 12 max 1 0.1 12.1 texture a entity fan
        force min -2 -2 0 max 2 2 12 push 0 0 28 switch fan
        entity trigger min \"-1 -1 0\" max \"1 1 1\" target fan delay 2
        entity trigger min \"-1 -1 6\" max \"1 1 7\" target fan wait -1";
    let states = watch(map, &[(420, STAND)]);
    assert!((6.0..14.0).contains(&top(&states)), "{}", top(&states));
    let last = states.last().unwrap();
    assert!(last.on_ground && last.position.z < 0.01, "{last:?}");
}

#[test]
fn a_river_and_a_conveyor_that_change_are_predicted() {
    for place in [
        "force min -9 -2 0 max 9 2 0.2 carry 0 3 0 switch flow",
        "water min -9 -9 0 max 9 9 4 texture a current 0 2 0 switch flow",
    ] {
        let map = format!(
            "spawn at 0 0 0
            {place}
            entity flow name flow on false strength -0.5 settle 2
            entity trigger min \"-1 -1 -1\" max \"1 1 4\" target flow delay 1.5"
        );
        let states = watch(&map, &[(240, STAND)]);
        let last = states.last().unwrap();
        assert!(last.position.y < -1.0, "{place}: {last:?}");
    }
}

#[test]
fn a_conveyor_and_wind_on_a_train_are_predicted() {
    let map = "spawn at -7 0 0.5
        path rails at -8 0 0 at 8 0 0 radius 6 at 8 16 0
        entity train name tram path rails speed 3 runs true
        box min -10 -2 0.2 max -4 2 0.4 texture a entity tram
        force min -10 -2 0.4 max -4 -0.5 0.6 carry 0.3 0 0 entity tram
        force min -10 -0.5 0.4 max -4 2 3 push 0 -3 0 entity tram";
    let states = watch(map, &[(330, STAND)]);
    let last = states.last().unwrap();
    // It went around the bend, and the player with it: blown to the right, and then carried to
    // the front of the wagon.
    assert!(last.position.y > 2.0, "{last:?}");
}

#[test]
fn a_game_goes_on_with_the_wind_that_it_was_saved_with() {
    let map = "isotope-map 1\nspawn at 9 9 0\nbox min -20 -20 -1 max 20 20 0 texture a
        entity flow name wind on false
        force min -2 -2 0 max 2 2 12 push 0 0 28 switch wind
        entity trigger min \"8 8 0\" max \"10 10 1\" target wind";
    let load = || (map_text::parse(map.as_bytes()).unwrap(), 1);
    let server = |network: &Network| {
        let mut registry = modules::assemble(&[&mechanisms::MechanismsModule]).unwrap();
        let types: EntityTypes = registry.take().unwrap();
        local_server(network, physics_classic::BACKEND, types, "hall", load(), 1).unwrap()
    };
    let network = Network::default();
    let (mut before, _) = server(&network);
    let strength = |server: &game_server::Server| {
        let world = server.world();
        world.strength(world.find("wind").next().unwrap())
    };
    before.update(Duration::from_millis(100));
    assert_eq!(strength(&before).at(u32::MAX), 0.0);
    let saved = before.save().unwrap();
    let (mut after, _) = server(&network);
    after.restore(&saved).unwrap();
    assert_eq!(strength(&after), strength(&before));
    after.update(Duration::from_millis(100));
    assert_eq!(strength(&after), strength(&before));
}
