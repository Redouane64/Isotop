// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Cheats from the real client, also over a bad connection.

mod unreliable;

use game_client::session::{CheatError, Session};
use game_server::{Config, Server};
use game_shared::TICKS_PER_SECOND;
use game_shared::protocol::{Cheat, CheatAnswer};
use glam::Vec3;
use map_api::Map;
use net_api::Transport;
use net_api::slow::Faults;
use net_memory::{Endpoint, Network};
use physics_api::Command;
use std::time::Duration;
use unreliable::Unreliable;
use world::{EntityType, EntityTypes};

fn map() -> Map {
    map_text::parse(
        b"isotope-map 1\nbox min -20 -20 -1 max 20 20 0 texture a\nspawn at 0 0 0\n\
        entity counter name bell",
    )
    .unwrap()
}

struct Game {
    network: Network,
    server: Server,
    player: Session,
    now: Duration,
}

impl Game {
    /// Packets arrive twice, out of order or not at all, in both directions.
    fn new(delay: u64, loss_percent: u64, allows_cheats: bool) -> Self {
        let network = Network::with_faults(Duration::from_millis(delay), loss_percent);
        let unreliable = |endpoint| Box::new(Unreliable::new(endpoint)) as Box<dyn Transport>;
        Self::start(network, allows_cheats, unreliable)
    }

    fn start(
        network: Network,
        allows_cheats: bool,
        transport: fn(Endpoint) -> Box<dyn Transport>,
    ) -> Self {
        let mut entity_types = EntityTypes::default();
        let counter = EntityType::new("counter", "")
            .state("count", 0.0, "")
            .activatable()
            .logic(|world, id| {
                if world.take_activation(id)? {
                    let count: f64 = world.get(id, "count")?;
                    world.set(id, "count", count + 1.0)?;
                }
                Ok(())
            });
        entity_types.register(counter).unwrap();
        let config = Config {
            map: &map(),
            map_name: "test".into(),
            map_checksum: 1,
            max_players: 1,
            entity_types,
        };
        let endpoint = network.endpoint();
        let address = endpoint.address();
        let physics = physics_classic::BACKEND;
        let mut server = Server::new(transport(endpoint), physics, config).unwrap();
        server.allow_cheats(allows_cheats);
        let transport = transport(network.endpoint());
        let load_map = Box::new(|_: &str| Ok((map(), 1)));
        let player = Session::new(transport, address, physics, load_map).unwrap();
        let mut game = Self {
            network,
            server,
            player,
            now: Duration::ZERO,
        };
        while game.player.player().is_none() {
            game.step();
        }
        game
    }

    fn step(&mut self) {
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        self.now += tick;
        self.network.advance(tick);
        self.server.update(self.now);
        self.player.update(self.now, Command::default()).unwrap();
    }

    fn count(&self) -> f64 {
        let world = self.server.world();
        let bell = world.find("bell").next().unwrap();
        world.get(bell, "count").unwrap()
    }

    /// The next answers, as many as this.
    fn answers(&mut self, count: usize) -> Vec<CheatAnswer> {
        let mut answers = Vec::new();
        while answers.len() < count {
            assert!(self.now < Duration::from_secs(60), "{answers:?}");
            self.step();
            answers.extend(self.player.take_cheat_answers());
        }
        answers
    }
}

fn ring() -> Cheat {
    Cheat::Activate("bell".into())
}

#[test]
fn a_client_knows_at_once_that_cheats_are_not_allowed() {
    let mut game = Game::new(0, 0, false);
    assert!(!game.player.allows_cheats());
    assert_eq!(
        game.player.cheat(ring()),
        Err(CheatAnswer::NotAllowed.into())
    );
    (0..60).for_each(|_| game.step());
    assert_eq!(
        (game.count(), game.player.take_cheat_answers()),
        (0.0, vec![])
    );
}

#[test]
fn each_cheat_happens_once_and_in_order_over_a_bad_connection() {
    for (delay, loss_percent) in [(0, 0), (50, 20), (150, 30)] {
        let mut game = Game::new(delay, loss_percent, true);
        assert!(game.player.allows_cheats());
        for _ in 0..3 {
            game.player.cheat(ring()).unwrap();
        }
        game.player.cheat(Cheat::Activate("gong".into())).unwrap();
        game.player.cheat(ring()).unwrap();
        let answers = game.answers(5);
        let (done, none) = (CheatAnswer::Done, CheatAnswer::NoEntity);
        assert_eq!(answers, [done, done, done, none, done]);
        // Time for late packets.
        (0..120).for_each(|_| game.step());
        assert_eq!(game.count(), 4.0, "{delay} {loss_percent}");
        assert_eq!(game.player.take_cheat_answers(), []);
    }
}

#[test]
fn what_no_packet_can_say_is_refused_at_once_and_so_are_too_many() {
    let mut game = Game::new(0, 0, true);
    for bad in [f32::NAN, f32::INFINITY, 1001.0] {
        let answer = game.player.cheat(Cheat::GoTo(Vec3::X * bad));
        assert_eq!(answer, Err(CheatAnswer::NoRoom.into()));
    }
    for name in ["", "two\nlines", &"a".repeat(65)] {
        let answer = game.player.cheat(Cheat::Activate(name.into()));
        assert_eq!(answer, Err(CheatAnswer::NoEntity.into()));
    }
    for _ in 0..16 {
        game.player.cheat(ring()).unwrap();
    }
    assert_eq!(game.player.cheat(ring()), Err(CheatError::TooMany));
    game.answers(16);
    (0..120).for_each(|_| game.step());
    assert_eq!(game.count(), 16.0);
}

#[test]
fn the_view_goes_along_without_sliding() {
    let mut game = Game::new(50, 0, true);
    (0..60).for_each(|_| game.step());
    for place in [Vec3::new(15.0, -12.0, 0.0), Vec3::new(15.0, -10.5, 0.0)] {
        game.player.cheat(Cheat::GoTo(place)).unwrap();
        assert_eq!(game.answers(1), [CheatAnswer::Done]);
        // The snapshot can come a little after the answer. A short way is smoothed like
        // every small correction.
        (0..30).for_each(|_| game.step());
        let eye = game.player.eye(game.now).unwrap();
        assert!(eye.with_z(0.0).distance(place) < 0.05, "{eye}");
        assert!(game.player.player().unwrap().position.distance(place) < 0.01);
    }
}

#[test]
fn simulated_faults_delay_answers_but_not_the_goodbye() {
    let mut game = Game::start(Network::default(), true, |endpoint| Box::new(endpoint));
    let mut ticks = |faults| {
        game.player.set_faults(faults);
        game.player.cheat(ring()).unwrap();
        let before = game.now;
        game.answers(1);
        ((game.now - before).as_secs_f32() * TICKS_PER_SECOND as f32).round() as u32
    };
    assert!(ticks(Faults::default()) < 6);
    // 30 ticks there and back.
    let late = ticks(Faults::new(500, 0));
    assert!((30..36).contains(&late), "{late}");
    ticks(Faults::new(100, 30));
    assert!(ticks(Faults::default()) < 6);

    game.player.set_faults(Faults::new(1000, 50));
    (0..60).for_each(|_| game.step());
    game.player.leave();
    (0..5).for_each(|_| {
        game.now += Duration::from_millis(20);
        game.network.advance(Duration::from_millis(20));
        game.server.update(game.now);
    });
    assert_eq!(game.server.player_count(), 0);
}
