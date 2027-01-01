// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Trains of several wagons, as players far away see them, ride them and get in their way.

use game_client::session::Session;
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use glam::Vec3;
use isotope_game::{MODULES, local_server};
use net_memory::Network;
use paths::Paths;
use physics_api::{BadStart, Command, Faces, Follow, Physics, Pose, Way};
use std::net::SocketAddr;
use std::time::Duration;

/// Bends to both sides, one with a radius of 5 m, and a hill. About 200 m around.
const ROUND: &str = "path rails at 0 0 0 radius 8 at 80 0 0 radius 8 at 80 24 2 radius 5 \
    at 40 24 2 radius 5 at 40 40 0 radius 8 at 0 40 0 radius 8 closed";
const STILL: Command = Command {
    forward: 0,
    side: 0,
    yaw: 0.0,
    pitch: 0.0,
    jump: false,
    duck: false,
    use_key: false,
};
const EYES: Vec3 = Vec3::new(0.0, 0.0, 1.6256);

/// The middle of the floor of a wagon, where the map puts it.
fn middle(i: usize) -> Vec3 {
    Vec3::new(70.0 - 5.5 * i as f32, 0.0, 0.5)
}

/// Wagons of 5 m, half a metre apart, each with a wall at both sides. The first one leads.
fn train(wagons: usize, rest: &str) -> String {
    let mut map = String::new();
    for i in 0..wagons {
        let Vec3 { x, .. } = middle(i);
        map += &match i {
            0 => format!("entity train name w0 path rails axles 3 {rest}\n"),
            _ => format!("entity follower name w{i} leader w{}\n", i - 1),
        };
        for shape in ["-1.5 0.3 1.5 0.5", "-1.5 0.5 -1.4 1.5", "1.4 0.5 1.5 1.5"] {
            let [y, z, to_y, to_z] = shape.split(' ').collect::<Vec<_>>()[..] else {
                panic!("four numbers")
            };
            let (from, to) = (x - 2.5, x + 2.5);
            map +=
                &format!("box min {from} {y} {z} max {to} {to_y} {to_z} texture a entity w{i}\n");
        }
    }
    map
}

struct Game {
    network: Network,
    server: Server,
    address: SocketAddr,
    map: String,
    now: Duration,
    /// To look whether anyone is inside of something.
    physics: Box<dyn Physics>,
}

impl Game {
    fn new(network: Network, map: &str) -> Self {
        let map = format!("isotope-map 1\n{map}");
        let parsed = map_text::parse(map.as_bytes()).unwrap();
        let types = modules::assemble(MODULES).unwrap().take().unwrap();
        let backend = physics_classic::BACKEND;
        let physics = (backend.create)(&parsed);
        let (server, address) =
            local_server(&network, backend, types, "test", (parsed, 1), 4).unwrap();
        Self {
            network,
            server,
            address,
            map,
            now: Duration::ZERO,
            physics,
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
            // The directions below are always those in the world.
            session.take_turn(self.now);
        }
    }

    /// Where the players of the same moment as `player` saw the wagon.
    fn pose(&self, i: usize) -> Pose {
        let world = self.server.world();
        let id = world.find(&format!("w{i}")).next().unwrap();
        let motion = world.body(id).unwrap().motion;
        motion.at(world.tick() - 1, world.paths())
    }

    fn distance(&self, i: usize) -> f64 {
        let world = self.server.world();
        let id = world.find(&format!("w{i}")).next().unwrap();
        match world.body(id).unwrap().motion.way() {
            Way::Follow(follow) => follow.distance(world.tick().saturating_sub(follow.start)),
            way => panic!("wagon {i} follows no path: {way:?}"),
        }
    }

    fn player(&self, i: usize) -> Vec3 {
        self.server.world().players()[i].state.position
    }

    /// That no player is inside of a wagon or a wall.
    fn check_players(&mut self, wagons: usize) {
        for i in 0..wagons {
            self.physics.place_mover(i, self.pose(i));
        }
        for player in self.server.world().players() {
            let place = player.state.position;
            let start = self.physics.check_start(place);
            let inside = start == Err(BadStart::Blocked);
            assert!(
                !inside,
                "{place} is inside in tick {}",
                self.server.world().tick()
            );
        }
    }
}

fn far_away() -> Network {
    Network::with_faults(Duration::from_millis(100), 5)
}

/// Walks straight to another place.
fn walk(from: Vec3, to: Vec3) -> Command {
    let way = to - from;
    Command {
        forward: 90,
        yaw: way.y.atan2(way.x),
        ..STILL
    }
}

/// How far along the path a wagon is, found out from nothing but its pose.
fn along(paths: &Paths, i: usize, pose: Pose) -> f64 {
    let (path, rails) = (paths.get(0).unwrap(), middle(i).with_z(0.3));
    let follow = Follow {
        path: 0,
        home: path.nearest(rails),
        from: 0.0,
        to: 0.0,
        start: 0,
        enter: 0.0,
        speed: 0.1,
        gain: 0.1,
        axles: 3.0,
        faces: Faces::Everywhere,
    };
    let place = pose.apply(rails);
    let away = |distance| follow.at(distance, paths).apply(rails).distance(place);
    let near = path.nearest(place);
    let (first, last) = path.room(3.0).unwrap_or((f64::MIN, f64::MAX));
    let (mut from, mut to) = ((near - 0.2).max(first), (near + 0.2).min(last));
    while to - from > 1e-6 {
        let third = (to - from) / 3.0;
        match away(from + third) < away(to - third) {
            true => to -= third,
            false => from += third,
        }
    }
    // The view glides to where it is after news that came late, and not along the path.
    assert!(
        away(from) < 0.05,
        "wagon {i} is {} m beside its path",
        away(from)
    );
    from
}

#[test]
fn ten_wagons_stay_together_for_a_player_far_away() {
    for speed in ["speed 8", "speed 8 back"] {
        // Backwards, it begins with a stop where it turns around.
        let (ends, path) = match speed.ends_with("back") {
            true => (" ends return", ROUND.trim_end_matches(" closed")),
            false => ("", ROUND),
        };
        let speed = speed.trim_end_matches(" back");
        let map = format!(
            "spawn at 70 -9 0\nbox min -20 -20 -1 max 99 -5 0 texture a\n{path}\n\
             entity stop path rails at \"60 24 2\" wait 1\n{}",
            train(11, &format!("{speed} gain 3 runs true{ends}"))
        );
        let mut game = Game::new(far_away(), &map);
        let mut watcher = game.session();
        let paths = game.server.world().paths().clone();
        let round = paths.get(0).unwrap().length();
        let is_closed = paths.get(0).unwrap().is_closed();
        let (mut worst, mut goes_back, mut way) = ([0.0f64; 2], 0, 0.0);
        game.step(&mut [(&mut watcher, STILL)]);
        let mut last = game.distance(0);
        for tick in 0..50 * TICKS_PER_SECOND {
            game.step(&mut [(&mut watcher, STILL)]);
            let here = game.distance(0);
            way += (here - last).abs();
            goes_back += u32::from(here < last);
            last = here;
            for i in 1..11 {
                let wrong = here - game.distance(i) - 5.5 * i as f64;
                worst[0] = worst[0].max(wrong.abs());
            }
            if tick < 60 {
                continue;
            }
            let poses = watcher.movers(game.now);
            let front = along(&paths, 0, poses[0]);
            for (i, pose) in poses.iter().enumerate().skip(1) {
                let mut behind = front - along(&paths, i, *pose) - 5.5 * i as f64;
                if is_closed {
                    behind -= round * (behind / round).round();
                }
                worst[1] = worst[1].max(behind.abs());
            }
        }
        println!("{speed}{ends}: {worst:?} m wrong, {way} m, {goes_back} ticks back");
        assert!(way > 200.0 && (goes_back > 600) == !is_closed);
        assert!(worst.iter().all(|wrong| *wrong < 1e-3), "{worst:?}");
    }
}

#[test]
fn players_walk_through_the_whole_train_in_bends() {
    const WAGONS: usize = 10;
    let Vec3 { x, .. } = middle(WAGONS - 1);
    let Vec3 { x: stands, .. } = middle(5);
    let map = format!(
        "spawn at {x} 0 0.5\nspawn at {} 0.8 0.5\n{ROUND}\n{}
        entity relay name go\nentity trigger min \"{} -1 0.5\" max \"{} 1 2\" target w0 delay 1",
        stands + 1.0,
        train(WAGONS, "speed 6"),
        x - 1.0,
        x + 1.0
    );
    let mut game = Game::new(far_away(), &map);
    let (mut walker, mut other) = (game.session(), game.session());
    let (mut target, mut way, mut ends) = (WAGONS - 1, 1, 0);
    let mut command = STILL;
    let mut rest = None;
    for tick in 0..90 * TICKS_PER_SECOND {
        game.step(&mut [(&mut walker, command), (&mut other, STILL)]);
        if tick < 180 {
            continue;
        }
        game.check_players(WAGONS);
        // Whoever stands in one wagon stays in it.
        let place = game.pose(5).undo(game.player(1));
        let rest = *rest.get_or_insert(place);
        // The box around them stays upright while the floor tilts.
        assert!(place.distance(rest) < 0.15, "{place} instead of {rest}");
        for wagon in [game.player(0), walker.eye(game.now).unwrap() - EYES] {
            let near = (0..WAGONS).map(|i| game.pose(i).undo(wagon) - middle(i));
            let near = near
                .min_by(|a, b| a.length().total_cmp(&b.length()))
                .unwrap();
            let is_on_it = near.x.abs() < 4.2 && near.y.abs() < 1.5 && near.z > -0.15;
            assert!(is_on_it, "{near} from the middle of a wagon in tick {tick}");
        }
        let poses = walker.movers(game.now);
        let here = walker.eye(game.now).unwrap() - EYES;
        let there = poses[target].apply(middle(target));
        if here.truncate().distance(there.truncate()) < 0.5 {
            if target == 0 || target == WAGONS - 1 {
                (way, ends) = (-way, ends + 1);
            }
            target = target.saturating_add_signed(way);
        }
        command = walk(here, poses[target].apply(middle(target)));
    }
    println!("{ends} times through the train");
    assert!(ends >= 4, "{ends}");
}

/// Each wagon has an arm of its own, and only that of `blocked` gets to the player, who
/// stands before a wall.
#[test]
fn any_wagon_that_is_blocked_stops_all_and_they_go_on_together() {
    const WAGONS: usize = 5;
    for blocked in 0..WAGONS {
        let x = middle(blocked).x + 10.0;
        let arm = middle(blocked).x;
        let map = format!(
            "spawn at {x} 5 0\nspawn at {} 0 0.5
            box min -20 3 -1 max 120 12 0 texture a
            box min {} 3 0 max {} 7 3 texture a
            path rails at 0 0 0 at 110 0 0\n{}
            box min {arm} 1.5 0.5 max {} 6 1.5 texture a entity w{blocked}
            entity relay name go delay 2 target w0
            entity trigger min \"{} 4 0\" max \"{} 6 2\" target go wait -1",
            middle(2).x,
            x + 1.0,
            x + 2.0,
            train(WAGONS, "speed 4 gain 2"),
            arm + 0.5,
            x - 1.0,
            x + 1.0,
        );
        let mut game = Game::new(far_away(), &map);
        let (mut player, mut rider) = (game.session(), game.session());
        let start = game.distance_at_rest();
        for _ in 0..2 {
            for _ in 0..60 {
                game.step(&mut [(&mut player, STILL), (&mut rider, STILL)]);
            }
        }
        let on_train = |game: &Game| game.pose(2).undo(game.player(1));
        let rest = on_train(&game);
        let (mut stops, mut least) = (0, f64::MAX);
        let mut last = start;
        let mut command = STILL;
        for tick in 0..16 * TICKS_PER_SECOND {
            game.step(&mut [(&mut player, command), (&mut rider, STILL)]);
            game.check_players(WAGONS);
            let here = game.distance(0);
            for i in 1..WAGONS {
                let wrong = here - game.distance(i) - 5.5 * i as f64;
                assert!(wrong.abs() < 1e-6, "{i} by {wrong} in tick {tick}");
            }
            let moved = on_train(&game).distance(rest);
            assert!(moved < 0.01, "the rider moved by {moved} m in tick {tick}");
            stops += u32::from(here == last && here > start);
            if here == last && here > start {
                least = least.min(here);
            }
            last = here;
            // To the free side of the wall, after standing there for a while.
            if tick == 10 * TICKS_PER_SECOND {
                assert!(stops > 200, "nobody stops wagon {blocked}");
                command = Command {
                    forward: 100,
                    yaw: std::f32::consts::FRAC_PI_2,
                    ..STILL
                };
            }
        }
        // The player has half a metre of room at first, and is 0.8 m wide.
        assert!((8.0..10.5).contains(&(least - start)), "{}", least - start);
        assert!(last > least + 8.0, "it stays at {last}");
        // All see it at the same place.
        let poses = rider.movers(game.now);
        for (i, pose) in poses.iter().enumerate() {
            let there = game.pose(i).place();
            assert!(pose.place().distance(there) < 1.0, "{i}");
            let gap = poses[0].place().x - pose.place().x;
            assert!(gap.abs() < 1e-3, "{gap}");
        }
    }
}

impl Game {
    /// Of the first wagon, before it goes.
    fn distance_at_rest(&self) -> f64 {
        middle(0).x.into()
    }
}

#[test]
fn what_a_blocked_train_has_pushed_goes_back_too() {
    // The first wagon pushes a crate, and the arm of the second one another to a wall.
    let map = format!(
        "spawn at 50 9 0
        box min -20 -5 -1 max 120 12 0 texture a
        entity pushable name other
        box min 73.5 4 0 max 74.5 5 1 texture a entity other
        box min 75 3 0 max 76 7 3 texture a
        path rails at 0 0 0 at 110 0 0\n{}
        box min 64 1.5 0.5 max 64.5 6 1.5 texture a entity w1
        entity pushable name crate
        box min 74 -0.5 0 max 75 0.5 1 texture a entity crate",
        train(2, "speed 4 gain 2 runs true")
    );
    let mut game = Game::new(Network::default(), &map);
    let mut player = game.session();
    let start = game.distance_at_rest();
    for _ in 0..8 * TICKS_PER_SECOND {
        game.step(&mut [(&mut player, STILL)]);
    }
    let way = game.distance(0) - start;
    assert!((7.0..10.0).contains(&way), "{way}");
    let world = game.server.world();
    let pushed = world.find("crate").next().unwrap();
    // It was 1.5 m in front of the train.
    let gap = world.pose(pushed).unwrap().place().x - (way as f32 - 1.5);
    assert!(gap.abs() < 0.01, "{gap}");
}

#[test]
fn whoever_falls_between_wagons_is_pushed_along_or_stops_the_train() {
    // The second wagon is 1.5 m behind the first, and its front reaches down to the ground.
    let map = |path: &str| {
        format!(
            "spawn at 38.2 0 0
            box min -40 -40 -1 max 120 80 0 texture a\n{path}
            entity train name w0 path rails speed 3 runs true axles 3
            box min 39 -1.5 0.02 max 44 1.5 1.5 texture a entity w0
            entity follower name w1 leader w0
            box min 32.5 -1.5 0.02 max 37.5 1.5 1.5 texture a entity w1"
        )
    };
    let straight = "path rails at 0 0 0 at 110 0 0";
    // To the left there, where the gap gets narrow at the inner side.
    let bend = "path rails at 0 0 0 at 60 0 0 radius 4 at 60 30 0 radius 4 at 0 30 0 radius 4 \
                closed";
    for (path, seconds) in [(straight, 15), (bend, 60)] {
        let mut game = Game::new(far_away(), &map(path));
        let mut player = game.session();
        let start = 42.0;
        for tick in 0..seconds * TICKS_PER_SECOND {
            game.step(&mut [(&mut player, STILL)]);
            if tick > 30 {
                game.check_players(2);
            }
            let behind = game.distance(0) - game.distance(1);
            assert!((behind - 6.5).abs() < 1e-6, "{behind}");
        }
        let way = game.distance(0) - start;
        let pushed = game.player(0).distance(Vec3::new(38.2, 0.0, 0.0));
        println!("the train went {way} m, and the player {pushed} m");
        assert!(pushed > 10.0, "{pushed}");
    }
}

#[test]
fn a_saved_train_and_one_seen_late_are_in_the_same_places() {
    let map = format!(
        "spawn at 70 -9 0\nbox min -20 -20 -1 max 99 -5 0 texture a\n{ROUND}\n{}",
        train(6, "speed 8 runs true")
    );
    let mut game = Game::new(Network::default(), &map);
    let mut first = game.session();
    for _ in 0..11 * TICKS_PER_SECOND {
        game.step(&mut [(&mut first, STILL)]);
    }
    let saved = game.server.save().unwrap();
    let mut loaded = Game::new(Network::default(), &map);
    loaded.server.restore(&saved).unwrap();
    let (mut second, mut late) = (loaded.session(), game.session());
    for _ in 0..5 * TICKS_PER_SECOND {
        game.step(&mut [(&mut first, STILL), (&mut late, STILL)]);
    }
    while loaded.server.world().tick() < game.server.world().tick() {
        loaded.step(&mut [(&mut second, STILL)]);
    }
    for i in 0..6 {
        assert_eq!(game.pose(i), loaded.pose(i));
        let seen = [&first, &late].map(|session| session.movers(game.now)[i]);
        assert!(seen[0].place().distance(seen[1].place()) < 1e-3);
        let there = second.movers(loaded.now)[i].place();
        assert!(there.distance(game.pose(i).place()) < 0.3);
    }
}
