// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Players push, pull, carry and throw things, on a real server and with a bad
//! network.

use game_client::session::Session;
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use glam::{Vec3, vec3};
use isotope_game::local_server;
use net_memory::Network;
use physics_api::{Command, Motion};
use std::f32::consts::{FRAC_PI_2, PI};
use std::time::Duration;

const STILL: Command = Command {
    forward: 0,
    side: 0,
    yaw: 0.0,
    pitch: 0.0,
    jump: false,
    duck: false,
    use_key: false,
    fire: false,
};
const DELAY: Duration = Duration::from_millis(100);

struct Game {
    network: Network,
    server: Server,
    players: Vec<Session>,
    now: Duration,
}

impl Game {
    /// In a yard of 20 by 20 metres.
    fn new(network: Network, players: usize, map: &str) -> Self {
        let map = format!(
            "isotope-map 1
            box min -10 -10 -1 max 10 10 0 texture a
            box min -11 -10 0 max -10 10 9 texture a
            box min 10 -10 0 max 11 10 9 texture a
            box min -10 -11 0 max 10 -10 9 texture a
            box min -10 10 0 max 10 11 9 texture a
            {map}"
        );
        let parsed = move || map_text::parse(map.as_bytes()).unwrap();
        let physics = physics_classic::BACKEND;
        let modules: [&dyn modules::Module; 2] =
            [&mechanisms::MechanismsModule, &pushables::PushablesModule];
        let types = modules::assemble(&modules).unwrap().take().unwrap();
        let (server, address) =
            local_server(&network, physics, types, "test", (parsed(), 1), players).unwrap();
        let mut game = Self {
            network,
            server,
            players: Vec::new(),
            now: Duration::ZERO,
        };
        for _ in 0..players {
            let parsed = parsed.clone();
            let load_map = move |_: &str| Ok((parsed(), 1));
            let transport = Box::new(game.network.endpoint());
            let session = Session::new(transport, address, physics, Box::new(load_map));
            game.players.push(session.unwrap());
            game.run(1.0, |_, _| STILL);
        }
        game
    }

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

    fn run(&mut self, seconds: f32, mut command: impl FnMut(usize, Vec3) -> Command) {
        for _ in 0..(seconds * TICKS_PER_SECOND as f32).round() as u32 {
            self.step(&mut command);
        }
    }

    fn at(&self, player: usize) -> Vec3 {
        self.players[player].player().unwrap().position
    }

    /// How far something is from where the map puts it, for the server.
    fn moved(&self, name: &str) -> Vec3 {
        self.motion(name).at(self.server.world().tick())
    }

    fn motion(&self, name: &str) -> Motion {
        let world = self.server.world();
        let entity = world.find(name).next().unwrap();
        world.body(entity).unwrap().motion
    }

    fn is_carried(&self, name: &str) -> bool {
        let world = self.server.world();
        let entity = world.find(name).next().unwrap();
        world.body(entity).unwrap().carried_by.is_some()
    }
}

fn walk(yaw: f32) -> Command {
    Command {
        forward: 127,
        yaw,
        ..STILL
    }
}

#[test]
fn a_box_is_pushed_onto_a_lift_and_leads_to_a_ledge() {
    // The ledge is 1.8 metres above the lift when that is up. Nobody jumps that high
    // without the box.
    let map = "spawn at -4 0 0 facing 0
        entity pushable name crate
        box min -2 -0.6 0 max -0.8 0.6 1 texture a entity crate
        entity lift name lift move \"0 0 2\" wait -1
        box min 2 -1.5 -0.99 max 5 1.5 0.01 texture a entity lift
        entity trigger min \"2 -1.5 0.5\" max \"3 1.5 2\" target lift delay 2
        box min 5.05 -3 0 max 10 3 3.81 texture a";
    for network in [Network::default(), Network::with_faults(DELAY, 10)] {
        let mut game = Game::new(network, 1, map);
        // Until the box is at the ledge, and the player on the lift behind it.
        game.run(5.0, |_, _| walk(0.0));
        let crate_at = game.moved("crate");
        assert!((5.0..5.86).contains(&crate_at.x), "{crate_at}");
        assert!(crate_at.y.abs() < 0.01, "{crate_at}");
        game.run(4.0, |_, _| STILL);
        let crate_at = game.moved("crate");
        assert!((crate_at.z - 2.01).abs() < 0.01, "{crate_at}");
        assert!((game.at(0).z - 2.01).abs() < 0.02, "{}", game.at(0));
        let seen = game.players[0].movers(game.now)[0];
        assert!(seen.distance(crate_at) < 0.01, "{seen} {crate_at}");
        // Onto the box, and from there onto the ledge.
        let mut ticks = 0;
        game.run(3.0, |_, at| {
            ticks += 1;
            Command {
                forward: if at.x < 6.5 { 127 } else { 0 },
                jump: ticks % 60 < 30,
                ..STILL
            }
        });
        let at = game.at(0);
        assert!(at.x > 5.5 && at.z > 3.8, "{at}");
    }
}

#[test]
fn a_stack_comes_to_rest_without_shaking() {
    let map = "spawn at -8 0 0
        entity pushable name a
        box min 0 0 0.5 max 1 1 1.5 texture a entity a
        entity pushable name b
        box min 0.2 0.1 2 max 1.2 1.1 3 texture a entity b
        entity pushable name c
        box min 0.1 0.2 4.5 max 0.9 1 5.3 texture a entity c";
    let mut game = Game::new(Network::default(), 1, map);
    game.run(2.0, |_, _| STILL);
    let names = ["a", "b", "c"];
    let rest = names.map(|name| game.motion(name));
    for (motion, fall) in rest.iter().zip([0.5, 1.0, 2.5]) {
        assert_eq!(motion.path(), None);
        assert!((motion.end().z + fall).abs() < 0.01, "{motion:?}");
    }
    for _ in 0..120 {
        game.step(|_, _| STILL);
        assert_eq!(names.map(|name| game.motion(name)), rest);
    }
}

#[test]
fn a_lift_takes_a_stack_up_and_down_and_stops_for_it() {
    let map = "spawn at -8 0 0
        spawn at 0.5 0.5 3
        entity lift name lift move \"0 0 2\" wait 0.5
        box min -1 -1 -0.99 max 2 2 0.01 texture a entity lift
        entity pushable name a
        box min 0 0 0.1 max 1 1 1.1 texture a entity a
        entity pushable name b
        box min 0 0 1.2 max 1 1 2.2 texture a entity b
        entity relay name go target lift
        entity trigger min \"-9 -1 0\" max \"-7 1 2\" target lift delay 2";
    let mut game = Game::new(Network::default(), 2, map);
    let (mut highest, mut apart) = (0.0f32, 0.0f32);
    game.run(0.3, |_, _| STILL);
    for _ in 0..420 {
        game.step(|_, _| STILL);
        let lift = game.moved("lift").z;
        let (a, b) = (game.moved("a").z, game.moved("b").z);
        highest = highest.max(a);
        apart = apart.max((a + 0.09 - lift).abs()).max((b - a + 0.1).abs());
        let feet = game.at(1).z;
        apart = apart.max((feet - 2.2 - b).abs());
    }
    assert!(highest > 1.9, "{highest}");
    assert!(apart < 0.08, "{apart}");
}

#[test]
fn two_players_who_push_see_the_box_in_the_same_place() {
    let map = "spawn at -4 -0.5 0
        spawn at -4 0.5 0
        entity pushable name crate
        box min -2 -1 0 max 0 1 1.2 texture a entity crate";
    let mut game = Game::new(Network::with_faults(DELAY, 10), 2, map);
    let mut apart = 0.0f32;
    for _ in 0..150 {
        game.step(|_, _| walk(0.0));
        let [a, b] = [0, 1].map(|i| game.players[i].movers(game.now)[0]);
        apart = apart.max(a.distance(b));
    }
    let pushed = game.moved("crate");
    assert!(pushed.x > 4.0 && pushed.y.abs() < 0.01, "{pushed}");
    // Two are faster than one, so 100 ms of delay are about half a metre.
    assert!(apart < 0.6, "{apart}");
    game.run(1.0, |_, _| STILL);
    let rest = game.moved("crate");
    for player in &game.players {
        assert!(player.movers(game.now)[0].distance(rest) < 0.001);
    }
}

#[test]
fn the_use_key_pulls_a_box_until_it_is_released() {
    let map = "spawn at -3 0 0
        entity pushable name crate
        box min -2 -0.6 0 max -0.8 0.6 1.2 texture a entity crate";
    let mut game = Game::new(Network::default(), 1, map);
    let pull = Command {
        forward: -40,
        pitch: -0.4,
        use_key: true,
        ..STILL
    };
    game.run(1.5, |_, _| pull);
    let pulled = game.moved("crate");
    assert!(pulled.x < -1.5, "{pulled}");
    let back = Command {
        use_key: false,
        ..pull
    };
    game.run(1.0, |_, _| back);
    let left = game.moved("crate");
    assert!((left.x - pulled.x).abs() < 0.3, "{left}");
}

#[test]
fn small_things_are_carried_dropped_and_thrown() {
    let map = "spawn at -3 0 0
        entity pushable name can carry true
        box min -2 -0.2 0 max -1.6 0.2 0.4 texture a entity can";
    for network in [Network::default(), Network::with_faults(DELAY, 10)] {
        let mut game = Game::new(network, 1, map);
        let start = vec3(-1.8, 0.0, 0.2);
        let look = Command {
            pitch: -0.7,
            ..STILL
        };
        let press = Command {
            use_key: true,
            ..look
        };
        game.run(0.4, |_, _| look);
        game.run(0.4, |_, _| press);
        assert!(game.is_carried("can"));
        // Turns with the player at once, and does not hold them up.
        game.run(0.3, |_, _| walk(FRAC_PI_2));
        let turned = game.players[0].movers(game.now)[0] + start;
        let off = turned - game.at(0);
        assert!(off.x.abs() < 0.05 && off.y > 0.5, "{off}");
        assert!(game.at(0).y > 1.0, "{}", game.at(0));
        // Set down.
        game.run(0.3, |_, _| Command {
            yaw: FRAC_PI_2,
            ..look
        });
        game.run(0.3, |_, _| Command {
            yaw: FRAC_PI_2,
            ..press
        });
        game.run(1.0, |_, _| Command {
            yaw: FRAC_PI_2,
            ..look
        });
        assert!(!game.is_carried("can"));
        let set_down = game.moved("can");
        assert!(set_down.z.abs() < 0.01, "{set_down}");
        let distance = (set_down + start - game.at(0)).length();
        assert!(distance < 1.5, "{distance}");
        // Taken again, and thrown over there.
        game.run(0.4, |_, _| Command {
            yaw: FRAC_PI_2,
            ..press
        });
        assert!(game.is_carried("can"));
        game.run(0.3, |_, _| Command {
            yaw: -FRAC_PI_2,
            ..STILL
        });
        game.run(1.5, |_, _| Command {
            yaw: -FRAC_PI_2,
            pitch: 0.4,
            fire: true,
            ..STILL
        });
        let thrown = game.moved("can");
        assert!(thrown.y < set_down.y - 4.0, "{thrown} {set_down}");
        assert!(thrown.z.abs() < 0.01, "{thrown}");
        let seen = game.players[0].movers(game.now)[0];
        assert!(seen.distance(thrown) < 0.01, "{seen} {thrown}");
    }
}

#[test]
fn a_door_stops_at_a_box_and_a_light_box_floats() {
    let map = "spawn at -8 0 0
        entity door name door move \"0 0 -3\" wait -1
        entity trigger min \"-9 -1 0\" max \"-7 1 2\" target door
        box min 0 0 3 max 2 2 6 texture a entity door
        entity pushable name jam
        box min 0.5 0.5 0 max 1.5 1.5 1 texture a entity jam
        water min 3 -9 0 max 9 -3 3 texture a
        entity pushable name wood
        box min 4 -8 0 max 5 -7 1 texture a entity wood
        entity pushable name iron floats false
        box min 7 -8 2 max 8 -7 3 texture a entity iron";
    let mut game = Game::new(Network::default(), 1, map);
    let mut lowest = 0.0f32;
    for _ in 0..300 {
        game.step(|_, _| STILL);
        lowest = lowest.min(game.moved("door").z);
        assert!(game.moved("jam").length() < 0.01);
    }
    // It goes up again, as with a player below it.
    assert!((-2.05..-1.9).contains(&lowest), "{lowest}");
    assert!((game.moved("wood").z - 2.5).abs() < 0.05);
    assert!((game.moved("iron").z + 2.0).abs() < 0.05);
}

/// The same numbers every time.
struct Dice(u32);

impl Dice {
    fn between(&mut self, min: f32, max: f32) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        min + (max - min) * (self.0 as f32 / u32::MAX as f32)
    }
}

#[test]
fn nothing_is_pushed_through_a_wall_in_random_rooms() {
    let mut dice = Dice(42);
    let mut moved = 0.0;
    for room in 0..12 {
        let mut map = String::from("spawn at -9 -9 0\nspawn at 9 9 0\nspawn at -9 9 0\n");
        for i in 0..14 {
            let [x, y] = [(); 2].map(|()| dice.between(-7.5, 6.0));
            let (size, height) = (dice.between(0.4, 1.6), dice.between(0.3, 1.5));
            let z = dice.between(0.0, 3.0);
            let shape = format!(
                "min {x} {y} {z} max {} {} {}",
                x + size,
                y + size,
                z + height
            );
            match i % 7 {
                0 => map += &format!("box {shape} texture a turn 20\n"),
                1 => map += &format!("wedge {shape} texture a rises +x\n"),
                2 => {
                    let way = dice.between(-3.0, 3.0);
                    map += &format!(
                        "entity train name t{i} first t{i}a speed 2 runs true
                        entity stop name t{i}a move \"{way} 0 0\" next t{i}b
                        entity stop name t{i}b move \"0 {way} 1\" next t{i}a
                        box {shape} texture a entity t{i}\n"
                    );
                }
                _ => {
                    let carry = size < 0.8 && height < 0.8;
                    map += &format!(
                        "entity pushable name p{i} carry {carry}\nbox {shape} texture a entity p{i}\n"
                    );
                }
            }
        }
        let mut game = Game::new(Network::default(), 3, &map);
        let mut commands = [STILL; 3];
        for tick in 0..900 {
            if tick % 25 == 0 {
                for command in &mut commands {
                    *command = Command {
                        forward: 127,
                        yaw: dice.between(-PI, PI),
                        pitch: dice.between(-0.8, 0.5),
                        jump: dice.between(0.0, 1.0) < 0.3,
                        use_key: dice.between(0.0, 1.0) < 0.5,
                        fire: dice.between(0.0, 1.0) < 0.2,
                        ..STILL
                    };
                }
            }
            game.step(|player, _| commands[player]);
            let world = game.server.world();
            for id in world.ids() {
                let Ok(body) = world.body(id) else { continue };
                if !body.loose || !body.is_there {
                    continue;
                }
                let place = body.motion.at(world.tick());
                let (min, max) = (body.bounds.min + place, body.bounds.max + place);
                let inside = min.cmpgt(vec3(-10.0, -10.0, -0.01)).all()
                    && max.cmplt(vec3(10.0, 10.0, 30.0)).all();
                assert!(inside, "room {room}, tick {tick}: {min} {max}");
                moved += place.length();
            }
            for player in 0..3 {
                let at = game.at(player);
                let inside = at.abs().max_element() < 30.0
                    && at.truncate().abs().max_element() < 9.6
                    && at.z > -0.01;
                assert!(inside, "room {room}, tick {tick}: player at {at}");
            }
        }
    }
    assert!(moved > 1000.0);
}

#[test]
fn what_many_players_carry_does_not_hide_that_a_door_opens() {
    use std::fmt::Write;
    let count = game_shared::protocol::MAX_MOTIONS;
    let mut map = String::from(
        "entity door name odd move \"0 0 3\" wait -1
        box min 6 -1 0 max 6.2 1 3 texture a entity odd
        entity trigger min \"-5 -9 0\" max \"-3 9 2\" target odd delay 12
        entity door name even move \"0 0 3\" wait -1
        box min 7 -1 0 max 7.2 1 3 texture a entity even
        entity trigger min \"-5 -9 0\" max \"-3 9 2\" target even delay 12.0167\n",
    );
    for i in 0..count {
        let y = i as f32 * 2.2 - 8.0;
        let (low, high) = (y - 0.2, y + 0.2);
        writeln!(map, "spawn at -4 {y} 0 facing 0").unwrap();
        writeln!(map, "entity pushable name can{i} carry true").unwrap();
        writeln!(
            map,
            "box min -3 {low} 0 max -2.6 {high} 0.8 texture a entity can{i}"
        )
        .unwrap();
    }
    let mut game = Game::new(Network::default(), count, &map);
    game.run(0.5, |_, _| Command {
        use_key: true,
        ..STILL
    });
    assert!((0..count).all(|i| game.is_carried(&format!("can{i}"))));
    // All of them turn around all the time.
    let mut yaw = 0.0;
    game.run(8.0, |_, _| {
        yaw = (yaw + 0.01) % PI;
        Command { yaw, ..STILL }
    });
    // One of them began to open between two snapshots.
    for (mover, name) in ["odd", "even"].into_iter().enumerate() {
        let door = game.moved(name);
        assert!(door.z > 2.9, "{door}");
        for player in &game.players {
            let seen = player.movers(game.now)[mover];
            assert!(seen.distance(door) < 0.01, "{seen} {door}");
        }
    }
}

#[test]
fn no_throw_is_faster_than_allowed() {
    let map = "spawn at -4 0 0 facing 0
        entity pushable name can carry true throw 1e300
        box min -3 -0.2 0 max -2.6 0.2 0.8 texture a entity can";
    let mut game = Game::new(Network::default(), 1, map);
    game.run(0.2, |_, _| Command {
        use_key: true,
        ..STILL
    });
    assert!(game.is_carried("can"));
    game.run(3.0, |_, _| Command {
        fire: true,
        ..STILL
    });
    // It flies against the wall.
    let thrown = game.moved("can");
    assert!((12.0..12.61).contains(&thrown.x), "{thrown}");
}

#[test]
fn nobody_pulls_what_they_stand_on() {
    let map = "spawn at -8 0 1 facing 0
        entity pushable name crate
        box min -9.5 -1.5 0 max -6.5 1.5 1 texture a entity crate";
    let mut game = Game::new(Network::default(), 1, map);
    for forward in [0, 60] {
        game.run(0.3, |_, _| Command {
            use_key: true,
            pitch: -1.5,
            forward,
            ..STILL
        });
    }
    assert!(game.at(0).x > -7.9, "{}", game.at(0));
    assert_eq!(game.moved("crate").x, 0.0);
}
