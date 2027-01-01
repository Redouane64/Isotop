// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Players whose network stops for a while, in one direction or in both.

use game_client::session::{Session, SessionError};
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use game_shared::protocol::*;
use glam::Vec3;
use isotope_game::local_server;
use net_api::Transport;
use net_memory::{Endpoint, Network};
use physics_api::Command;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io;
use std::net::SocketAddr;
use std::rc::Rc;
use std::time::Duration;

const STILL: Command = Command {
    forward: 0,
    side: 0,
    yaw: 0.0,
    pitch: 0.0,
    jump: false,
    duck: false,
    use_key: false,
};
const RUN: Command = Command {
    forward: 127,
    ..STILL
};
/// What stops: packets to the server, and packets from it.
const DIRECTIONS: [(bool, bool); 3] = [(true, true), (true, false), (false, true)];

/// What a player's cable carries, and which directions are cut.
#[derive(Default)]
struct Cable {
    cut: (bool, bool),
    /// Input packets that the client sent, also those that got lost.
    inputs: u32,
    last_command: u32,
    /// Where the server had the player after a command, as the client heard it.
    confirmed: BTreeMap<u32, Vec3>,
}

struct Plug {
    endpoint: Endpoint,
    cable: Rc<RefCell<Cable>>,
}

impl Transport for Plug {
    fn send(&mut self, to: SocketAddr, packet: &[u8]) -> io::Result<()> {
        let mut cable = self.cable.borrow_mut();
        if let Ok(ToServer::Input { last, .. }) = ToServer::decode(packet) {
            cable.inputs += 1;
            cable.last_command = last;
        }
        match cable.cut.0 {
            true => Ok(()),
            false => self.endpoint.send(to, packet),
        }
    }

    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>> {
        let mut cable = self.cable.borrow_mut();
        while let Some((size, from)) = self.endpoint.receive(buffer)? {
            if cable.cut.1 {
                continue;
            }
            if let Ok(ToClient::Snapshot { snapshot, .. }) = ToClient::decode(&buffer[..size]) {
                let place = snapshot.you.position;
                cable.confirmed.entry(snapshot.command).or_insert(place);
            }
            return Ok(Some((size, from)));
        }
        Ok(None)
    }

    fn address(&self) -> io::Result<SocketAddr> {
        Transport::address(&self.endpoint)
    }
}

/// A player with a cable that can be cut, and another one who watches.
struct Game {
    network: Network,
    server: Server,
    now: Duration,
    cable: Rc<RefCell<Cable>>,
    player: Session,
    watcher: Session,
    /// Where the client had the player right after each command.
    predicted: BTreeMap<u32, Vec3>,
}

impl Game {
    fn new(map: &str, delay: u64) -> Self {
        let mut game = Self::joining(map, delay, 0);
        game.play(1.0, STILL).unwrap();
        game
    }

    /// Stops when the player has just joined.
    fn joining(map: &str, delay: u64, loss_percent: u64) -> Self {
        let map = format!("isotope-map 1\n{map}");
        let load = move || (map_text::parse(map.as_bytes()).unwrap(), 1);
        let network = Network::with_faults(Duration::from_millis(delay), loss_percent);
        let physics = physics_classic::BACKEND;
        let mut registry = modules::assemble(&[&mechanisms::MechanismsModule]).unwrap();
        let types = registry.take().unwrap();
        let (server, address) = local_server(&network, physics, types, "test", load(), 2).unwrap();
        let session = |transport| {
            let load = load.clone();
            Session::new(transport, address, physics, Box::new(move |_| Ok(load()))).unwrap()
        };
        let cable = Rc::<RefCell<Cable>>::default();
        let mut game = Self {
            player: session(Box::new(Plug {
                endpoint: network.endpoint(),
                cable: cable.clone(),
            })),
            watcher: session(Box::new(network.endpoint())),
            network,
            server,
            now: Duration::ZERO,
            cable,
            predicted: BTreeMap::new(),
        };
        while game.player.player().is_none() {
            game.step(STILL).unwrap();
        }
        game
    }

    fn step(&mut self, command: Command) -> Result<(), SessionError> {
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        self.now += tick;
        self.network.advance(tick);
        self.server.update(self.now);
        // The player joins first, and so gets the first spawn.
        self.player.update(self.now, command)?;
        self.watcher.update(self.now, STILL).unwrap();
        if let Some(player) = self.player.player() {
            let number = self.cable.borrow().last_command;
            self.predicted.entry(number).or_insert(player.position);
        }
        Ok(())
    }

    fn play(&mut self, seconds: f32, command: Command) -> Result<(), SessionError> {
        let ticks = (seconds * TICKS_PER_SECOND as f32) as u32;
        (0..ticks).try_for_each(|_| self.step(command))
    }

    /// Time in which the player's program does not run.
    fn pause(&mut self, seconds: f32) {
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        for _ in 0..(seconds * TICKS_PER_SECOND as f32) as u32 {
            self.now += tick;
            self.network.advance(tick);
            self.server.update(self.now);
            self.watcher.update(self.now, STILL).unwrap();
        }
    }

    fn place(&self) -> Vec3 {
        self.player.player().unwrap().position
    }

    fn cut(&self, cut: (bool, bool)) {
        self.cable.borrow_mut().cut = cut;
    }
}

/// Cuts the cable while the player does something, and goes on afterwards.
fn survive(map: &str, start: Command, command: Command) {
    // Commands that waited on the server take turns to run two in one tick, and
    // each time the client is one tick of the lift behind.
    let close = if map.contains("lift") { 0.034 } else { 0.001 };
    // A lift goes on without the player's own doing.
    let own_way = |a: Vec3, b: Vec3| match map.contains("lift") {
        true => a.with_z(0.0).distance(b.with_z(0.0)),
        false => a.distance(b),
    };
    for cut in DIRECTIONS {
        for seconds in [1.0, 3.0, 8.0] {
            let case = format!("{command:?}, cut {cut:?} for {seconds} s");
            let mut game = Game::new(map, 50);
            game.play(0.4, start).unwrap();
            game.play(0.2, command).unwrap();

            let (from, inputs) = (game.place(), game.cable.borrow().inputs);
            game.cut(cut);
            game.play(seconds, command).expect(&case);
            assert!(game.player.is_waiting(game.now), "{case}");
            let alone = own_way(game.place(), from);
            let inputs = game.cable.borrow().inputs - inputs;
            assert!(alone < 4.0, "ran {alone} m alone: {case}");
            // Even if they all arrive at once, the server takes 120.
            assert!(inputs < 60, "sent {inputs} packets: {case}");

            game.cut((false, false));
            let (mut jump, mut seen) = (0.0f32, 0.0f32);
            for _ in 0..TICKS_PER_SECOND {
                let own = game.place();
                let other = game.watcher.figures(game.now)[0].position;
                game.step(command).expect(&case);
                jump = jump.max(own_way(game.place(), own));
                let after = game.watcher.figures(game.now)[0].position;
                seen = seen.max(own_way(after, other));
            }
            println!("{case}: alone {alone} m, {inputs} packets, jumps {jump} m, seen {seen} m");
            assert!(jump < 2.0, "jumped {jump} m: {case}");
            assert!(seen < 2.0, "others saw a jump of {seen} m: {case}");

            // From here on, the server agrees with everything the client shows.
            let first = game.cable.borrow().last_command;
            game.play(0.5, command).expect(&case);
            game.play(0.5, STILL).expect(&case);
            assert!(!game.player.is_waiting(game.now), "{case}");
            let cable = game.cable.borrow();
            let mut checked = 0;
            for (number, server) in cable.confirmed.range(first..) {
                let client = game.predicted[number];
                let apart = client.distance(*server);
                assert!(apart < close, "{client} is not {server}: {case}");
                checked += 1;
            }
            assert!(checked > 20, "{checked} commands confirmed: {case}");
            assert_eq!(game.server.player_count(), 2, "{case}");
        }
    }
}

const FLOOR: &str =
    "box min -200 -200 -1 max 200 200 0 texture a\nspawn at 0 0 0\nspawn at 0 9 0\n";

const LIFT: &str = "spawn at 0 0 0\nspawn at 0 9 0
    entity train name lift first top speed 2 runs true
    entity stop name top move \"0 0 90\"
    box min -200 -200 -1 max 200 200 0 texture a entity lift";

#[test]
fn a_runner_goes_on_after_an_outage() {
    survive(FLOOR, STILL, RUN);
}

#[test]
fn a_jumping_player_goes_on_after_an_outage() {
    survive(FLOOR, STILL, Command { jump: true, ..RUN });
}

#[test]
fn a_player_on_a_lift_goes_on_after_an_outage() {
    survive(LIFT, STILL, STILL);
    survive(LIFT, STILL, RUN);
}

#[test]
fn a_climber_goes_on_after_an_outage() {
    let ladder = "box min 2 -2 0 max 6 2 90 texture a\nladder min 1.7 -0.5 0 max 2 0.5 90 facing 0";
    let climb = Command { pitch: 0.5, ..RUN };
    survive(&format!("{FLOOR}{ladder}"), RUN, climb);
}

/// The server waits for 10 seconds, and then the player's place is gone.
#[test]
fn a_longer_outage_ends_with_a_lost_connection() {
    for cut in DIRECTIONS {
        let mut game = Game::new(FLOOR, 50);
        game.cut(cut);
        game.play(9.5, RUN).unwrap();
        let end = game.play(1.0, RUN);
        assert!(matches!(end, Err(SessionError::Lost)), "{end:?}: {cut:?}");
    }
}

#[test]
fn a_long_delay_is_not_an_outage() {
    // The first commands after joining are not confirmed for 0.8 seconds.
    let mut game = Game::joining(FLOOR, 400, 0);
    let from = game.place();
    let run = |game: &mut Game| {
        for _ in 0..3 * TICKS_PER_SECOND {
            game.step(RUN).unwrap();
            assert!(!game.player.is_waiting(game.now), "at {:?}", game.now);
        }
    };
    run(&mut game);
    assert!(game.place().distance(from) > 23.0);

    // Nor are those after an outage.
    game.cut((true, true));
    game.play(3.0, RUN).unwrap();
    assert!(game.player.is_waiting(game.now));
    game.cut((false, false));
    // The client first has to learn which of the old commands arrived.
    game.play(1.0, RUN).unwrap();
    run(&mut game);
}

#[test]
fn several_outages_in_a_row_with_packet_loss() {
    for cut in DIRECTIONS {
        let mut game = Game::joining(FLOOR, 50, 10);
        for seconds in [2.0, 0.5, 8.0, 1.0, 3.0] {
            game.cut(cut);
            game.play(seconds, RUN).unwrap();
            assert!(game.player.is_waiting(game.now), "{cut:?}, {seconds} s");
            game.cut((false, false));
            // The client repeats its commands every 0.3 seconds, and some of that gets lost.
            game.play(1.3, RUN).unwrap();
            assert!(!game.player.is_waiting(game.now), "{cut:?}, {seconds} s");
        }
        game.play(2.0, STILL).unwrap();
        let shown = game.watcher.figures(game.now)[0].position;
        assert!(shown.distance(game.place()) < 0.001, "{cut:?}");
    }
}

#[test]
fn an_outage_right_after_joining() {
    for cut in DIRECTIONS {
        let mut game = Game::joining(FLOOR, 50, 0);
        let from = game.place();
        game.cut(cut);
        game.play(3.0, RUN).unwrap();
        assert!(game.player.is_waiting(game.now), "{cut:?}");
        let alone = game.place().distance(from);
        assert!(alone < 5.0, "ran {alone} m alone: {cut:?}");
        game.cut((false, false));
        game.play(2.0, RUN).unwrap();
        assert!(!game.player.is_waiting(game.now), "{cut:?}");
        game.play(1.0, STILL).unwrap();
        let shown = game.watcher.figures(game.now)[0].position;
        assert!(shown.distance(game.place()) < 0.001, "{cut:?}");
    }
}

/// The server goes on, but the player's computer does something else.
#[test]
fn a_pause_of_the_program_does_not_confuse_lifts() {
    let mut game = Game::new(LIFT, 50);
    game.pause(2.0);
    // Until the first new command is confirmed, the client can only guess.
    game.play(0.4, STILL).unwrap();
    let first = game.cable.borrow().last_command;
    game.play(1.0, STILL).unwrap();
    let cable = game.cable.borrow();
    let mut checked = 0;
    for (number, server) in cable.confirmed.range(first..) {
        let apart = game.predicted[number].distance(*server);
        assert!(apart < 0.034, "{apart} m apart after command {number}");
        checked += 1;
    }
    assert!(checked > 15, "{checked}");
}

/// As on a laptop that sleeps while its owner plays alone: the server is part of
/// the program, so it also stops.
#[test]
fn a_game_alone_survives_a_long_pause() {
    // The server's next snapshot comes at once or a tick later.
    for ticks in 0..2 {
        let mut game = Game::new(FLOOR, 0);
        (0..ticks).for_each(|_| game.step(STILL).unwrap());
        game.now += Duration::from_secs(60);
        game.play(1.0, RUN).unwrap();
        assert!(!game.player.is_waiting(game.now));
        assert_eq!(game.server.player_count(), 2);
    }
}

#[test]
fn both_ends_measure_the_same_connection() {
    // 50 ms each way, and 10 % of the packets each way.
    let mut game = Game::joining(FLOOR, 50, 10);
    game.play(20.0, RUN).unwrap();
    let player = game.player.health().unwrap();
    let listed = game.server.player_list();
    let server = &listed.iter().find(|p| p.number == 0).unwrap().health;
    for health in [&player, server] {
        let delay = health.delay.unwrap().as_secs_f32();
        assert!((0.1..0.16).contains(&delay), "{health:?}");
        for lost in [health.lost_to_player, health.lost_from_player] {
            assert!((0.05..0.16).contains(&lost.unwrap()), "{health:?}");
        }
    }
    // What gets lost is only known where it left.
    let close = |a: f32, b: f32, most: f32| assert!((a - b).abs() <= most, "{player:?} {server:?}");
    close(player.to_player / server.to_player, 0.9, 0.1);
    close(server.from_player / player.from_player, 0.9, 0.1);
    close(
        player.lost_to_player.unwrap(),
        server.lost_to_player.unwrap(),
        0.02,
    );
    close(
        player.lost_from_player.unwrap(),
        server.lost_from_player.unwrap(),
        0.02,
    );
    close(player.corrections, server.corrections, 0.5);
}
