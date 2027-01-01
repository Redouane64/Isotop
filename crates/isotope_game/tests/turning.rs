// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Swinging doors, levers, wheels and rotors as players meet them.

use game_client::session::Session;
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use glam::Vec3;
use isotope_game::local_server;
use map_api::Map;
use net_memory::Network;
use physics_api::{Command, Pose};
use std::time::Duration;

struct Game {
    network: Network,
    server: Server,
    map: Map,
    players: Vec<Session>,
    now: Duration,
}

impl Game {
    fn new(network: Network, map: &str, players: usize) -> Self {
        let map = map_text::parse(map.as_bytes()).unwrap();
        let mut registry = modules::assemble(&[&mechanisms::MechanismsModule]).unwrap();
        let types = registry.take().unwrap();
        let physics = physics_classic::BACKEND;
        let (server, address) =
            local_server(&network, physics, types, "test", (map.clone(), 1), players).unwrap();
        let join = |_| {
            let map = map.clone();
            let load = Box::new(move |_: &str| Ok((map.clone(), 1)));
            Session::new(Box::new(network.endpoint()), address, physics, load).unwrap()
        };
        let players = (0..players).map(join).collect();
        let mut game = Self {
            network,
            server,
            map,
            players,
            now: Duration::ZERO,
        };
        while game.players.iter().any(|player| player.player().is_none()) {
            assert!(game.now < Duration::from_secs(9), "nobody can join");
            game.step(&[]);
        }
        game
    }

    /// Players without a command stand still.
    fn step(&mut self, commands: &[Command]) {
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        self.now += tick;
        self.network.advance(tick);
        self.server.update(self.now);
        let commands = commands.iter().copied().chain(std::iter::repeat(look(0.0)));
        for (player, command) in self.players.iter_mut().zip(commands) {
            player.update(self.now, command).unwrap();
        }
    }

    fn pose(&self, name: &str) -> Pose {
        let world = self.server.world();
        world.pose(world.find(name).next().unwrap()).unwrap()
    }

    /// In degrees, seen from above.
    fn angle(&self, name: &str) -> f32 {
        self.pose(name).yaw().to_degrees()
    }

    /// Whether anyone is inside a shape, where the server has everything.
    fn is_anyone_inside(&self) -> bool {
        let world = self.server.world();
        // The world knows players as they were before its last step.
        let before = world.tick() - 1;
        let mut physics = (physics_classic::BACKEND.create)(&self.map);
        for id in world.ids() {
            if let Ok(body) = world.body(id) {
                physics.place_mover(body.mover, body.motion.at(before, world.paths()));
            }
        }
        world.players().iter().any(|player| {
            let body = player.state.bounds();
            let half = (body.max - body.min) / 2.0 - Vec3::splat(0.01);
            let hit = physics.sweep((body.min + body.max) / 2.0, Vec3::ZERO, half);
            hit.is_some_and(|hit| hit.normal == Vec3::ZERO)
        })
    }
}

/// Looks there, in degrees.
fn look(yaw: f32) -> Command {
    Command {
        yaw: yaw.to_radians(),
        ..Command::default()
    }
}

fn holding(yaw: f32) -> Command {
    Command {
        use_key: true,
        ..look(yaw)
    }
}

fn running(yaw: f32) -> Command {
    Command {
        forward: 127,
        ..look(yaw)
    }
}

fn far_away() -> Network {
    Network::with_faults(Duration::from_millis(100), 2)
}

const FLOOR: &str = "isotope-map 1
    box min -9 -9 -1 max 9 9 0 texture a\n";

/// A door ahead of the player, in a wall.
const DOOR: &str = "spawn at 0 0 0
    box min 1.5 -9 0 max 1.7 -0.6 3 texture a
    box min 1.5 0.6 0 max 1.7 9 3 texture a
    entity swinging_door name door wait 1
    box min 1.55 -0.6 0 max 1.65 0.6 3 texture a entity door";

#[test]
fn a_player_far_away_walks_through_a_swinging_door() {
    let mut game = Game::new(far_away(), &format!("{FLOOR}{DOOR}"), 1);
    for _ in 0..30 {
        game.step(&[]);
    }
    let mut largest_jump = 0.0f32;
    for tick in 0..180 {
        let before = game.players[0].eye(game.now).unwrap();
        // Uses it, and walks against it while it still opens.
        let command = match tick {
            0..5 => holding(0.0),
            5..60 => running(0.0),
            _ => look(0.0),
        };
        game.step(&[command]);
        let eye = game.players[0].eye(game.now).unwrap();
        largest_jump = largest_jump.max(eye.distance(before));
        assert!(!game.is_anyone_inside(), "{tick}");
    }
    let x = game.players[0].player().unwrap().position.x;
    assert!(x > 6.0, "still at {x}");
    // A tick at full speed is 0.135 m.
    assert!(largest_jump < 0.2, "the view jumped by {largest_jump} m");
    assert_eq!(game.angle("door"), 0.0);
    let seen = game.players[0].movers(game.now)[0];
    assert!(seen.yaw().abs() < 1e-3, "{seen:?}");
}

#[test]
fn a_door_that_someone_pushes_back_opens_again() {
    // Nowhere to go for who stands behind the door when it closes.
    let map = format!(
        "{FLOOR}spawn at 2.2 0 0
        box min 1 -9 0 max 1.5 9 3 texture a
        box min 2.8 -9 0 max 3 9 3 texture a
        entity relay name start target door
        entity trigger min \"2 -1 0\" max \"2.5 1 1\" target start
        entity swinging_door name door angle 90 hinge \"2.75 -0.7 0\" wait 1
        box min 1.55 -0.75 0 max 2.75 -0.65 3 texture a entity door"
    );
    let mut game = Game::new(far_away(), &map, 1);
    let mut tried = 0;
    let mut before = 0.0;
    for tick in 0..300 {
        game.step(&[]);
        let angle = game.angle("door");
        tried += u32::from(angle == 0.0 && before != 0.0);
        before = angle;
        assert!(!game.is_anyone_inside(), "{tick}");
    }
    assert_eq!(tried, 1, "it starts once, and can't open");
    assert!(before.abs() < 1e-3);
}

/// A lever to the left and a wheel with four spokes to the right, both upright on
/// walls, and what they open.
const CONTROLS: &str = "spawn at 0 0 0
    entity lever name lever axis \"1 0 0\" target hatch
    box min -0.05 1.2 1 max 0.05 1.3 1.6 texture a entity lever
    box min -1 1.35 0 max 1 1.5 3 texture a
    entity wheel name wheel axis \"0 1 0\" speed 180 target gate
    box min -0.5 -1.3 1.55 max 0.5 -1.2 1.65 texture a entity wheel
    box min -0.05 -1.3 1.1 max 0.05 -1.2 2.1 texture a entity wheel
    box min -1 -1.5 0 max 1 -1.35 3 texture a
    entity door name hatch move \"0 0 1\" speed 9 wait -1
    box min 5 5 0 max 6 6 1 texture a entity hatch
    entity door name gate move \"0 0 1\" speed 9 wait -1
    box min 5 -5 0 max 6 -4 1 texture a entity gate";

#[test]
fn a_lever_and_a_wheel_work_from_far_away() {
    let mut game = Game::new(far_away(), &format!("{FLOOR}{CONTROLS}"), 1);
    let is_open = |game: &Game, name: &str| game.pose(name).place().z > 0.9;
    // Each time where the lever is now, also when it lies down.
    for expected in [true, false, true] {
        for command in [holding(90.0), look(90.0)] {
            for _ in 0..50 {
                game.step(&[command]);
            }
        }
        assert_eq!(is_open(&game, "hatch"), expected);
    }
    let seen = game.players[0].movers(game.now)[0];
    let top = Vec3::new(0.0, 1.25, 1.6);
    assert!(seen.apply(top).distance(game.pose("lever").apply(top)) < 1e-3);

    // Looks a little beside the middle, where the spokes pass.
    let beside = |use_key| Command {
        pitch: 0.1,
        use_key,
        ..look(-98.0)
    };
    for _ in 0..60 {
        game.step(&[beside(true)]);
    }
    assert_eq!(game.players[0].usable(), Some(1));
    for _ in 0..60 {
        game.step(&[beside(false)]);
    }
    let turned = game.pose("wheel");
    assert!(turned.is_turned() && !is_open(&game, "gate"));
    for _ in 0..30 {
        game.step(&[beside(false)]);
    }
    assert_eq!(game.pose("wheel"), turned, "it stays without a hand on it");
    for _ in 0..120 {
        game.step(&[beside(true)]);
    }
    assert!(is_open(&game, "gate"));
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

/// A small room with doors, a rotor and crates at random places.
fn random_room(dice: &mut Dice) -> String {
    let mut map = String::from(
        "isotope-map 1
        box min -4 -4 -1 max 4 4 0 texture a
        box min -4 -4 3 max 4 4 4 texture a
        box min -5 -5 -1 max -4 5 4 texture a
        box min 4 -5 -1 max 5 5 4 texture a
        box min -4 -5 -1 max 4 -4 4 texture a
        box min -4 4 -1 max 4 5 4 texture a
        spawn at -3.4 -3.4 0
        spawn at 3.4 3.4 0
        spawn at -3.4 3.4 0
        spawn at 3.4 -3.4 0\n",
    );
    for i in 0..7 {
        let [x, y] = [(); 2].map(|()| dice.roll(40) as f32 / 10.0 - 2.5);
        let (x2, y2) = match i % 2 {
            0 => (x + 1.2, y + 0.1),
            _ => (x + 0.1, y + 1.2),
        };
        let (kind, bottom) = match i {
            0 => ("rotor speed 200", 0.0),
            // To ride on.
            1 => ("rotor speed 60", 0.3),
            6 => ("", 0.0),
            _ => ("swinging_door touch true wait 0.5", 0.0),
        };
        let owner = match kind {
            "" => String::new(),
            _ => {
                map += &format!("entity {kind} name m{i}\n");
                format!("entity m{i}")
            }
        };
        let (x2, y2, top) = match i {
            1 => (x + 1.5, y + 1.5, 0.4),
            _ => (x2, y2, 2.0),
        };
        map += &format!("box min {x} {y} {bottom} max {x2} {y2} {top} texture a {owner}\n");
    }
    map
}

#[test]
fn nothing_that_turns_leaves_a_player_inside() {
    const PLAYERS: usize = 4;
    let mut dice = Dice(77);
    let mut turned = 0;
    for room in 0..24 {
        let map = random_room(&mut dice);
        let mut game = Game::new(Network::default(), &map, PLAYERS);
        let mut commands = [Command::default(); PLAYERS];
        for tick in 0..10 * TICKS_PER_SECOND {
            if tick % 20 == 0 {
                for command in &mut commands {
                    *command = Command {
                        forward: 127,
                        jump: dice.roll(6) == 0,
                        duck: dice.roll(8) == 0,
                        use_key: dice.roll(3) == 0,
                        ..look(dice.roll(360) as f32)
                    };
                }
            }
            game.step(&commands);
            assert!(!game.is_anyone_inside(), "room {room}, tick {tick}\n{map}");
            turned += u32::from(game.pose("m3").is_turned());
        }
    }
    assert!(turned > 2000, "{turned}");
}
