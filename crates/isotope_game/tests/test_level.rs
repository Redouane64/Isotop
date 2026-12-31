// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Players in `examples/test-level`: whether they can get everywhere, never get stuck
//! or out, and can try the weapons.

use content::Maps;
use game_client::session::Session;
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use glam::{Vec3, vec3};
use isotope_game::{MODULES, local_server};
use net_memory::Network;
use physics_api::{Command, Wet};
use std::f32::consts::FRAC_PI_2;
use std::path::Path;
use std::time::Duration;
use world::EffectKind;

const MAP: &[u8] = include_bytes!("../../../examples/test-level/maps/start.map");
const FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/test-level");
const PLAYERS: usize = 8;

struct Game {
    network: Network,
    server: Server,
    players: Vec<Session>,
    now: Duration,
}

impl Game {
    /// Each player starts at another spawn, in the order of the map.
    fn new(players: usize) -> Self {
        Self::on(Network::default(), players)
    }

    fn on(network: Network, players: usize) -> Self {
        let parsed = || map_text::parse(MAP).unwrap();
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
    fn step(&mut self, mut command: impl FnMut(usize, Vec3) -> Command) {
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
    fn step_first(&mut self, command: Command) {
        self.step(|player, _| match player {
            0 => command,
            _ => Command::default(),
        });
    }

    fn at(&self, player: usize) -> Vec3 {
        self.players[player].player().unwrap().position
    }

    /// The first player walks straight to a place.
    fn walk(&mut self, to: Vec3) {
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

    /// The only player looks where they swim, and stops there.
    fn swim(&mut self, to: Vec3) {
        for _ in 0..8 * TICKS_PER_SECOND {
            let way = to - self.at(0);
            if way.length() < 0.25 {
                return;
            }
            let speed = (way.length() * 60.0).clamp(30.0, 127.0);
            self.step(|_, _| Command {
                forward: speed as i8,
                yaw: way.y.atan2(way.x),
                pitch: way.z.atan2(way.truncate().length()),
                ..Default::default()
            });
        }
        panic!("got to {} on the way to {to}", self.at(0));
    }

    /// Goes on in one direction until out of the water, and on the ground.
    fn leave(&mut self, yaw: f32, pitch: f32) {
        for _ in 0..3 * TICKS_PER_SECOND {
            self.step(|_, _| Command {
                forward: 127,
                yaw,
                pitch,
                ..Default::default()
            });
            let player = self.players[0].player().unwrap();
            if player.on_ground && player.position.z.abs() < 0.03 {
                return;
            }
        }
        panic!("is still at {}", self.at(0));
    }

    /// How the only player is in the water.
    fn wet(&self) -> Wet {
        let session = &self.players[0];
        let wet = session.physics().unwrap().wet(session.player().unwrap());
        wet.expect("the player is in the water")
    }

    /// Looks at a place from where the first player is, and presses the use key.
    fn press(&mut self, target: Vec3) {
        self.stand(0.5);
        let use_key = Command {
            use_key: true,
            ..self.aim(target)
        };
        self.tap(use_key);
    }

    /// The same with the left mouse button.
    fn fire(&mut self, target: Vec3) {
        let fire = Command {
            fire: true,
            ..self.aim(target)
        };
        self.tap(fire);
    }

    fn aim(&self, target: Vec3) -> Command {
        let way = target - (self.at(0) + Vec3::Z * 1.63);
        Command {
            yaw: way.y.atan2(way.x),
            pitch: way.z.atan2(way.truncate().length()),
            ..Default::default()
        }
    }

    /// The first player does this for a moment, and lets go.
    fn tap(&mut self, command: Command) {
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

    /// Messages on the screen of a player since the last call.
    fn messages(&mut self, player: usize) -> Vec<String> {
        let effects = self.players[player].take_effects().into_iter();
        let texts = effects.filter_map(|effect| match effect.kind() {
            EffectKind::Message(text) => Some(text.clone()),
            _ => None,
        });
        texts.collect()
    }

    /// The first player walks from the bunker to the range.
    fn walk_to_range(&mut self) {
        self.walk(vec3(-23.0, -3.0, 0.0));
        self.walk(vec3(-16.0, -3.0, 0.0));
        self.walk(vec3(-13.0, 0.0, 0.0));
        self.walk(vec3(-11.0, 4.4, 0.0));
        self.walk(vec3(1.6, 4.4, 0.0));
        self.walk(RANGE);
    }

    fn stand(&mut self, seconds: f32) {
        for _ in 0..(seconds * TICKS_PER_SECOND as f32) as u32 {
            self.step(|_, _| Command::default());
        }
    }

    /// How far a door, lift or train is from where the map puts it.
    fn moved(&self, name: &str) -> f32 {
        let world = self.server.world();
        let entity = world.find(name).next().unwrap();
        world.body(entity).unwrap().motion.at(world.tick()).length()
    }

    fn is_broken(&self, name: &str) -> bool {
        self.server.world().find(name).next().is_none()
    }
}

#[test]
fn a_player_reaches_every_area_in_a_circle() {
    let mut game = Game::new(1);
    // From the bunker through the gate, and up to the walkway.
    game.walk(vec3(-25.0, 3.0, 0.0));
    game.walk(vec3(-17.0, 2.8, 0.0));
    game.walk(vec3(-15.0, 0.0, 0.0));
    game.walk(vec3(-12.9, 6.8, 0.0));
    game.walk(vec3(-7.0, 6.8, 3.2));
    game.walk(vec3(13.0, 6.7, 3.2));
    // The control room, whose button closes the gate and opens it again.
    game.walk(vec3(15.6, 6.2, 3.2));
    assert_eq!(game.moved("gate"), 0.0);
    for closed in [true, false] {
        game.press(vec3(14.6, 5.35, 4.45));
        game.stand(3.0);
        assert_eq!(game.moved("gate") > 3.0, closed);
    }
    // Also while watching the gate through the window beside the button.
    game.walk(vec3(15.6, 5.3, 3.2));
    for closed in [true, false] {
        game.press(vec3(14.5, 4.6, 4.6));
        game.stand(3.0);
        assert_eq!(game.moved("gate") > 3.0, closed);
    }
    // Down and up and down again with the lift, by its button.
    game.walk(vec3(20.6, 7.6, 3.2));
    game.stand(3.0);
    game.walk(vec3(20.3, 6.5, 3.2));
    game.walk(vec3(22.4, 6.8, 3.2));
    for height in [0.2, 3.2, 0.2] {
        let button = vec3(20.95, 7.9, game.at(0).z + 1.05);
        game.press(button);
        game.stand(3.0);
        assert!((game.at(0).z - height).abs() < 0.02, "{}", game.at(0));
    }
    // The store, and its door to the yard and back.
    game.walk(vec3(19.0, 6.0, 0.0));
    game.walk(vec3(16.2, 0.0, 0.0));
    game.stand(1.0);
    game.walk(vec3(12.0, 0.0, 0.0));
    game.walk(vec3(17.0, 0.0, 0.0));
    // The tunnels and the pump room, with crates to break.
    game.walk(vec3(18.4, -3.5, 0.0));
    game.walk(vec3(18.4, -13.8, 0.0));
    game.walk(vec3(2.0, -13.8, 0.0));
    let crates = ["crate-beside", "crate-below", "crate-above"];
    assert!(!crates.iter().any(|name| game.is_broken(name)));
    game.walk(vec3(3.0, -11.7, 0.0));
    game.walk(vec3(3.0, -10.3, 0.0));
    assert!(crates.iter().all(|name| game.is_broken(name)));
    // Out over the water, and back in through the west tunnel to the bunker.
    game.walk(vec3(0.0, -10.5, 0.0));
    game.walk(vec3(0.0, -4.0, 0.0));
    game.walk(vec3(0.0, -10.5, 0.0));
    game.walk(vec3(-6.0, -11.2, 0.0));
    game.walk(vec3(-23.0, -11.2, 0.0));
    game.walk(vec3(-23.0, -4.0, 0.0));
    game.walk(vec3(-16.0, 2.8, 0.0));
    // The gate works from here as well, also for a player who looks straight
    // ahead, a little above the button.
    game.walk(vec3(-15.4, 2.8, 0.0));
    for (height, closed) in [(1.3, true), (1.63, false), (1.63, true)] {
        assert_eq!(game.moved("gate") == 0.0, closed);
        game.press(vec3(-14.9, 2.8, height));
        game.stand(3.0);
        assert_eq!(game.moved("gate") > 3.0, closed);
    }
}

#[test]
fn a_ladder_leads_from_the_store_door_to_the_walkway_and_back() {
    let mut game = Game::new(1);
    game.walk(vec3(-25.0, 3.0, 0.0));
    game.walk(vec3(-17.0, 2.8, 0.0));
    game.walk(vec3(-13.0, 0.0, 0.0));
    game.walk(vec3(13.0, 0.0, 0.0));
    game.walk(vec3(13.0, 4.8, 0.0));
    let climb = |forward, pitch| Command {
        forward,
        yaw: FRAC_PI_2,
        pitch,
        ..Default::default()
    };
    let mut highest = 0.0f32;
    for _ in 0..TICKS_PER_SECOND {
        game.step(|_, _| climb(127, 0.6));
        highest = highest.max(game.at(0).z);
    }
    let top = game.at(0);
    assert!(top.y > 6.0 && (top.z - 3.2).abs() < 0.01, "{top}");
    assert!(highest < 3.21, "{highest}");
    // To the control room, and down backwards.
    game.walk(vec3(15.6, 6.6, 3.2));
    game.walk(vec3(13.0, 6.4, 3.2));
    for _ in 0..TICKS_PER_SECOND {
        game.step(|_, _| climb(-127, 0.6));
    }
    let bottom = game.at(0);
    assert!(bottom.y < 5.0 && bottom.z.abs() < 0.01, "{bottom}");
    game.walk(vec3(13.0, 0.0, 0.0));
}

#[test]
fn the_window_breaks_and_the_barge_carries() {
    let mut game = Game::new(1);
    game.walk(vec3(-25.0, 3.0, 0.0));
    game.walk(vec3(-17.0, 2.8, 0.0));
    game.walk(vec3(-13.0, 0.0, 0.0));
    game.walk(vec3(-10.6, -4.4, 0.0));
    // Waits until it has left and come back, and rides it to the other end.
    for is_away in [true, false] {
        while (game.moved("barge") > 0.0) != is_away {
            assert!(game.now < Duration::from_secs(60));
            game.stand(0.1);
        }
    }
    game.walk(vec3(-10.6, -6.6, 0.0));
    game.stand(13.5);
    let at = game.at(0);
    assert!((at.x - 7.4).abs() < 0.4 && at.z.abs() < 0.02, "{at}");
    game.walk(vec3(12.6, -4.0, 0.0));
    game.walk(vec3(13.0, 0.0, 0.0));
    game.stand(1.0);
    game.walk(vec3(16.0, 0.0, 0.0));
    game.walk(vec3(20.6, 7.6, 0.0));
    game.stand(3.0);
    game.walk(vec3(20.3, 6.5, 0.0));
    if game.moved("cargo") > 0.0 {
        game.press(vec3(20.95, 7.9, 1.25));
        game.stand(3.0);
    }
    game.walk(vec3(22.4, 6.8, 0.2));
    game.press(vec3(20.95, 7.9, 1.25));
    game.stand(3.0);
    game.walk(vec3(16.0, 3.4, 3.2));
    assert!(!game.is_broken("window"));
    game.walk(vec3(14.7, 3.4, 3.2));
    game.stand(0.1);
    assert!(game.is_broken("window"));
}

#[test]
fn whoever_falls_into_the_water_gets_out_again() {
    let mut game = Game::new(1);
    game.walk(vec3(-25.0, 3.0, 0.0));
    game.walk(vec3(-17.0, 2.8, 0.0));
    game.walk(vec3(-13.0, 0.0, 0.0));
    // Sinks to the bottom, which is too deep to breathe, but not on the ford.
    game.walk(vec3(-5.6, -4.5, 0.0));
    game.swim(vec3(-5.6, -5.8, -1.7));
    game.stand(1.5);
    assert!((game.wet().eyes - 0.42).abs() < 0.02, "{}", game.at(0));
    game.swim(vec3(0.0, -5.8, -0.42));
    assert!(!game.wet().swims && (game.wet().feet - 0.07).abs() < 0.02);
    game.walk(vec3(0.0, -4.0, 0.0));
    game.walk(vec3(0.0, -5.8, -0.42));
    // By the ladder at the east end.
    game.swim(vec3(5.0, -5.8, -2.1));
    game.swim(vec3(13.0, -5.9, -2.1));
    assert!(game.wet().eyes > 0.0);
    game.leave(FRAC_PI_2, 0.6);
    assert!(game.at(0).y > -5.5, "{}", game.at(0));
    // And over the edge, for someone who swims to it at the surface.
    game.walk(vec3(8.0, -4.4, 0.0));
    game.swim(vec3(8.0, -6.6, -1.7));
    game.leave(FRAC_PI_2, 0.0);
    assert!(game.at(0).y > -5.5, "{}", game.at(0));
}

#[test]
fn a_flooded_tunnel_leads_from_the_channel_to_the_west_tunnel() {
    let mut game = Game::new(1);
    game.walk(vec3(-25.0, 3.0, 0.0));
    game.walk(vec3(-17.0, 2.8, 0.0));
    game.walk(vec3(-12.9, 0.0, 0.0));
    game.walk(vec3(-12.9, -4.4, 0.0));
    game.swim(vec3(-12.9, -6.6, -2.3));
    for y in [-9.0, -10.5, -11.9] {
        game.swim(vec3(-12.9, y, -2.25));
        assert!(game.wet().eyes > 0.2, "{}", game.at(0));
    }
    game.swim(vec3(-12.9, -11.9, -1.75));
    assert_eq!(game.wet().eyes, 0.0);
    game.leave(FRAC_PI_2, 0.0);
    game.walk(vec3(-23.0, -10.8, 0.0));
    game.walk(vec3(-23.0, -4.0, 0.0));
}

#[test]
fn a_crate_leads_onto_the_shelf_of_the_control_room() {
    let mut game = Game::new(4);
    game.players.drain(..3);
    for _ in 0..12 * TICKS_PER_SECOND {
        game.step(|_, _| Command::default());
    }
    game.walk(vec3(19.0, 3.9, 3.2));
    let pushed = |game: &Game| game.moved("shelf-crate");
    for _ in 0..3 * TICKS_PER_SECOND {
        // Until the crate is at the edge of the shelf, or below it.
        if pushed(&game) > 1.4 {
            break;
        }
        game.step(|_, _| Command {
            forward: 80,
            yaw: FRAC_PI_2,
            ..Default::default()
        });
    }
    assert!(pushed(&game) > 1.4, "{}", pushed(&game));
    for tick in 0..4 * TICKS_PER_SECOND {
        game.step(|_, at| Command {
            forward: if at.y < 7.2 { 100 } else { 0 },
            yaw: FRAC_PI_2,
            jump: tick % 60 < 30 && at.z < 5.0,
            duck: at.z > 4.0,
            ..Default::default()
        });
    }
    let at = game.at(0);
    assert!((at.z - 5.2).abs() < 0.03, "{at}");
}

/// Behind the stripes of the range.
const RANGE: Vec3 = vec3(1.6, 6.8, 0.0);
const TARGET: Vec3 = vec3(-7.9, 6.7, 1.5);

/// Where a weapon hangs in the bunker.
fn rack(weapon: &str) -> Vec3 {
    let y = match weapon {
        "pistol" => -1.4,
        "shotgun" => -2.3,
        "crowbar" => -3.2,
        "grenade" => -4.1,
        _ => panic!("no rack for {weapon}"),
    };
    vec3(-25.9, y, 1.35)
}

/// The first player is on the range with a weapon from the bunker.
fn on_range(weapon: &str, network: Network, players: usize) -> Game {
    let mut game = Game::on(network, players);
    let rack = rack(weapon);
    game.walk(vec3(-24.8, rack.y, 0.0));
    game.press(rack);
    game.stand(0.3);
    assert_eq!(game.players[0].weapon(), Some(weapon));
    game.walk_to_range();
    game.stand(0.5);
    game
}

#[test]
fn the_racks_give_weapons_and_take_them_back() {
    let mut game = Game::new(1);
    let holds = |game: &Game| {
        let world = game.server.world();
        let player = world.players()[0].id;
        world.held(player).map(|item| item.name().to_string())
    };
    for weapon in ["pistol", "shotgun", "crowbar", "grenade"] {
        let rack = rack(weapon);
        game.walk(vec3(-24.8, rack.y, 0.0));
        for expected in [Some(weapon), None, Some(weapon)] {
            game.press(rack);
            game.stand(0.2);
            assert_eq!(game.players[0].weapon(), expected);
            assert_eq!(holds(&game).as_deref(), expected);
        }
    }
    // The wrench replaces a weapon.
    game.walk(vec3(-24.8, 0.0, 0.0));
    for expected in [Some("wrench"), None] {
        game.press(vec3(-25.9, 0.0, 1.35));
        game.stand(0.2);
        assert_eq!(game.players[0].weapon(), None);
        assert_eq!(holds(&game).as_deref(), expected);
    }
}

#[test]
fn a_key_of_the_level_empties_the_hands_anywhere() {
    let mut game = on_range("pistol", Network::default(), 2);
    game.players[1].hold(&["put-away"]);
    game.stand(0.2);
    assert_eq!(game.players[0].weapon(), Some("pistol"));
    game.players[0].hold(&["put-away"]);
    game.stand(0.2);
    assert_eq!(game.players[0].weapon(), None);
}

/// Alone, and with 100 ms there and back.
fn networks() -> [Network; 2] {
    [0, 50].map(|delay| Network::with_faults(Duration::from_millis(delay), 0))
}

#[test]
fn guns_break_things_on_the_range_and_the_target_tells_the_damage() {
    networks().into_iter().for_each(try_guns);
}

fn try_guns(network: Network) {
    let mut game = on_range("pistol", network.clone(), 1);
    assert!(!game.is_broken("range-glass"));
    game.fire(vec3(-5.4, 7.5, 0.9));
    game.stand(0.5);
    assert!(game.is_broken("range-glass"));
    game.fire(TARGET);
    game.stand(0.5);
    assert_eq!(game.messages(0), ["Target: 8"]);

    let mut game = on_range("shotgun", network, 1);
    assert!(!game.is_broken("range-stone"));
    game.fire(vec3(-5.0, 6.0, 0.5));
    game.stand(1.0);
    assert!(game.is_broken("range-stone"));
    game.messages(0);
    // From close by, where all pellets hit.
    game.walk(vec3(1.6, 4.4, 0.0));
    game.walk(vec3(-5.1, 4.4, 0.0));
    game.walk(vec3(-5.1, 6.4, 0.0));
    game.stand(0.5);
    game.fire(TARGET);
    game.stand(0.5);
    assert_eq!(game.messages(0), ["Target: 40"]);
}

#[test]
fn a_crowbar_breaks_what_is_close() {
    networks().into_iter().for_each(try_crowbar);
}

fn try_crowbar(network: Network) {
    let mut game = on_range("crowbar", network, 1);
    game.walk(vec3(-4.4, 6.8, 0.0));
    game.walk(vec3(-4.7, 7.6, 0.0));
    game.stand(0.5);
    assert!(!game.is_broken("range-glass"));
    game.fire(vec3(-5.4, 7.6, 1.2));
    game.stand(0.5);
    assert!(game.is_broken("range-glass") && !game.is_broken("range-wood"));
}

#[test]
fn a_grenade_breaks_things_on_the_range_and_hits_the_target() {
    networks().into_iter().for_each(try_grenade);
}

fn try_grenade(network: Network) {
    let mut game = on_range("grenade", network, 1);
    game.fire(TARGET);
    game.stand(2.0);
    let names = ["range-wood", "range-glass", "range-metal", "range-stone"];
    assert!(!names.iter().any(|name| game.is_broken(name)));
    assert!(game.messages(0).is_empty());
    game.stand(1.5);
    assert!(names.iter().any(|name| game.is_broken(name)));
    assert!(game.moved("range-crate") > 0.05);
    let messages = game.messages(0);
    let [message] = &messages[..] else {
        panic!("{messages:?}");
    };
    let damage = message.strip_prefix("Target: ").unwrap();
    assert!((1..=100).contains(&damage.parse::<u32>().unwrap()));
}

#[test]
fn every_weapon_fires_with_the_click_on_a_slow_connection() {
    let [_, slow] = networks();
    for (weapon, left) in [
        ("pistol", 16),
        ("shotgun", 7),
        ("crowbar", 0),
        ("grenade", 4),
    ] {
        let mut game = on_range(weapon, slow.clone(), 1);
        let gun = |game: &Game| game.players[0].gun().unwrap().gun;
        let ready = gun(&game).ready;
        game.step_first(Command {
            fire: true,
            ..Command::default()
        });
        assert_ne!(gun(&game).ready, ready, "{weapon}");
        assert_eq!(gun(&game).magazine, left, "{weapon}");
        game.stand(0.3);
        // The server agrees.
        assert_ne!(gun(&game).ready, ready, "{weapon}");
        assert_eq!(gun(&game).magazine, left, "{weapon}");
    }
}

#[test]
fn a_shot_at_another_player_is_told_with_a_slow_connection() {
    let network = Network::with_faults(Duration::from_millis(50), 0);
    let mut game = on_range("pistol", network, 2);
    // The other one is still where they started, at the far end of the walkway.
    let other = game.players[0].figures(game.now)[0].position;
    assert!(other.distance(vec3(12.6, 7.0, 0.0)) < 0.1, "{other}");
    game.fire(other + Vec3::Z * 1.1);
    game.stand(0.5);
    assert_eq!(game.messages(0), ["Player, chest: 8"]);
    assert!(game.messages(1).is_empty());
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
    let mut game = Game::new(PLAYERS);
    let starts: Vec<Vec3> = (0..PLAYERS).map(|player| game.at(player)).collect();
    let map = map_text::parse(MAP).unwrap();
    let spawns: Vec<Vec3> = map.spawns.iter().map(|spawn| spawn.position).collect();
    assert_eq!(starts, spawns);

    let mut dice = Dice(134);
    let mut commands = [Command::default(); PLAYERS];
    for round in 0..40 {
        let from: Vec<Vec3> = (0..PLAYERS).map(|player| game.at(player)).collect();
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
            game.step(|player, _| commands[player]);
            for (player, furthest) in furthest.iter_mut().enumerate() {
                let at = game.at(player);
                *furthest = furthest.max(at.distance(from[player]));
                let inside = at.cmpgt(vec3(-26.0, -15.0, -2.41)) & at.cmplt(vec3(24.0, 8.0, 6.5));
                assert!(inside.all(), "player {player} is at {at}");
            }
        }
        for (player, furthest) in furthest.iter().enumerate() {
            let at = game.at(player);
            assert!(
                *furthest > 1.0,
                "player {player} is stuck at {at} in {round}"
            );
        }
    }
    assert_eq!(game.server.player_count(), PLAYERS);
}
