// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Trains on paths as players far away see and ride them.

use game_client::session::Session;
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use glam::Vec3;
use isotope_game::{MODULES, local_server};
use net_memory::Network;
use physics_api::{Bounds, Command, Motion, Pose, Way};
use std::net::SocketAddr;
use std::time::Duration;

/// Bends to the left and to the right, and a hill, 140 m around. The floor of the wagon is
/// 0.5 m above the rails. It starts when someone stands on it.
const ROUND: &str = "isotope-map 1
    spawn at 18 0 0.5
    spawn at 20 -8 0
    box min -20 -30 -1 max 60 -6 0 texture a
    path rails at 0 0 0 at 40 0 0 radius 8 at 40 34 2 radius 8 at 22 34 2 radius 8
        at 22 17 0 radius 8 at 0 17 0 radius 8 closed
    box min 15 -2 0.3 max 21 2 0.5 texture a entity train
    entity train name train path rails speed 4 axles 4
    entity trigger min \"15 -2 0.5\" max \"21 2 2\" target train wait -1 delay 2";

struct Game {
    network: Network,
    server: Server,
    address: SocketAddr,
    map: String,
    now: Duration,
}

impl Game {
    fn new(network: Network, map: &str) -> Self {
        // Lines that go on, for reading.
        let map = map.replace("\n        at", " at");
        let parsed = map_text::parse(map.as_bytes()).unwrap();
        let types = modules::assemble(MODULES).unwrap().take().unwrap();
        let physics = physics_classic::BACKEND;
        let (server, address) =
            local_server(&network, physics, types, "test", (parsed, 1), 4).unwrap();
        Self {
            network,
            server,
            address,
            map,
            now: Duration::ZERO,
        }
    }

    fn session(&self) -> Session {
        let map = self.map.clone();
        let load_map = move |_: &str| Ok((map_text::parse(map.as_bytes()).unwrap(), 1));
        let transport = Box::new(self.network.endpoint());
        let physics = physics_classic::BACKEND;
        Session::new(transport, self.address, physics, Box::new(load_map)).unwrap()
    }

    fn step(&mut self, clients: &mut [(&mut Session, Command)]) {
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        self.now += tick;
        self.network.advance(tick);
        self.server.update(self.now);
        for (session, command) in clients {
            session.update(self.now, *command).unwrap();
        }
    }

    fn pose(&self, name: &str) -> Pose {
        let world = self.server.world();
        world.pose(world.find(name).next().unwrap()).unwrap()
    }

    fn motion(&self, name: &str) -> Motion {
        let world = self.server.world();
        world.body(world.find(name).next().unwrap()).unwrap().motion
    }

    /// Where the server has the first player, as a place on the train where the map puts it.
    fn on_train(&self) -> Vec3 {
        let world = self.server.world();
        // The world hears of the players before each step.
        let train = self.motion("train").at(world.tick() - 1, world.paths());
        train.undo(world.players()[0].state.position)
    }
}

fn far_away() -> Network {
    Network::with_faults(Duration::from_millis(100), 5)
}

const EYES: Vec3 = Vec3::new(0.0, 0.0, 1.6256);

/// Walks to a place on the wagon, given as where the map puts it, and stands there.
fn walk_to(wagon: Pose, from: Vec3, to: Vec3) -> Command {
    let way = wagon.apply(to) - wagon.apply(from);
    let far = way.truncate().length();
    Command {
        forward: if far > 0.1 {
            (far * 60.0).clamp(15.0, 90.0) as i8
        } else {
            0
        },
        yaw: way.y.atan2(way.x),
        ..Default::default()
    }
}

#[test]
fn a_rider_keeps_their_place_through_bends_and_over_a_hill() {
    let mut game = Game::new(far_away(), ROUND);
    let (mut rider, mut watcher) = (game.session(), game.session());
    let still = Command::default();
    let mut largest = [0.0f32; 6];
    let mut command = still;
    let mut before = None;
    let (mut rests, mut seen) = (None, None);
    let mut highest = 0.0f32;
    for tick in 0..90 * TICKS_PER_SECOND {
        game.step(&mut [(&mut rider, command), (&mut watcher, still)]);
        command.jump = false;
        // The direction below is always the one in the world.
        rider.take_turn(game.now);
        let (Some(eye), true) = (rider.eye(game.now), tick > 120) else {
            continue;
        };
        let wagon = rider.movers(game.now)[0];
        let own = wagon.undo(eye - EYES);
        let on_server = game.on_train();
        for place in [own, on_server] {
            let is_on_it = (15.0..21.0).contains(&place.x) && place.y.abs() < 2.0;
            assert!(is_on_it && place.z > 0.4, "{place} in tick {tick}");
        }
        highest = highest.max(own.z);
        let step = own.distance(before.replace(own).unwrap_or(own));
        largest[0] = largest[0].max(step);
        // Every 5 seconds: walk, stand, jump, stand.
        let (round, part) = (tick / 300, tick % 300);
        let side = if round % 2 == 0 { 1.0 } else { -1.0 };
        command = match part {
            0..90 => walk_to(wagon, own, Vec3::new(18.0 + side, side, 0.5)),
            _ => Command {
                jump: part == 180,
                ..still
            },
        };
        let other = watcher.figures(game.now).remove(0).position;
        let other = watcher.movers(game.now)[0].undo(other);
        if (130..180).contains(&part) || part > 250 {
            let rest = *rests.get_or_insert((own, on_server));
            let other_rest = *seen.get_or_insert(other);
            largest[1] = largest[1].max(own.distance(rest.0));
            largest[2] = largest[2].max(on_server.distance(rest.1));
            largest[3] = largest[3].max(other.distance(other_rest));
            largest[4] = largest[4].max(other.distance(on_server));
            largest[5] = largest[5].max(own.distance(on_server));
        } else {
            (rests, seen) = (None, None);
        }
    }
    let [step, own, server, other, apart, wrong] = largest;
    println!("{largest:?}");
    assert!(highest > 1.5, "{highest}");
    // Landing takes the last few centimetres at once, as on any floor.
    assert!(step < 0.16, "the view jumped by {step} m");
    // The box of a player stays upright while the floor below it tilts.
    for moved in [own, server, other] {
        assert!(moved < 0.04, "moved by {moved} m while standing");
    }
    assert!(apart < 0.02, "the other one sees them {apart} m away");
    assert!(wrong < 0.02, "expected them {wrong} m away");
}

/// The middle of something on the train, where the map puts that.
fn middle_on_train(game: &Game, name: &str) -> Vec3 {
    let world = game.server.world();
    let find = |name| world.find(name).next().unwrap();
    let Bounds { min, max } = world.bounds(find(name)).unwrap();
    world.pose(find("train")).unwrap().undo((min + max) / 2.0)
}

#[test]
fn what_stands_still_on_a_train_stays_there_for_a_whole_round() {
    let crates = "
        entity pushable name low
        box min 15.2 -1.8 0.5 max 16 -1 1.3 texture a entity low
        entity pushable name high
        box min 15.4 -1.6 1.3 max 15.8 -1.2 1.7 texture a entity high
        entity pushable name far
        box min 20.4 1.4 0.5 max 20.9 1.9 1 texture a entity far";
    let mut game = Game::new(far_away(), &format!("{ROUND}{crates}"));
    let mut rider = game.session();
    let still = Command::default();
    for _ in 0..90 {
        game.step(&mut [(&mut rider, still)]);
    }
    let places = |game: &Game| {
        let [low, high, far] = ["low", "high", "far"].map(|name| middle_on_train(game, name));
        [game.on_train(), low, high, far]
    };
    let before = places(&game);
    let mut way = 0.0;
    let mut last = game.pose("train");
    for tick in 0..45 * TICKS_PER_SECOND {
        game.step(&mut [(&mut rider, still)]);
        let now = game.pose("train");
        way += now.place().distance(last.place());
        last = now;
        // All of these stay upright while the floor below them tilts, so they lean against it.
        let is_level = (last.turn() * Vec3::Z).z > 0.999_999;
        let most = if is_level { 0.015 } else { 0.15 };
        for (now, before) in places(&game).into_iter().zip(before) {
            let away = now.distance(before);
            assert!(away < most, "{now} instead of {before} in tick {tick}");
        }
    }
    assert!(way > 140.0, "{way}");

    // Who comes later sees it in the same place.
    let mut late = game.session();
    for _ in 0..90 {
        game.step(&mut [(&mut rider, still), (&mut late, still)]);
    }
    let [a, b] = [&rider, &late].map(|session| session.movers(game.now)[0]);
    assert!(a.is_turned() && a.place().distance(b.place()) < 0.01);
    assert!(a.turn().angle_between(b.turn()) < 0.001);
}

#[test]
fn a_game_saved_in_a_bend_goes_on_there() {
    let mut game = Game::new(Network::default(), ROUND);
    let mut rider = game.session();
    let still = Command::default();
    while (game.pose("train").yaw() - 0.8).abs() > 0.05 {
        game.step(&mut [(&mut rider, still)]);
    }
    let saved = game.server.save().unwrap();
    let mut loaded = Game::new(Network::default(), ROUND);
    loaded.server.restore(&saved).unwrap();
    let pose = game.pose("train");
    assert_eq!(loaded.pose("train"), pose);
    let first = game.on_train();
    let mut again = loaded.session();
    for tick in 0..600 {
        loaded.step(&mut [(&mut again, still)]);
        game.step(&mut [(&mut rider, still)]);
        if tick > 60 {
            let now = loaded.on_train();
            assert!(now.distance(first) < 0.05, "{now} instead of {first}");
            let seen = again.movers(loaded.now)[0].place();
            let there = loaded.pose("train").place();
            assert!(seen.distance(there) < 0.2, "{seen} instead of {there}");
        }
    }
    // It went on along its path, and nobody has to start it again.
    assert!(loaded.pose("train").place().distance(pose.place()) > 20.0);
}

#[test]
fn a_jump_takes_the_speed_of_a_train_that_just_got_another_way() {
    // It is told to stay, and then to go on while it brakes.
    let map = "isotope-map 1
        spawn at 5 0 0.2
        path rails at 0 0 0 at 300 0 0
        box min 3 -2 0 max 7 2 0.2 texture a entity train
        entity train name train path rails speed 12 gain 6
        entity trigger min \"3 -2 0\" max \"7 2 1\" target \"train stay go\" wait -1
        entity relay name stay delay 4 target train
        entity relay name go delay 4.75 target train";
    let follow = |game: &Game| match game.motion("train").way() {
        Way::Follow(follow) => Some(follow),
        _ => None,
    };
    // Returns how much faster than the train the player is who jumps in this step, and the
    // step in which the train got another way.
    let play = |jump: Option<u32>| {
        let mut game = Game::new(Network::default(), map);
        let mut rider = game.session();
        for step in 0..600 {
            let command = Command {
                jump: jump.is_some_and(|jump| step >= jump),
                ..Default::default()
            };
            game.step(&mut [(&mut rider, command)]);
            let world = game.server.world();
            let (Some(follow), Some(player)) = (follow(&game), world.players().first()) else {
                continue;
            };
            let tick = world.tick();
            if jump.is_none() && follow.enter > 0.0 {
                return (follow.enter * TICKS_PER_SECOND as f32, step);
            }
            if jump.is_some_and(|jump| step > jump) && !player.state.on_ground {
                let train = follow.speed_at(tick - 1 - follow.start) * TICKS_PER_SECOND as f32;
                return (player.state.velocity.x - train, step);
            }
        }
        panic!("it never happened")
    };
    let (speed, change) = play(None);
    assert!((7.0..11.0).contains(&speed), "{speed}");
    for jump in change - 6..change + 6 {
        let (faster, step) = play(Some(jump));
        assert!(faster.abs() < 0.3, "{faster} m/s in step {step}, {change}");
    }
}
