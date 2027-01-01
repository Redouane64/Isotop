// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Teleporters as players meet them.

use game_client::session::Session;
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use glam::Vec3;
use isotope_game::local_server;
use net_memory::Network;
use physics_api::Command;
use std::f32::consts::{PI, TAU};
use std::time::Duration;

struct Game {
    network: Network,
    server: Server,
    players: Vec<Session>,
    /// Where each looks, as the program that shows the picture keeps it.
    yaws: Vec<f32>,
    now: Duration,
}

impl Game {
    fn new(network: Network, entities: &str, players: usize) -> Self {
        let map = format!(
            "isotope-map 1
            box min -20 -20 -1 max 20 20 0 texture a
            {entities}"
        );
        let map = map_text::parse(map.as_bytes()).unwrap();
        let mut registry = modules::assemble(&[&mechanisms::MechanismsModule]).unwrap();
        let types = registry.take().unwrap();
        let physics = physics_classic::BACKEND;
        let (server, address) =
            local_server(&network, physics, types, "test", (map.clone(), 1), players).unwrap();
        let mut game = Self {
            network,
            server,
            players: Vec::new(),
            yaws: Vec::new(),
            now: Duration::ZERO,
        };
        // One after the other, so that each has the spawn with their number.
        for _ in 0..players {
            let map = map.clone();
            let load = Box::new(move |_: &str| Ok((map.clone(), 1)));
            let endpoint = Box::new(game.network.endpoint());
            let session = Session::new(endpoint, address, physics, load).unwrap();
            game.players.push(session);
            game.yaws.push(0.0);
            while game.players.last().unwrap().player().is_none() {
                assert!(game.now < Duration::from_secs(9), "nobody can join");
                game.step(&[]);
            }
        }
        game
    }

    /// Commands are relative to where each player looks. Those without one stand still.
    fn step(&mut self, commands: &[Command]) {
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        self.now += tick;
        self.network.advance(tick);
        self.server.update(self.now);
        let commands = commands.iter().copied();
        let commands = commands.chain(std::iter::repeat(Command::default()));
        let players = self.players.iter_mut().zip(&mut self.yaws);
        for ((player, yaw), command) in players.zip(commands) {
            let command = Command {
                yaw: *yaw,
                ..command
            };
            player.update(self.now, command).unwrap();
            *yaw += player.take_turn(self.now);
        }
    }

    fn run(&mut self, ticks: u32, commands: &[Command]) {
        for _ in 0..ticks {
            self.step(commands);
        }
    }

    /// Where the server has the player.
    fn place(&self, player: usize) -> Vec3 {
        self.server.world().players()[player].state.position
    }

    /// In degrees, as the player sees it.
    fn yaw(&self, player: usize) -> f32 {
        ((self.yaws[player] + PI).rem_euclid(TAU) - PI).to_degrees()
    }
}

const RUN: Command = Command {
    forward: 127,
    side: 0,
    yaw: 0.0,
    pitch: 0.0,
    jump: false,
    duck: false,
    use_key: false,
};

const BACK: Command = Command {
    forward: -127,
    ..RUN
};

#[test]
fn a_runner_far_away_goes_on_along_the_new_direction() {
    for (delay, loss) in [(0, 0), (100, 2), (40, 15)] {
        for keep_speed in [false, true] {
            // Less than 2 metres away, where a correction would be spread out.
            let map = format!(
                "spawn at -2 0 0
                entity teleporter min \"1 -0.5 0\" max \"1.5 0.5 2\" exit \"2.5 1.2 0\" \
                facing 90 keep_speed {keep_speed}"
            );
            let case = format!("{delay} ms, {loss}% lost, keep_speed {keep_speed}");
            let network = Network::with_faults(Duration::from_millis(delay), loss);
            let mut game = Game::new(network, &map, 1);
            let (mut jumps, mut slowest) = (0, f32::MAX);
            for tick in 0..120 {
                let before = game.players[0].eye(game.now).unwrap();
                let server_before = game.place(0);
                game.step(&[RUN]);
                let eye = game.players[0].eye(game.now).unwrap();
                let feet = game.players[0].player().unwrap().position;
                if eye.distance(before) > 0.5 {
                    jumps += 1;
                    // At once, and not a part of the way.
                    assert!(eye.truncate().distance(feet.truncate()) < 0.2, "{case}");
                }
                if jumps > 0 {
                    assert!((game.yaw(0) - 90.0).abs() < 0.01, "{case}: {}", game.yaw(0));
                    assert!((eye.x - 2.5).abs() < 0.2, "{case}, {tick}: {eye}");
                }
                // Those commands that were on their way go along too.
                let place = game.place(0);
                if place.y > 0.6 && server_before.y > 0.6 {
                    assert!((place.x - 2.5).abs() < 0.01, "{case}, {tick}: {place}");
                    let walked = place.y - server_before.y;
                    assert!(walked >= 0.0, "{case}, {tick}: {walked}");
                    slowest = slowest.min(if tick < 90 { walked } else { f32::MAX });
                }
            }
            assert_eq!(jumps, 1, "{case}");
            if delay == 0 {
                assert_eq!(slowest > 0.1, keep_speed, "{case}: {slowest}");
            }
            game.run(60, &[]);
            let (here, there) = (game.players[0].player().unwrap().position, game.place(0));
            assert!(here.distance(there) < 0.001, "{case}: {here} {there}");
            let look = game.server.world().players()[0].direction;
            assert!(look.distance(Vec3::Y) < 0.001, "{case}: {look}");
        }
    }
}

#[test]
fn two_who_start_in_a_teleporter_go_one_after_the_other() {
    let network = Network::with_faults(Duration::from_millis(100), 2);
    let map = "spawn at 0 -1 0\nspawn at 0 1 0
        entity teleporter min \"-1 -2 0\" max \"1 2 1\" exit \"10 0 0\" facing -90";
    let mut game = Game::new(network, map, 2);
    game.run(60, &[]);
    assert!(game.place(0).distance(Vec3::X * 10.0) < 0.01);
    assert!(game.place(1).distance(Vec3::Y) < 0.01);
    // Even before the first word of the server.
    assert!((game.yaw(0) + 90.0).abs() < 0.01, "{}", game.yaw(0));
    assert_eq!(game.yaw(1), 0.0);
    game.run(60, &[RUN]);
    assert!(game.place(0).y < -3.0);
    assert!(game.place(1).distance(Vec3::X * 10.0) < 0.01);
    game.run(20, &[]);
    assert!((game.yaw(1) + 90.0).abs() < 0.01);
}

#[test]
fn nobody_is_trapped_while_a_shape_or_a_player_is_at_the_exit() {
    // The second player is in the way, or else a door that they open.
    for (spawn, ticks, door) in [
        ("10 0 0", 30, ""),
        (
            "10 5 0",
            60,
            "entity door name door move \"0 0 3\" speed 9 wait -1
            box min 9.8 -0.2 0 max 10.2 0.2 2 texture a entity door
            entity trigger min \"12 4 0\" max \"13 6 1\" target door",
        ),
    ] {
        let map = format!(
            "spawn at 0 0 0\nspawn at {spawn}
            entity teleporter min \"1 -1 0\" max \"3 1 1\" exit \"10 0 0\" turns false\n{door}"
        );
        let mut game = Game::new(Network::default(), &map, 2);
        let is_inside = |game: &Game| (1.0..3.0).contains(&game.place(0).x);
        game.run(15, &[RUN]);
        assert!(is_inside(&game), "{}", game.place(0));
        // Out of the area, and in again.
        game.run(25, &[BACK]);
        assert!(game.place(0).x < 0.5, "{}", game.place(0));
        game.run(18, &[RUN]);
        game.run(20, &[]);
        assert!(is_inside(&game), "{}", game.place(0));
        game.run(ticks, &[Command::default(), RUN]);
        game.run(20, &[]);
        assert!(
            game.place(0).distance(Vec3::X * 10.0) < 0.01,
            "{}",
            game.place(0)
        );
        assert_eq!(game.yaw(0), 0.0);
    }
}
