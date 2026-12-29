// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lifts and doors as a player sees them from far away.

use game_client::session::Session;
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use glam::Vec3;
use isotope_game::local_server;
use net_memory::Network;
use physics_api::{Command, PlayerState};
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
                    let now = world.steps() as u32;
                    let pause: f64 = world.get(id, "pause")?;
                    let speed: f64 = world.get(id, "speed")?;
                    let far: Vec3 = world.get(id, "move")?;
                    let notice: f64 = world.get(id, "notice")?;
                    let per_tick = speed * world.step_length().as_secs_f64();
                    let motion = &mut world.body_mut(id)?.motion;
                    let rested = now.checked_sub((pause * 60.0) as u32);
                    if rested.is_some_and(|tick| motion.has_arrived(tick)) {
                        let to = if motion.end() == far { Vec3::ZERO } else { far };
                        *motion = motion.towards(now + notice as u32, to, per_tick as f32);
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
        let map = format!("isotope-map 1\nbox min -9 -9 -1 max 9 9 0 texture a\n{map}");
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
        world.body(entity).unwrap().motion.at(world.steps() as u32)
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
        let floor = a.movers(game.now)[0].z + 0.2;
        largest_rise = largest_rise.max((eye.z - before.z).abs());
        largest_gap = largest_gap.max((eye.z - 1.6256 - floor).abs());
        // The other player rides as well, and must not sink into the floor.
        let other = a.figures(game.now)[0].position;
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
    assert!(surprising < 0.12, "the view jumped by {surprising} m");
    // Unless the server says it in time.
    let announced = ride(&LIFT.replace("name lift", "name lift notice 18"));
    assert!(announced < 0.035, "the view jumped by {announced} m");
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
    let seen = a.movers(game.now)[0].x;
    assert!((seen - stopped).abs() < 0.01, "{seen} is not {stopped}");
    assert!(largest_jump < 0.12, "the view jumped by {largest_jump} m");
}

#[test]
fn everyone_learns_where_all_movers_are() {
    // Three times as many as fit in one snapshot, and all start at once.
    let count = 30;
    let all: String = (0..count)
        .map(|i| {
            let x = i as f32 * 0.5 - 8.0;
            format!(
                "entity shuttle name s{i} move \"0 0 {}\" pause 0.5\n\
                 box min {x} 5 0 max {} 6 1 texture a entity s{i}\n",
                1 + i,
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
            let server = game.place(&format!("s{i}"));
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
