// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Many players who wander about among things that move never get stuck or out.

use game_client::session::Session;
use game_shared::TICKS_PER_SECOND;
use glam::{Vec3, vec3};
use isotope_game::local_server;
use net_memory::Network;
use physics_api::Command;
use std::time::Duration;

const PLAYERS: usize = 8;

/// A hall with a pool, and one of each thing that moves or that players climb.
const HALL: &[u8] = b"isotope-map 1
spawn at -8 -6 0
spawn at -8 0 0
spawn at -8 6 0
spawn at -4 -6 0
spawn at -4 6 0
spawn at 0 6 0
spawn at 0 -6 0
spawn at 8 6 0
box min -10 -8 -3 max 3 8 0 texture a
box min 3 3 -3 max 10 8 0 texture a
box min 3 -8 -3 max 10 3 -2 texture a
water min 3 -8 -2 max 10 3 -0.3 texture water
ladder min 5 2.7 -2 max 6 3 0 facing 90
box min -10 -8 6 max 10 8 7 texture a
box min -11 -8 -3 max -10 8 7 texture a
box min 10 -8 -3 max 11 8 7 texture a
box min -10 -9 -3 max 10 -8 7 texture a
box min -10 8 -3 max 10 9 7 texture a
box min -3 -2 2.8 max 1 4 3 texture a
ladder min -2 -2.3 0 max -1 -2 3 facing 90
entity lift name lift move \"0 0 2.8\" touch true
box min 1 0 0 max 2.5 2 0.2 texture a entity lift
box min -7 2 0 max -6.7 4 3 texture a
box min -7 5.5 0 max -6.7 8 3 texture a
entity door name door touch true
box min -6.9 4 0 max -6.75 5.5 3 texture a entity door
entity train name train first there runs true
entity stop name there move \"6 0 0\" wait 1 next back
entity stop name back wait 1 next there
box min 3 -4 -0.2 max 5 -2 0 texture a entity train
entity pushable name crate
box min -5 -1 0 max -4 0 1 texture a entity crate
entity pushable name can carry true
box min -9 -3 0 max -8.6 -2.6 0.4 texture a entity can";

struct Game {
    network: Network,
    server: game_server::Server,
    players: Vec<Session>,
    now: Duration,
}

impl Game {
    fn new() -> Self {
        let parsed = || (map_text::parse(HALL).unwrap(), 1);
        let network = Network::default();
        let physics = physics_classic::BACKEND;
        let modules: [&dyn modules::Module; 2] =
            [&mechanisms::MechanismsModule, &pushables::PushablesModule];
        let types = modules::assemble(&modules).unwrap().take().unwrap();
        let (server, address) =
            local_server(&network, physics, types, "hall", parsed(), PLAYERS).unwrap();
        let join = |_| {
            let transport = Box::new(network.endpoint());
            let load = Box::new(move |_: &str| Ok(parsed()));
            Session::new(transport, address, physics, load).unwrap()
        };
        let players = (0..PLAYERS).map(join).collect();
        let mut game = Self {
            network,
            server,
            players,
            now: Duration::ZERO,
        };
        while game.players.iter().any(|player| player.player().is_none()) {
            assert!(game.now < Duration::from_secs(9), "nobody can join");
            game.step(&[Command::default(); PLAYERS]);
        }
        game
    }

    fn step(&mut self, commands: &[Command; PLAYERS]) {
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        self.now += tick;
        self.network.advance(tick);
        self.server.update(self.now);
        for (player, command) in self.players.iter_mut().zip(commands) {
            player.update(self.now, *command).unwrap();
        }
    }

    fn places(&self) -> [Vec3; PLAYERS] {
        std::array::from_fn(|player| self.players[player].player().unwrap().position)
    }
}

/// The same numbers every time.
struct Dice(u32);

impl Dice {
    fn roll(&mut self, sides: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 % sides
    }
}

#[test]
fn eight_players_who_wander_never_get_stuck_or_out() {
    let mut game = Game::new();
    let mut dice = Dice(134);
    let mut commands = [Command::default(); PLAYERS];
    for round in 0..40 {
        let from = game.places();
        let mut furthest = [0.0f32; PLAYERS];
        // Ten seconds, with another direction twice a second.
        for tick in 0..10 * TICKS_PER_SECOND {
            if tick % (TICKS_PER_SECOND / 2) == 0 {
                for command in &mut commands {
                    // Mostly on, so that they get around.
                    let turn = [0, 0, 20, 340, 90, 270, 180][dice.roll(7) as usize];
                    *command = Command {
                        forward: 127,
                        yaw: (command.yaw + (turn as f32).to_radians()) % 6.3,
                        jump: dice.roll(6) == 0,
                        duck: dice.roll(8) == 0,
                        use_key: dice.roll(4) == 0,
                        ..Default::default()
                    };
                }
            }
            game.step(&commands);
            for (player, at) in game.places().into_iter().enumerate() {
                furthest[player] = furthest[player].max(at.distance(from[player]));
                let inside = at.cmpgt(vec3(-10.0, -8.0, -2.01)) & at.cmplt(vec3(10.0, 8.0, 6.0));
                assert!(inside.all(), "player {player} is at {at}");
            }
        }
        for (player, furthest) in furthest.iter().enumerate() {
            let at = game.places()[player];
            assert!(
                *furthest > 1.0,
                "player {player} is stuck at {at} in {round}"
            );
        }
    }
    assert_eq!(game.server.player_count(), PLAYERS);
}
