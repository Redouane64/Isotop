// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Everyone sees the lights that move where whatever carries them is shown.

use game_client::carried_lights::HeardLight;
use game_client::session::Session;
use game_server::{Config, Server};
use game_shared::TICKS_PER_SECOND;
use net_memory::Network;
use physics_api::{Command, Motion, Pose};
use std::f32::consts::FRAC_PI_2;
use std::net::SocketAddr;
use std::time::Duration;
use world::{Carrier, EntityType, EntityTypes, Light, LightOwner, Vec3};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);

const FLOOR: &str = "isotope-map 1
spawn at 0 0 0 facing 0
spawn at 3 0 0 facing 0
box min -9 -9 -1 max 9 9 0 texture a
";
/// Its middle is at 4 4 1.
const CART: &str = "entity cart name cart
box min 3 3 0 max 5 5 2 texture a entity cart
";

fn lamp() -> Light {
    Light::new([255, 0, 0], 2.0, 8.0).unwrap()
}

/// Goes along a line, turned to the left by a quarter, with a lamp that shines ahead. It
/// is hidden after 120 ticks.
fn cart() -> EntityType {
    EntityType::new("cart", "").logic(|world, id| {
        if world.take_start(id)? {
            let middle = Vec3::new(4.0, 4.0, 1.0);
            let pose = |by| {
                let turn = glam::Quat::from_rotation_z(FRAC_PI_2);
                Pose::new(by, turn, middle).unwrap()
            };
            let (from, to) = (pose(Vec3::ZERO), Vec3::Z * 5.0);
            world.body_mut(id)?.motion = Motion::line(from, to, world.tick(), 0.025);
            let light = lamp().at(Vec3::X).unwrap().spot(40.0, Vec3::X).unwrap();
            world.set_light(LightOwner::Entity(id), Carrier::Entity(id), light)?;
        }
        if world.tick() == 120 {
            world.body_mut(id)?.hidden = true;
        }
        Ok(())
    })
}

/// Gives everyone a lamp in front of their eyes.
fn giver() -> EntityType {
    EntityType::new("giver", "").logic(|world, _| {
        let players: Vec<_> = world.players().iter().map(|player| player.id).collect();
        for id in players {
            let light = lamp().at(Vec3::new(2.0, 1.0, 0.0)).unwrap();
            let light = light.spot(40.0, Vec3::X).unwrap();
            world.set_light(LightOwner::Player(id), Carrier::Player(id), light)?;
        }
        Ok(())
    })
}

fn flasher() -> EntityType {
    EntityType::new("flasher", "").logic(|world, _| {
        if world.tick() == 60 {
            world.flash_light(Carrier::Place(Vec3::Z), lamp(), 0.25)?;
        }
        Ok(())
    })
}

struct Game {
    map: String,
    network: Network,
    server: Server,
    address: SocketAddr,
    now: Duration,
    /// With where each looks.
    sessions: Vec<(Session, [f32; 2])>,
}

impl Game {
    fn new(entities: &str, network: Network) -> Self {
        let map = format!("{FLOOR}{entities}");
        let parsed = map_text::parse(map.as_bytes()).unwrap();
        let mut entity_types = EntityTypes::default();
        for entity_type in [cart(), giver(), flasher()] {
            entity_types.register(entity_type).unwrap();
        }
        let config = Config {
            map: &parsed,
            map_name: "test".into(),
            map_checksum: 1,
            max_players: 4,
            entity_types,
        };
        let endpoint = network.endpoint();
        let address = endpoint.address();
        let server = Server::new(Box::new(endpoint), physics_classic::BACKEND, config).unwrap();
        Self {
            map,
            network,
            server,
            address,
            now: Duration::ZERO,
            sessions: Vec::new(),
        }
    }

    fn join(&mut self, look: [f32; 2]) {
        let map = self.map.clone();
        let session = Session::new(
            Box::new(self.network.endpoint()),
            self.address,
            physics_classic::BACKEND,
            Box::new(move |_| Ok((map_text::parse(map.as_bytes()).unwrap(), 1))),
        );
        self.sessions.push((session.unwrap(), look));
    }

    fn run(&mut self, ticks: u32) {
        for _ in 0..ticks {
            self.now += TICK;
            self.network.advance(TICK);
            self.server.update(self.now);
            for (session, [yaw, pitch]) in &mut self.sessions {
                let command = Command {
                    yaw: *yaw,
                    pitch: *pitch,
                    ..Command::default()
                };
                session.update(self.now, command).unwrap();
            }
        }
    }

    fn lights(&self, player: usize) -> Vec<HeardLight> {
        let (session, look) = &self.sessions[player];
        session.lights(self.now, *look)
    }
}

fn assert_near(a: Vec3, b: Vec3) {
    assert!(a.distance(b) < 1e-3, "{a} is not {b}");
}

#[test]
fn a_lamp_on_a_cart_moves_and_turns_with_it_also_for_who_joins_late() {
    let mut game = Game::new(CART, Network::default());
    game.join([0.0; 2]);
    game.run(60);
    game.join([0.0; 2]);
    game.run(40);
    for player in 0..2 {
        let [light] = game.lights(player)[..] else {
            panic!("{:?}", game.lights(player));
        };
        let pose = game.sessions[player].0.movers(game.now)[0];
        assert!(pose.place().z > 1.0, "{pose:?}");
        assert_near(light.place, pose.place() + Vec3::new(4.0, 5.0, 1.0));
        let (way, angle) = light.direction.unwrap();
        assert_near(way, Vec3::Y);
        assert_eq!((angle, light.radius), (40.0, 8.0));
        assert_eq!(light.color, Vec3::X * 2.0);
    }
    game.run(40);
    assert_eq!(game.lights(0), []);
}

#[test]
fn a_lamp_of_a_player_shines_where_they_look_for_everyone() {
    let mut game = Game::new("entity giver", Network::default());
    game.join([0.0; 2]);
    game.join([FRAC_PI_2, 0.0]);
    game.run(60);
    let eye = game.sessions[1].0.eye(game.now).unwrap();
    for player in 0..2 {
        let lights = game.lights(player);
        assert_eq!(lights.len(), 2);
        // Two forward, which is along y, and one to the left.
        let at = eye + Vec3::new(-1.0, 2.0, 0.0);
        let near = |light: &&HeardLight| light.place.distance(at) < 0.01;
        let light = lights.iter().find(near).expect("it is in front of them");
        assert_near(light.direction.unwrap().0, Vec3::Y);
    }
    // Looking up moves it at once for the player, and a moment later for the other one.
    game.sessions[1].1 = [FRAC_PI_2, 0.5];
    let highest = |game: &Game, player: usize| {
        let lights = game.lights(player).into_iter();
        let heights = lights.map(|light| light.direction.unwrap().0.z);
        heights.fold(f32::MIN, f32::max)
    };
    assert!((highest(&game, 1) - 0.5f32.sin()).abs() < 1e-3);
    assert!(highest(&game, 0).abs() < 1e-3);
    game.run(20);
    assert!((highest(&game, 0) - 0.5f32.sin()).abs() < 1e-3);
}

#[test]
fn a_flash_fades_and_ends_on_a_bad_connection_too() {
    let network = Network::with_faults(Duration::from_millis(40), 15);
    let mut game = Game::new("entity flasher", network);
    game.join([0.0; 2]);
    let mut seen = Vec::new();
    for _ in 0..150 {
        game.run(1);
        seen.extend(game.lights(0).first().map(|light| light.color.x));
    }
    assert!((14..=16).contains(&seen.len()), "{seen:?}");
    assert!(seen.is_sorted_by(|a, b| a > b), "{seen:?}");
    assert!(seen[0] > 1.8 && seen.last().unwrap() < &0.2, "{seen:?}");
    assert_eq!(game.lights(0), []);
}
