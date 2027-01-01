// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lifts and doors as a player far away sees and uses them.

use game_client::session::Session;
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use glam::Vec3;
use isotope_game::local_server;
use net_memory::Network;
use physics_api::{Command, Motion, PlayerState, Pose, Turn};
use std::f32::consts::{PI, TAU};
use std::net::SocketAddr;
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

/// Goes back and forth between its place in the map and another one.
fn shuttles() -> EntityTypes {
    let mut types = EntityTypes::default();
    types
        .register(
            EntityType::new("shuttle", "")
                .property("move", Vec3::ZERO, "")
                .property("speed", 2.0, "")
                .property("pause", 1.0, "Seconds at each end")
                .property("notice", 0.0, "Ticks before it starts")
                .logic(|world, id| {
                    let now = world.tick();
                    let pause: f64 = world.get(id, "pause")?;
                    let speed: f64 = world.get(id, "speed")?;
                    let far: Vec3 = world.get(id, "move")?;
                    let notice: f64 = world.get(id, "notice")?;
                    let per_tick = speed * world.step_length().as_secs_f64();
                    let here = world.pose(id)?;
                    let motion = &mut world.body_mut(id)?.motion;
                    let rested = now.checked_sub((pause * 60.0) as u32);
                    if rested.is_some_and(|tick| motion.has_arrived(tick)) {
                        let to = if here.place() == far { Vec3::ZERO } else { far };
                        *motion = Motion::line(here, to, now + notice as u32, per_tick as f32);
                    }
                    Ok(())
                }),
        )
        .unwrap();
    types
}

struct Game {
    network: Network,
    server: Server,
    address: SocketAddr,
    map: String,
    now: Duration,
}

impl Game {
    fn new(network: Network, types: EntityTypes, map: &str) -> Self {
        let floor = "isotope-map 1\nbox min -9 -9 -1 max 9 9 0 texture a";
        Self::on(network, types, format!("{floor}\n{map}"))
    }

    fn on(network: Network, types: EntityTypes, map: String) -> Self {
        let parsed = map_text::parse(map.as_bytes()).unwrap();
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

    /// Where the server has the first entity with this name.
    fn place(&self, name: &str) -> Vec3 {
        let world = self.server.world();
        let entity = world.find(name).next().unwrap();
        world.pose(entity).unwrap().place()
    }
}

fn far_away() -> Network {
    Network::with_faults(Duration::from_millis(100), 2)
}

const LIFT: &str = "spawn at 0 0 0.3
    spawn at 0.9 0 0.3
    entity shuttle name lift move \"0 0 4\"
    box min -1.5 -1.5 0 max 1.5 1.5 0.2 texture a entity lift";

/// Two players ride up and down for 20 seconds. Returns the largest change of
/// the view's height in one tick.
fn ride(lift: &str) -> f32 {
    let mut game = Game::new(far_away(), shuttles(), lift);
    let (mut a, mut b) = (game.session(), game.session());
    for _ in 0..60 {
        game.step(&mut [(&mut a, STILL), (&mut b, STILL)]);
    }
    let (mut largest_rise, mut largest_gap, mut largest_other) = (0.0f32, 0.0f32, 0.0f32);
    let (mut low, mut high) = (f32::MAX, f32::MIN);
    for tick in 0..1200 {
        let before = a.eye(game.now).unwrap();
        // Walks around on the lift now and then.
        let walk = Command {
            forward: if tick % 100 < 10 { 60 } else { 0 },
            yaw: (tick / 100) as f32 * 2.0,
            ..STILL
        };
        game.step(&mut [(&mut a, walk), (&mut b, STILL)]);
        let eye = a.eye(game.now).unwrap();
        let floor = a.movers(game.now)[0].place().z + 0.2;
        largest_rise = largest_rise.max((eye.z - before.z).abs());
        largest_gap = largest_gap.max((eye.z - 1.6256 - floor).abs());
        // The other player rides as well, and must not sink into the floor.
        let other = a.figures(game.now).remove(0);
        let latest = other.animations.last().unwrap();
        assert_eq!(latest.clip.name, "idle", "in tick {tick}");
        let other = other.position;
        largest_other = largest_other.max((other.z - floor).abs());
        (low, high) = (low.min(eye.z), high.max(eye.z));
    }
    println!(
        "largest change of height in one tick: {largest_rise} m; largest distance \
         from the lift's floor: {largest_gap} m own, {largest_other} m other"
    );
    assert!(high - low > 3.9, "went from {low} to {high}");
    assert!(largest_gap < 0.02, "{largest_gap} m from the floor");
    assert!(largest_other < 0.02, "{largest_other} m from the floor");
    largest_rise
}

#[test]
fn a_lift_is_smooth_with_a_long_delay() {
    // It covers 0.033 m a tick. Its start is only known after it happened, and
    // then the view has to catch up.
    let surprising = ride(LIFT);
    assert!(surprising < 0.13, "the view jumped by {surprising} m");
    // Unless the server says it in time.
    let announced = ride(&LIFT.replace("name lift", "name lift notice 18"));
    assert!(announced < 0.035, "the view jumped by {announced} m");
}

/// The one who rides along must not be expected inside of the wall, where there is no room
/// for them on a lift that goes on.
#[test]
fn someone_who_walks_into_the_wall_of_a_shaft_does_not_hold_up_the_lift() {
    let shaft = LIFT.replace("name lift", "name lift notice 18")
        + "
        box min 1.5 -3 0 max 3 3 12 texture a
        box min -3 1.5 0 max 1.5 3 12 texture a";
    let mut game = Game::new(far_away(), shuttles(), &shaft);
    let (mut a, mut b) = (game.session(), game.session());
    for _ in 0..60 {
        game.step(&mut [(&mut a, STILL), (&mut b, STILL)]);
    }
    let mut largest = 0.0f32;
    for tick in 0..1200 {
        let before = a.eye(game.now).unwrap();
        let walk = Command {
            forward: if tick % 40 < 20 { 127 } else { -40 },
            yaw: 0.5,
            ..STILL
        };
        game.step(&mut [(&mut a, STILL), (&mut b, walk)]);
        largest = largest.max((a.eye(game.now).unwrap().z - before.z).abs());
    }
    println!("largest change of height in one tick: {largest} m");
    assert!(largest < 0.035, "{largest}");
}

#[test]
fn whoever_blocks_a_door_stops_it() {
    // The door pushes the player from the side against a pillar.
    let map = "spawn at 0 0 0
        box min 1 -1 0 max 2 1 3 texture a
        entity shuttle name door move \"3 0 0\"
        box min -2.5 -1 0 max -2 1 3 texture a entity door";
    let mut game = Game::new(far_away(), shuttles(), map);
    let mut a = game.session();
    let mut largest_jump = 0.0f32;
    for tick in 0..300 {
        let before = a.eye(game.now);
        game.step(&mut [(&mut a, STILL)]);
        if let (Some(before), Some(eye), true) = (before, a.eye(game.now), tick > 30) {
            largest_jump = largest_jump.max(eye.distance(before));
        }
    }
    // The door's face starts at -2, and the pillar and the player leave it
    // 1 - 0.8128 m from the middle.
    let stopped = game.place("door").x;
    assert!((2.1..2.2).contains(&stopped), "{stopped}");
    let own = a.player().unwrap();
    assert!((own.position.x - 0.5936).abs() < 0.01, "{own:?}");
    let seen = a.movers(game.now)[0].place().x;
    assert!((seen - stopped).abs() < 0.01, "{seen} is not {stopped}");
    assert!(largest_jump < 0.12, "the view jumped by {largest_jump} m");
}

#[test]
fn everyone_learns_where_all_movers_are() {
    // Three times as many as fit in one snapshot, and all start at once.
    let count = 90;
    let all: String = (0..count)
        .map(|i| {
            let x = i as f32 * 0.5 - 8.0;
            format!(
                "entity shuttle name s{i} move \"0 0 {}\" pause 0.5\n\
                 box min {x} 5 0 max {} 6 1 texture a entity s{i}\n",
                1 + i % 30,
                x + 0.4
            )
        })
        .collect();
    let map = format!("spawn at 0 0 0\n{all}");
    let mut game = Game::new(far_away(), shuttles(), &map);
    let mut early = game.session();
    for _ in 0..200 {
        game.step(&mut [(&mut early, STILL)]);
    }
    let mut late = game.session();
    for _ in 0..90 {
        game.step(&mut [(&mut early, STILL), (&mut late, STILL)]);
    }
    for session in [&early, &late] {
        let seen = session.movers(game.now);
        assert_eq!(seen.len(), count);
        for (i, seen) in seen.iter().enumerate() {
            let (seen, server) = (seen.place(), game.place(&format!("s{i}")));
            // It is shown where the server will have it 0.2 seconds later.
            assert!(seen.distance(server) < 0.6, "s{i}: {seen} is not {server}");
        }
    }
}

#[test]
fn a_jump_from_a_lift_lands_on_it() {
    let mut game = Game::new(far_away(), shuttles(), LIFT);
    let mut a = game.session();
    let on_lift = |player: &PlayerState, game: &Game| player.position.z - game.place("lift").z;
    for tick in 0..600 {
        let jump = Command {
            jump: tick % 90 == 0,
            ..STILL
        };
        game.step(&mut [(&mut a, jump)]);
        if tick > 60 {
            let height = on_lift(a.player().unwrap(), &game);
            assert!((-0.4..1.9).contains(&height), "{height} at tick {tick}");
        }
    }
}

/// Over nothing, so that whoever misses it falls.
const TRAIN: &str = "isotope-map 1
    spawn at 0 0 0.2
    spawn at 0 0.2 2.1
    box min -1 -1 0 max 1 1 0.2 texture a entity train
    entity train name train first a speed 4
    entity relay target train delay 0.5 name start
    entity trigger min \"-1 -1 0.2\" max \"1 1 1\" target start
    entity stop name a move \"30 0 0\"";

#[test]
fn a_jump_on_a_train_lands_on_the_same_place_of_it() {
    let mut game = Game::on(far_away(), mechanisms(), TRAIN.into());
    let mut a = game.session();
    let (mut highest, mut largest_jump) = (0.0f32, 0.0f32);
    for tick in 0..480 {
        let before = a.eye(game.now);
        let jump = Command {
            jump: (150..400).contains(&tick) && tick % 60 == 0,
            ..STILL
        };
        game.step(&mut [(&mut a, jump)]);
        let (Some(before), Some(eye)) = (before, a.eye(game.now)) else {
            continue;
        };
        if tick > 60 {
            largest_jump = largest_jump.max(eye.distance(before));
            // Both on the screen, where the newest command counts, and on the server.
            let floor = a.movers(game.now)[0].place() + Vec3::Z * 0.2;
            let own = eye - Vec3::Z * 1.6256 - floor;
            let server = game.server.world().players()[0].state.position;
            let off = server - game.place("train") - Vec3::Z * 0.2;
            highest = highest.max(own.z);
            for away in [own, off] {
                assert!(away.truncate().length() < 0.15, "{away} in tick {tick}");
            }
        }
    }
    assert!(game.place("train").x > 20.0 && highest > 1.0);
    // Along with the train, and down with the speed of a jump. Landing takes the
    // last few centimetres at once, as on any floor.
    assert!(largest_jump < 0.16, "the view jumped by {largest_jump} m");
}

#[test]
fn a_player_on_the_head_of_another_rides_along() {
    let mut game = Game::on(far_away(), mechanisms(), TRAIN.into());
    let (mut a, mut b) = (game.session(), game.session());
    for tick in 0..480 {
        let before = b.eye(game.now);
        // Walks a little on the train, not over its edge, and takes the other one along.
        let walk = Command {
            forward: if (200..225).contains(&tick) { 40 } else { 0 },
            ..STILL
        };
        game.step(&mut [(&mut a, walk), (&mut b, STILL)]);
        let (Some(before), Some(eye), true) = (before, b.eye(game.now), tick > 90) else {
            continue;
        };
        assert!(
            eye.distance(before) < 0.2,
            "{before} to {eye} in tick {tick}"
        );
        let feet = eye - Vec3::Z * 1.6256;
        let head = a.eye(game.now).unwrap() + Vec3::Z * 0.2032;
        // What the other one does is only known about 0.3 seconds later.
        assert!(feet.distance(head) < 0.9, "{feet} on {head} in tick {tick}");
        assert!((feet.z - head.z).abs() < 0.02, "{feet} on {head}");
        // Others see it as well.
        let own = a.eye(game.now).unwrap() - Vec3::Z * 1.6256;
        let seen = a.figures(game.now).remove(0).position - own;
        assert!(seen.truncate().length() < 0.9, "{seen} in tick {tick}");
    }
    let [a, b] = [0, 1].map(|i| game.server.world().players()[i].state.position);
    let walked = a.x - game.place("train").x;
    assert!((0.3..1.4).contains(&walked), "{walked}");
    assert!(
        (b - a - Vec3::new(0.0, 0.2, 1.83)).length() < 0.05,
        "{b} on {a}"
    );
}

#[test]
fn whoever_fell_out_of_the_map_starts_where_nobody_is() {
    // The floor ends behind the second start.
    let map = "isotope-map 1
        spawn at 0 0 0
        spawn at 3 0 0
        box min -1 -1 -1 max 4 1 0 texture a";
    let mut game = Game::on(Network::default(), EntityTypes::default(), map.into());
    let (mut a, mut b) = (game.session(), game.session());
    let run = looking(0.0, 0.0, false);
    let mut fell = false;
    for _ in 0..3600 {
        let command = Command {
            forward: if fell { 0 } else { 127 },
            ..run
        };
        game.step(&mut [(&mut a, STILL), (&mut b, command)]);
        let players = game.server.world().players();
        if let [a, b] = players {
            let is_back = fell && b.state.position.z > -10.0;
            fell |= b.state.position.z < -10.0;
            if is_back {
                assert!(a.state.position.x == 0.0 && b.state.position.x == 3.0);
                return;
            }
        }
    }
    panic!("nobody came back");
}

fn mechanisms() -> EntityTypes {
    let mut registry = modules::assemble(&[&mechanisms::MechanismsModule]).unwrap();
    registry.take().unwrap()
}

#[test]
fn a_train_is_smooth_around_its_corners() {
    let map = "spawn at 0 0 0.2
        box min -1 -1 0 max 1 1 0.2 texture a entity train
        entity train name train first a speed 4
        entity trigger min \"-1 -1 0.2\" max \"1 1 1\" target train delay 1 wait -1
        entity stop name a move \"6 0 0\" next b
        entity stop name b move \"6 6 2\" next c
        entity stop name c next a";
    let mut game = Game::new(far_away(), mechanisms(), map);
    let mut a = game.session();
    let mut largest_jump = 0.0f32;
    let mut furthest = 0.0f32;
    for tick in 0..1200 {
        let before = a.eye(game.now);
        game.step(&mut [(&mut a, STILL)]);
        let (Some(before), Some(eye)) = (before, a.eye(game.now)) else {
            continue;
        };
        if tick > 60 {
            largest_jump = largest_jump.max(eye.distance(before));
            furthest = furthest.max(eye.y);
            let floor = a.movers(game.now)[0].place() + Vec3::Z * 0.2;
            let feet = eye - Vec3::Z * 1.6256;
            assert!(feet.distance(floor) < 0.02, "{feet} is not at {floor}");
        }
    }
    assert!(furthest > 5.9);
    // The train covers 0.067 m a tick.
    println!("largest movement of the view in one tick: {largest_jump} m");
    assert!(largest_jump < 0.07, "the view jumped by {largest_jump} m");
}

#[test]
fn a_floor_that_breaks_lets_players_fall() {
    let map = "spawn at 0 0 3
        box min -1 -1 2.8 max 1 1 3 texture a entity glass
        entity breakable name glass
        entity relay name later target glass delay 1
        entity trigger min \"-1 -1 3\" max \"1 1 4\" target later";
    let mut game = Game::new(far_away(), mechanisms(), map);
    let mut a = game.session();
    for _ in 0..60 {
        game.step(&mut [(&mut a, STILL)]);
    }
    let height = |a: &Session| a.player().unwrap().position.z;
    assert!((height(&a) - 3.0).abs() < 0.01);
    for _ in 0..120 {
        game.step(&mut [(&mut a, STILL)]);
    }
    assert!(height(&a).abs() < 0.01, "{}", height(&a));
    // Gone from the picture for those who join later as well.
    let mut late = game.session();
    for _ in 0..60 {
        game.step(&mut [(&mut a, STILL), (&mut late, STILL)]);
    }
    for session in [&a, &late] {
        assert!(session.movers(game.now)[0].is_gone());
    }
}

/// Walks through the engine's own map as a player would.
struct Walk {
    game: Game,
    player: Session,
    largest_jump: f32,
}

impl Walk {
    fn new() -> Self {
        let map = String::from_utf8(content::map("machines").unwrap().into()).unwrap();
        let game = Game::on(far_away(), mechanisms(), map);
        let player = game.session();
        let mut walk = Self {
            game,
            player,
            largest_jump: 0.0,
        };
        walk.wait(1.0);
        walk
    }

    /// Returns where the player is afterwards.
    fn go(&mut self, forward: i8, degrees: f32, seconds: f32) -> Vec3 {
        let command = Command {
            forward,
            yaw: degrees.to_radians(),
            ..STILL
        };
        for _ in 0..(seconds * TICKS_PER_SECOND as f32).round() as u32 {
            let before = self.player.eye(self.game.now);
            self.game.step(&mut [(&mut self.player, command)]);
            if let (Some(before), Some(eye)) = (before, self.player.eye(self.game.now)) {
                self.largest_jump = self.largest_jump.max(eye.distance(before));
            }
        }
        self.player.player().unwrap().position
    }

    fn wait(&mut self, seconds: f32) -> Vec3 {
        self.go(0, 0.0, seconds)
    }

    /// Walks into the button, and then stands in front of the door.
    fn press_button(&mut self) {
        self.go(127, 90.0, 0.1);
        self.wait(0.7);
        assert_eq!(self.game.place("cargo"), Vec3::ZERO);
        self.go(127, 0.0, 1.0);
        self.go(127, -90.0, 0.1);
        let at = self.wait(0.7);
        assert!(at.x < 0.0 && at.y.abs() < 0.1, "{at}");
    }
}

#[test]
fn a_button_opens_a_door_and_calls_a_lift() {
    let mut walk = Walk::new();
    let closed = walk.go(127, 0.0, 1.5);
    assert!(closed.x < 0.0, "{closed}");

    let mut walk = Walk::new();
    walk.press_button();
    assert!(walk.game.place("hall").z > 2.2);
    assert!(walk.game.place("cargo").z < 0.0);
    // Through the door, onto the lift, and up to the ledge.
    walk.go(127, 0.0, 0.55);
    let on_lift = walk.wait(1.0);
    assert!((4.0..6.0).contains(&on_lift.x), "{on_lift}");
    assert!((on_lift.z - 0.2).abs() < 0.01, "{on_lift}");
    let up = walk.wait(6.0);
    assert!((up.z - 3.0).abs() < 0.01, "{up}");
    let ledge = walk.go(127, 0.0, 0.5);
    assert!(ledge.x > 6.5 && (ledge.z - 3.0).abs() < 0.01, "{ledge}");
    let jump = walk.largest_jump;
    println!("largest movement of the view in one tick: {jump} m");
    // Running covers 0.14 m a tick.
    assert!(jump < 0.2, "the view jumped by {jump} m");
}

#[test]
fn a_door_that_closes_on_a_player_opens_again() {
    let mut walk = Walk::new();
    walk.press_button();
    walk.go(50, 0.0, 0.1);
    let under = walk.wait(1.0);
    assert!((-0.2..0.6).contains(&under.x), "{under}");
    let mut heights = Vec::new();
    for _ in 0..200 {
        walk.wait(0.1);
        heights.push(walk.game.place("hall").z);
    }
    // It comes down to the player's head, and opens again, more than once.
    let lowest = heights.iter().copied().fold(f32::MAX, f32::min);
    assert!((1.8..2.0).contains(&lowest), "{lowest}");
    let turns = heights.windows(2).filter(|h| h[0] < 2.3 && h[1] == 2.3);
    assert!(turns.count() > 1);
    assert_eq!(walk.wait(0.1), under);
    assert!(walk.player.player().unwrap().on_ground);
    walk.go(127, 180.0, 0.5);
    walk.wait(8.0);
    assert_eq!(walk.game.place("hall").z, 0.0);
}

#[test]
fn others_fall_from_a_floor_that_breaks_without_a_jump() {
    let map = "spawn at 0 0 3
        spawn at 5 0 0
        box min -1 -1 2.8 max 1 1 3 texture a entity glass
        entity breakable name glass
        entity trigger min \"-1 -1 3\" max \"1 1 4\" target glass delay 3";
    let mut game = Game::new(far_away(), mechanisms(), map);
    let (mut a, mut b) = (game.session(), game.session());
    let mut before: Option<Vec3> = None;
    for _ in 0..300 {
        game.step(&mut [(&mut a, STILL), (&mut b, STILL)]);
        let now = b.figures(game.now).first().map(|figure| figure.position);
        if let (Some(before), Some(now)) = (before, now) {
            assert!(now.distance(before) < 0.5, "from {before} to {now}");
        }
        before = now;
    }
    assert!(before.unwrap().z.abs() < 0.01, "{before:?}");
}

/// Looks in a direction in degrees, and holds the use key or not.
fn looking(yaw: f32, pitch: f32, use_key: bool) -> Command {
    Command {
        yaw: yaw.to_radians(),
        pitch: pitch.to_radians(),
        use_key,
        ..STILL
    }
}

/// A button ahead, whose door is behind the player, and a door to the left with
/// another button behind it. All are too far away to touch.
const USABLE: &str = "spawn at 0 0 0
    entity button name button use true target remote
    box min 1.7 -0.2 0.9 max 1.9 0.2 1.2 texture a entity button
    entity door name remote move \"0 0 3\" speed 6 wait -1
    box min -4 -1 0 max -3.8 1 2 texture a entity remote
    entity door name door use true move \"0 0 3\" speed 6 wait -1
    box min -1 1.5 0 max 1 1.6 2 texture a entity door
    entity button name hidden use true target secret
    box min -1 1.7 0 max 1 1.9 2 texture a entity hidden
    entity door name secret move \"0 0 3\" speed 6 wait -1
    box min -6 -1 0 max -5.8 1 2 texture a entity secret";

#[test]
fn a_button_and_a_door_are_used_from_a_distance() {
    for network in [Network::default(), far_away()] {
        let mut game = Game::new(network, mechanisms(), USABLE);
        let mut a = game.session();
        let mut hold = |game: &mut Game, command: Command, ticks: u32| {
            for _ in 0..ticks {
                game.step(&mut [(&mut a, command)]);
            }
        };
        let open = |game: &Game| ["remote", "door", "secret"].map(|name| game.place(name).z > 0.0);
        hold(&mut game, STILL, 60);
        // Only looking does nothing, and neither does turning with the key held.
        hold(&mut game, looking(0.0, -20.0, false), 30);
        hold(&mut game, looking(-90.0, 0.0, true), 30);
        hold(&mut game, looking(0.0, -20.0, true), 60);
        assert_eq!(open(&game), [false; 3]);
        hold(&mut game, looking(0.0, -20.0, false), 30);
        // The shortest press there is.
        hold(&mut game, looking(0.0, -20.0, true), 1);
        hold(&mut game, looking(0.0, -20.0, false), 60);
        assert_eq!(open(&game), [true, false, false]);
        // Holding the key uses the door once, and never what is behind it.
        hold(&mut game, looking(90.0, 0.0, true), 120);
        assert_eq!(open(&game), [true, true, false]);
        hold(&mut game, looking(90.0, 0.0, false), 30);
        hold(&mut game, looking(90.0, 0.0, true), 60);
        assert_eq!(open(&game), [true, true, true]);
    }
}

#[test]
fn players_are_told_what_they_can_use() {
    for network in [Network::default(), far_away()] {
        let mut game = Game::new(network, mechanisms(), USABLE);
        let mut a = game.session();
        // In the order of the shapes in the map: the button, the door behind the
        // player, which ignores the key, and the door to the left.
        for (yaw, expected) in [
            (0.0, Some(0)),
            (180.0, None),
            (90.0, Some(2)),
            (-90.0, None),
        ] {
            for _ in 0..40 {
                game.step(&mut [(&mut a, looking(yaw, 0.0, false))]);
            }
            assert_eq!(a.usable(), expected, "{yaw}");
        }
    }
}

#[test]
fn a_look_beside_a_button_uses_the_closest_one() {
    // Two buttons on a wall, and a door between them that ignores the key.
    let map = "spawn at 0 0 0
        box min 1.5 -3 0 max 1.7 3 3 texture a
        entity button name left use true touch false target a
        box min 1.4 0.4 1.5 max 1.5 0.6 1.7 texture a entity left
        entity button name right use true touch false target b
        box min 1.4 -0.6 1.5 max 1.5 -0.4 1.7 texture a entity right
        entity door name between
        box min 1.4 -0.3 1 max 1.5 0.3 2 texture a entity between
        entity door name a speed 30 wait -1
        box min -9 -1 0 max -8 1 1 texture a entity a
        entity door name b speed 30 wait -1
        box min -9 2 0 max -8 3 1 texture a entity b";
    for (yaw, pitch, expected) in [
        (20.0, 0.0, [true, false]),
        (3.0, 0.0, [true, false]),
        (-3.0, 0.0, [false, true]),
        (-40.0, 20.0, [false, true]),
        (80.0, 0.0, [false, false]),
        (180.0, 0.0, [false, false]),
    ] {
        let mut game = Game::new(Network::default(), mechanisms(), map);
        let mut a = game.session();
        for (use_key, ticks) in [(false, 30), (true, 6), (false, 60)] {
            for _ in 0..ticks {
                game.step(&mut [(&mut a, looking(yaw, pitch, use_key))]);
            }
        }
        let open = ["a", "b"].map(|name| game.place(name).z > 0.0);
        assert_eq!(open, expected, "{yaw} {pitch}");
        assert_eq!(game.place("between"), Vec3::ZERO);
    }
}

#[test]
fn nothing_is_used_out_of_reach_or_through_a_wall() {
    // Two things to use: 2.1 metres from the eyes, or closer
    // but behind a wall of two shapes that meet.
    let map = |wall: &str| {
        format!(
            "spawn at 0 0 0
            entity door name far use true
            box min 2.1 -2 0 max 2.3 2 3 texture a entity far
            entity door name behind use true
            box min -1.5 -2 0 max -1.3 2 3 texture a entity behind
            {wall}"
        )
    };
    let wall = "box min -1.2 -9 0 max -1.1 0 9 texture a
        box min -1.2 0 0 max -1.1 9 9 texture a";
    let shut = "entity door name shut
        box min -1.2 -9 0 max -1.1 0 9 texture a entity shut
        box min -1.2 0 0 max -1.1 9 9 texture a entity shut";
    for (wall, reached) in [(wall, false), (shut, false), ("", true)] {
        let mut game = Game::new(Network::default(), mechanisms(), &map(wall));
        let mut a = game.session();
        for _ in 0..30 {
            game.step(&mut [(&mut a, STILL)]);
        }
        let mut moved = false;
        // Presses in every direction, as fast as the server takes them.
        for pitch in [-60.0, -20.0, 0.0, 20.0, 60.0] {
            for yaw in 0..360 {
                for use_key in [true, false] {
                    game.step(&mut [(&mut a, looking(yaw as f32, pitch, use_key))]);
                    assert_eq!(game.place("far"), Vec3::ZERO, "{yaw} {pitch}");
                    moved |= game.place("behind") != Vec3::ZERO;
                }
            }
        }
        assert_eq!(moved, reached);
    }
}

#[test]
fn entities_know_when_the_last_player_lets_go() {
    let mut types = EntityTypes::default();
    let valve = EntityType::new("valve", "")
        .property("presses", 0.0, "")
        .property("releases", 0.0, "")
        .logic(|world, id| {
            let taken = [
                ("presses", world.take_press(id)?),
                ("releases", world.take_release(id)?),
            ];
            for (property, _) in taken.into_iter().filter(|(_, taken)| *taken) {
                let count: f64 = world.get(id, property)?;
                world.set(id, property, count + 1.0)?;
            }
            Ok(())
        });
    types.register(valve).unwrap();
    let map = "spawn at 0 0 0
        spawn at 0 1 0
        entity valve name valve
        box min 1 -2 0 max 1.2 3 2 texture a entity valve";
    let mut game = Game::new(Network::default(), types, map);
    let (mut a, mut b) = (game.session(), game.session());
    let count = |game: &Game| {
        let world = game.server.world();
        let valve = world.find("valve").next().unwrap();
        ["presses", "releases"].map(|name| world.get::<f64>(valve, name).unwrap())
    };
    let (idle, held) = (looking(0.0, 0.0, false), looking(0.0, 0.0, true));
    let away = looking(180.0, 0.0, true);
    for (command_a, command_b, expected) in [
        (idle, idle, [0.0, 0.0]),
        (held, idle, [1.0, 0.0]),
        (held, held, [2.0, 0.0]),
        (idle, held, [2.0, 0.0]),
        (idle, away, [2.0, 1.0]),
        // Looking back is no new press.
        (idle, held, [2.0, 1.0]),
        (held, held, [3.0, 1.0]),
    ] {
        for _ in 0..30 {
            game.step(&mut [(&mut a, command_a), (&mut b, command_b)]);
        }
        assert_eq!(count(&game), expected);
    }
    a.leave();
    for _ in 0..30 {
        game.step(&mut [(&mut b, idle)]);
    }
    assert_eq!(count(&game), [3.0, 2.0]);
}

/// A round floor that turns without an end.
fn turntables() -> EntityTypes {
    let mut types = EntityTypes::default();
    let turntable = EntityType::new("turntable", "").logic(|world, id| {
        if world.tick() == 60 {
            let turn = Turn {
                base: Pose::HOME,
                axis: Vec3::Z,
                from: 0.0,
                to: f32::INFINITY,
                start: 75,
                speed: 0.01,
            };
            world.body_mut(id)?.motion = Motion::turning(turn).unwrap();
        }
        Ok(())
    });
    types.register(turntable).unwrap();
    types
}

/// The shorter way from one angle to another.
fn between(from: f32, to: f32) -> f32 {
    (to - from + PI).rem_euclid(TAU) - PI
}

#[test]
fn who_stands_on_a_turntable_keeps_looking_at_the_same_part_of_it() {
    let map = "spawn at 0.1 0 0.2\nspawn at -1 0 0.2
        box min -3 -3 0 max 3 3 0.2 texture a entity turntable
        entity turntable name turntable";
    let mut game = Game::new(far_away(), turntables(), map);
    let (mut a, mut b) = (game.session(), game.session());
    let mut look = STILL;
    let mut turned = 0.0;
    let mut largest = 0.0f32;
    let mut started = None;
    for tick in 0..400 {
        game.step(&mut [(&mut a, look), (&mut b, STILL)]);
        // The picture can change several times in a tick.
        for part in 0..3 {
            let now = game.now + Duration::from_millis(5) * part;
            let turn = a.take_turn(now);
            assert!((0.0..0.011).contains(&turn), "{turn} at {tick}");
            look.yaw += turn;
            turned += turn;
            let Some(table) = a.movers(now).first().map(|table| table.yaw()) else {
                continue;
            };
            if tick > 100 {
                let start = *started.get_or_insert(between(table, look.yaw));
                let away = between(start, between(table, look.yaw));
                largest = largest.max(away.abs());
            }
        }
    }
    assert!(turned > 3.0, "{turned}");
    assert!(largest < 0.002, "{largest}");
    // Others see them turn with it too.
    let table = b.movers(game.now)[0].yaw();
    let seen = b.figures(game.now)[0].yaw;
    let away = between(started.unwrap(), between(table, seen));
    assert!(away.abs() < 0.02, "{away}");
}
