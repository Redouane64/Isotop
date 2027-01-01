// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Things that players carry turn with them in the picture, for the player and for
//! others, and lie as the server knows them afterwards.

use assets::{Asset, Assets, Embedded, Importer, Importers, Model};
use game_client::loading::Contents;
use game_client::scene::Scene;
use game_client::session::Session;
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use glam::{Mat4, Vec3};
use isotope_game::local_server;
use map_api::Map;
use map_build::{Quality, Settings};
use net_memory::Network;
use physics_api::{Command, Motion, Pose, Turn};
use render_api::{Material, Target};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::time::Duration;
use world::{EntityType, EntityTypes};

const STILL: Command = Command {
    forward: 0,
    side: 0,
    yaw: 0.0,
    pitch: 0.0,
    jump: false,
    duck: false,
    use_key: false,
};
/// Where the first player looks to pick up what lies in front of them.
const DOWN: f32 = -0.7;

const CUBE: &str = "box min -2 -0.2 0 max -1.6 0.2 0.4 texture a entity thing";
const PLANK: &str = "box min -1.9 -0.35 0 max -1.7 0.35 0.4 texture a entity thing";
/// As wide as deep, but higher on one side.
const STEP: &str = "box min -2 -0.2 0 max -1.6 0.2 0.2 texture a entity thing
    box min -1.8 -0.2 0.2 max -1.6 0.2 0.4 texture a entity thing";
const MODEL: &str = "model block at -1.8 0 0 scale 0.4 entity thing";

fn assets() -> Assets {
    let mut importers = Importers::default();
    let read = |_: &[u8]| Ok(Model::placeholder());
    let importer = Importer::new::<Model>("test", 1, &["glb"], read);
    importers.add(importer).unwrap();
    let files: &[(&str, &[u8])] = &[("models/block.glb", b"block")];
    Assets::new(vec![Box::new(Embedded(files))], importers, None)
}

/// A floor that turns to the left without an end, once everyone is there.
fn turntable() -> EntityType {
    EntityType::new("turntable", "").logic(|world, id| {
        if world.tick() == 5 * TICKS_PER_SECOND {
            let turn = Turn {
                base: Pose::HOME,
                axis: Vec3::Z,
                from: 0.0,
                to: f32::INFINITY,
                start: world.tick() + 15,
                speed: 0.01,
            };
            world.body_mut(id)?.motion = Motion::turning(turn).unwrap();
        }
        Ok(())
    })
}

/// A yard with one thing to carry, a player in front of it, and one who watches.
fn yard(thing: &str) -> Map {
    with_spawns("spawn at -3 0 0\nspawn at -3 5 0", thing)
}

fn with_spawns(spawns: &str, thing: &str) -> Map {
    let map = format!(
        "isotope-map 1
        ambient 200 200 200
        {spawns}
        box min -10 -10 -1 max 10 10 0 texture a
        entity pushable name thing carry true
        {thing}"
    );
    let mut map = map_text::parse(map.as_bytes()).unwrap();
    assert!(content::place_models(&mut map, &assets(), "test").is_empty());
    map
}

struct Game {
    map: Map,
    network: Network,
    server: Server,
    /// Who carries, and who watches.
    players: Vec<Session>,
    now: Duration,
}

impl Game {
    fn new(network: Network, thing: &str) -> Self {
        Self::on(network, yard(thing))
    }

    fn on(network: Network, map: Map) -> Self {
        let physics = physics_classic::BACKEND;
        let modules: [&dyn modules::Module; 2] =
            [&pushables::PushablesModule, &mechanisms::MechanismsModule];
        let mut types: EntityTypes = modules::assemble(&modules).unwrap().take().unwrap();
        types.register(turntable()).unwrap();
        let served = (map.clone(), 1);
        let (mut server, address) =
            local_server(&network, physics, types, "test", served, 2).unwrap();
        server.set_actions(["throw".to_string()]);
        let mut game = Self {
            map,
            network,
            server,
            players: Vec::new(),
            now: Duration::ZERO,
        };
        for _ in 0..2 {
            let map = game.map.clone();
            let load_map = move |_: &str| Ok((map.clone(), 1));
            let transport = Box::new(game.network.endpoint());
            let session = Session::new(transport, address, physics, Box::new(load_map));
            game.players.push(session.unwrap());
            game.run(1.0, STILL);
        }
        game
    }

    /// The first player gives this command. What both see must never jump.
    fn run(&mut self, seconds: f32, command: Command) {
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        for _ in 0..(seconds * TICKS_PER_SECOND as f32).round() as u32 {
            let before: Vec<_> = (0..self.players.len()).map(|i| self.angle(i)).collect();
            self.now += tick;
            self.network.advance(tick);
            self.server.update(self.now);
            for (i, player) in self.players.iter_mut().enumerate() {
                let command = if i == 0 { command } else { STILL };
                player.update(self.now, command).unwrap();
            }
            for (i, before) in before.into_iter().enumerate() {
                let turned = apart(self.angle(i), before);
                assert!(turned < 0.35, "jumped by {turned} for {i}");
            }
        }
    }

    /// The same for someone who looks where the floor or a teleporter turns them.
    fn ride(&mut self, seconds: f32, yaw: &mut f32, use_key: bool) {
        for _ in 0..(seconds * TICKS_PER_SECOND as f32).round() as u32 {
            let command = Command {
                yaw: *yaw,
                pitch: DOWN,
                use_key,
                ..STILL
            };
            self.run(1.0 / TICKS_PER_SECOND as f32, command);
            *yaw += self.players[0].take_turn(self.now);
        }
    }

    /// Looks somewhere else, little by little.
    fn turn(&mut self, from: f32, to: f32, pitch: f32) {
        for i in 1..=30 {
            let yaw = from + (to - from) * i as f32 / 30.0;
            self.run(
                1.0 / TICKS_PER_SECOND as f32,
                Command {
                    yaw,
                    pitch,
                    ..STILL
                },
            );
        }
    }

    fn look(&mut self, seconds: f32, yaw: f32, pitch: f32) {
        self.run(
            seconds,
            Command {
                yaw,
                pitch,
                ..STILL
            },
        );
    }

    fn press(&mut self, yaw: f32) {
        let press = Command {
            yaw,
            pitch: DOWN,
            use_key: true,
            ..STILL
        };
        self.run(0.2, press);
        self.look(0.6, yaw, DOWN);
    }

    fn is_carried(&self) -> bool {
        let world = self.server.world();
        let thing = world.find("thing").next().unwrap();
        world.body(thing).unwrap().carried_by.is_some()
    }

    /// How far the thing is turned for a player. It must be upright, and turned around
    /// its own middle.
    fn angle(&self, player: usize) -> f32 {
        let session = &self.players[player];
        let (Some(shown), Some(moved)) = (
            session.shown_movers(self.now).first().copied(),
            session.movers(self.now).first().copied(),
        ) else {
            return 0.0;
        };
        let up = shown.turn() * Vec3::Z;
        assert!(up.distance(Vec3::Z) < 1e-5, "{up}");
        let (min, max) = self.map.mover_bounds(0).unwrap();
        let middle = (min + max) / 2.0;
        let place = shown.apply(middle);
        assert!(place.distance(moved.apply(middle)) < 1e-4, "{place}");
        shown.yaw()
    }

    fn assert_angles(&self, wanted: f32) {
        for player in 0..2 {
            let angle = self.angle(player);
            assert!(
                apart(angle, wanted) < 0.001,
                "{angle}, not {wanted}, for {player}"
            );
        }
    }
}

fn apart(a: f32, b: f32) -> f32 {
    ((a - b + PI).rem_euclid(TAU) - PI).abs()
}

fn networks() -> [Network; 2] {
    let delay = Duration::from_millis(100);
    [Network::default(), Network::with_faults(delay, 10)]
}

#[test]
fn a_carried_thing_turns_with_the_carrier_for_everyone() {
    for thing in [CUBE, PLANK, STEP, MODEL] {
        for network in networks() {
            let mut game = Game::new(network, thing);
            game.look(0.5, 0.3, DOWN);
            game.assert_angles(0.0);
            game.press(0.3);
            assert!(game.is_carried());
            game.assert_angles(0.3);
            // More than once around, and all the way up and down.
            let mut yaw = 0.3;
            for (to, pitch) in [(2.0, 0.0), (4.5, 1.5), (7.5, -1.5)] {
                game.turn(yaw, to, pitch);
                assert!(apart(game.angle(0), to) < 0.001, "at once");
                game.look(0.6, to, pitch);
                game.assert_angles(to);
                yaw = to;
            }
        }
    }
}

#[test]
fn the_nearest_side_stays_in_front_of_who_picks_it_up() {
    // To the left of the player, by more than an eighth of a turn.
    let thing = "box min -2.6 0.6 0 max -2.2 1 0.4 texture a entity thing";
    let mut game = Game::new(Network::default(), thing);
    game.look(0.5, 1.0, DOWN);
    game.press(1.0);
    assert!(game.is_carried());
    game.assert_angles(1.0 - FRAC_PI_2);
}

#[test]
fn it_lies_as_the_server_knows_it_after_it_was_set_down_or_thrown() {
    // Where the player looks at last, and how each thing then lies.
    let cases = [
        (0.6, [0.0, 0.0, 0.0]),
        (1.4, [FRAC_PI_2, 0.0, 0.0]),
        (1.8, [FRAC_PI_2, PI, 0.0]),
        (3.3, [PI, PI, 0.0]),
        (-1.4, [-FRAC_PI_2, 0.0, 0.0]),
    ];
    for (yaw, wanted) in cases {
        for (thing, wanted) in [CUBE, PLANK, STEP].into_iter().zip(wanted) {
            for throws in [false, true] {
                for network in networks() {
                    let mut game = Game::new(network, thing);
                    game.look(0.4, 0.0, DOWN);
                    game.press(0.0);
                    assert!(game.is_carried());
                    game.turn(0.0, yaw, DOWN);
                    game.look(0.4, yaw, DOWN);
                    if throws {
                        game.players[0].hold(&["throw"]);
                        game.look(0.2, yaw, 0.2);
                        game.players[0].hold(&[]);
                        game.look(1.8, yaw, 0.2);
                    } else {
                        game.press(yaw);
                        game.look(0.4, yaw, DOWN);
                    }
                    assert!(!game.is_carried());
                    game.assert_angles(wanted);
                    // Nobody touches it, so it stays like this.
                    game.turn(yaw, yaw + 1.0, 0.0);
                    game.assert_angles(wanted);
                }
            }
        }
    }
}

#[test]
fn it_does_not_stay_turned_when_the_carrier_leaves() {
    let mut game = Game::new(Network::default(), PLANK);
    game.look(0.4, 0.0, DOWN);
    game.press(0.0);
    game.turn(0.0, 1.0, 0.0);
    game.look(0.5, 1.0, 0.0);
    assert!((game.angle(1) - 1.0).abs() < 0.001);
    let mut carrier = game.players.remove(0);
    carrier.leave();
    game.run(1.5, STILL);
    assert!(!game.is_carried());
    assert_eq!(game.angle(0), 0.0);
}

#[test]
fn a_floor_that_turns_the_carrier_turns_what_they_carry() {
    let thing = "box min 0.9 -0.2 0.2 max 1.3 0.2 0.6 texture a entity thing
        box min -3 -3 0 max 3 3 0.2 texture a entity table
        entity turntable name table";
    for network in networks() {
        let map = with_spawns("spawn at 0 0 0.2\nspawn at -3 5 0", thing);
        let mut game = Game::on(network, map);
        let mut yaw = 0.0;
        game.ride(0.5, &mut yaw, false);
        game.ride(0.2, &mut yaw, true);
        game.ride(0.6, &mut yaw, false);
        assert!(game.is_carried());
        game.assert_angles(0.0);
        // The player only turns because the floor does.
        while yaw < 1.3 {
            assert!(game.now < Duration::from_secs(20), "{yaw}");
            game.ride(0.1, &mut yaw, false);
            let angle = game.angle(0);
            assert!(apart(angle, yaw) < 0.02, "{angle}, not {yaw}");
            let seen = game.players[1].figures(game.now)[0].yaw;
            let angle = game.angle(1);
            assert!(apart(angle, seen) < 0.02, "{angle}, not {seen}");
        }
        // Both choose the same side when it is set down.
        game.ride(0.2, &mut yaw, true);
        game.ride(0.8, &mut yaw, false);
        assert!(!game.is_carried());
        game.assert_angles(FRAC_PI_2);
    }
}

#[test]
fn who_was_turned_by_a_teleporter_picks_up_the_same_side_for_everyone() {
    let thing = "box min 4.8 1 0 max 5.2 1.4 0.4 texture a entity thing
        entity teleporter min \"-1 -1 0\" max \"1 1 1\" exit \"5 0 0\" facing 90";
    for network in networks() {
        let map = with_spawns("spawn at 0 0 0\nspawn at -3 5 0", thing);
        let mut game = Game::on(network, map);
        // Turned before the first command, and so not by `take_turn`, or right after it.
        let mut yaw = 0.0;
        game.ride(0.5, &mut yaw, false);
        assert!(apart(yaw, FRAC_PI_2) < 0.01, "{yaw}");
        game.ride(0.2, &mut yaw, true);
        game.ride(0.6, &mut yaw, false);
        assert!(game.is_carried());
        game.assert_angles(0.0);
        game.ride(0.2, &mut yaw, true);
        game.ride(0.8, &mut yaw, false);
        assert!(!game.is_carried());
        game.assert_angles(0.0);
    }
}

/// Shapes and models are drawn in different ways.
#[test]
fn the_scene_draws_shapes_and_models_turned() {
    let thing = format!("{CUBE}\nmodel block at -1.8 0 0.4 scale 0.2 solid none entity thing");
    let mut game = Game::new(Network::default(), &thing);
    game.look(0.4, 0.0, DOWN);
    game.press(0.0);
    game.turn(0.0, 1.0, 0.0);
    let shown = game.players[0].shown_movers(game.now);

    let target = Target::Offscreen {
        width: 64,
        height: 64,
    };
    let mut renderer = (render_soft::BACKEND.create)(target).unwrap();
    let settings = Settings::new(Quality::Preview);
    let contents = Contents::load(&game.map, &assets(), settings, |_| true).unwrap();
    let scene = Scene::new(renderer.as_mut(), contents).unwrap();
    let draws = scene.draws(None, &[], &shown, Duration::ZERO);
    let turned = |transform: Mat4| {
        let x = transform.x_axis;
        apart(x.y.atan2(x.x), 1.0) < 0.001
    };
    let (mut shapes, mut models) = (0, 0);
    for draw in &draws {
        match draw.material {
            Material::Model { .. } => {
                assert!(turned(draw.transform));
                models += 1;
            }
            _ if draw.transform != Mat4::IDENTITY => {
                assert!(turned(draw.transform));
                shapes += 1;
            }
            _ => {}
        }
    }
    assert!(shapes > 0 && models > 0, "{shapes} {models}");
}
