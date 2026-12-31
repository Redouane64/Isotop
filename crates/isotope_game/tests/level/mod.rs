// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Players on a map with the project `range`.

use content::Maps;
use game_client::session::Session;
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use glam::Vec3;
use isotope_game::{MODULES, local_server};
use net_memory::Network;
use physics_api::Command;
use std::path::Path;
use std::time::Duration;

const FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/projects/range");

pub struct Game {
    network: Network,
    pub server: Server,
    pub players: Vec<Session>,
    pub now: Duration,
}

impl Game {
    /// A map with the weapons, scripts and keys of that project. Each player starts
    /// at another spawn, in the order of the map.
    pub fn new(map: &'static [u8], network: Network, players: usize) -> Self {
        let parsed = move || map_text::parse(map).unwrap();
        let physics = physics_classic::BACKEND;
        let project = Some(project::open(Path::new(FOLDER), &[]).unwrap());
        let maps = Maps { project };
        let (_, controls, mistake) = controls::load(maps.project.as_ref(), None);
        assert_eq!(mistake, None);
        let (types, mistakes) = maps.entity_types(&mut modules::assemble(MODULES).unwrap());
        assert!(mistakes.is_empty(), "{mistakes:?}");
        let (mut server, address) =
            local_server(&network, physics, types, "test", (parsed(), 1), players).unwrap();
        server.set_weapons(maps.weapons().0);
        server.set_actions(controls.own().map(|name| name.to_string()));
        let mut game = Self {
            network,
            server,
            players: Vec::new(),
            now: Duration::ZERO,
        };
        for _ in 0..players {
            let load_map = move |_: &str| Ok((parsed(), 1));
            let transport = Box::new(game.network.endpoint());
            let session = Session::new(transport, address, physics, Box::new(load_map));
            let mut session = session.unwrap();
            session.set_weapons(maps.weapons().0);
            game.players.push(session);
            for _ in 0..10 {
                game.step(|_, _| Command::default());
            }
            let index = game.players.len() - 1;
            while game.players[index].player().is_none() {
                assert!(game.now < Duration::from_secs(9), "nobody can join");
                game.step(|_, _| Command::default());
            }
        }
        game
    }

    /// `command` gets the number of each player and where they are.
    pub fn step(&mut self, mut command: impl FnMut(usize, Vec3) -> Command) {
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        self.now += tick;
        self.network.advance(tick);
        self.server.update(self.now);
        for (index, player) in self.players.iter_mut().enumerate() {
            let at = player.player().map_or(Vec3::ZERO, |state| state.position);
            player.update(self.now, command(index, at)).unwrap();
        }
    }

    /// Only the first player does something.
    pub fn step_first(&mut self, command: Command) {
        self.step(|player, _| match player {
            0 => command,
            _ => Command::default(),
        });
    }

    pub fn at(&self, player: usize) -> Vec3 {
        self.players[player].player().unwrap().position
    }

    /// The first player walks straight to a place.
    pub fn walk(&mut self, to: Vec3) {
        for _ in 0..8 * TICKS_PER_SECOND {
            let way = to - self.at(0);
            if way.truncate().length() < 0.25 && way.z.abs() < 0.4 {
                return;
            }
            // Slowly at the end, to stop there.
            let speed = (way.truncate().length() * 40.0).clamp(15.0, 127.0);
            self.step_first(Command {
                forward: speed as i8,
                yaw: way.y.atan2(way.x),
                ..Default::default()
            });
        }
        panic!("got to {} on the way to {to}", self.at(0));
    }

    /// Looks at a place from where the first player is, and presses the use key.
    pub fn press(&mut self, target: Vec3) {
        self.stand(0.5);
        let use_key = Command {
            use_key: true,
            ..self.aim(target)
        };
        self.tap(use_key);
    }

    pub fn aim(&self, target: Vec3) -> Command {
        let way = target - (self.at(0) + Vec3::Z * 1.63);
        Command {
            yaw: way.y.atan2(way.x),
            pitch: way.z.atan2(way.truncate().length()),
            ..Default::default()
        }
    }

    /// The first player does this for a moment, and lets go.
    pub fn tap(&mut self, command: Command) {
        let released = Command {
            use_key: false,
            fire: false,
            ..command
        };
        for command in [command, released] {
            for _ in 0..6 {
                self.step_first(command);
            }
        }
    }

    pub fn stand(&mut self, seconds: f32) {
        for _ in 0..(seconds * TICKS_PER_SECOND as f32) as u32 {
            self.step(|_, _| Command::default());
        }
    }

    /// How far a door, lift or train is from where the map puts it.
    pub fn moved(&self, name: &str) -> f32 {
        let world = self.server.world();
        let entity = world.find(name).next().unwrap();
        world.body(entity).unwrap().motion.at(world.tick()).length()
    }

    /// Whether it is gone, for good or until it is whole again.
    pub fn is_broken(&self, name: &str) -> bool {
        let world = self.server.world();
        let entity = world.find(name).next();
        entity.is_none_or(|entity| world.body(entity).unwrap().hidden)
    }
}
