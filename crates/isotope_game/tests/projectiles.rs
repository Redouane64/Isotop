// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Things that fly, as players see them on a bad connection, and what a game can
//! let them do to the things of a map.

use game_client::session::Session;
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use glam::{Vec3, vec3};
use isotope_game::local_server;
use net_memory::Network;
use physics_api::Command;
use std::net::SocketAddr;
use std::time::Duration;
use world::{Burst, EntityType, EntityTypes, Item, Path, Projectile};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
/// Four walls to bounce off.
const ROOM: &str = "isotope-map 1
    spawn at -6 -6 0
    box min -9 -9 -1 max 9 9 0 texture a
    box min 5 -9 0 max 6 9 9 texture a
    box min -9 5 0 max 9 6 9 texture a
    box min -9 -9 0 max -8 9 9 texture a
    box min -9 -9 0 max 9 -8 9 texture a
    entity launcher name launcher\n";

/// It flies for three seconds.
fn ball(velocity: Vec3) -> Projectile {
    Projectile {
        model: Item::new("ball").unwrap(),
        position: Vec3::Z,
        velocity,
        by: None,
        owner: None,
        falls: true,
        bounces: true,
        after_ticks: Some(180),
    }
}

struct Game {
    network: Network,
    server: Server,
    address: SocketAddr,
    map: String,
    now: Duration,
}

impl Game {
    /// The logic of the entity `launcher` gets the seconds that have passed.
    fn new(network: Network, map: &str, launcher: fn(&mut world::World, f64)) -> Self {
        let map = format!("{ROOM}{map}");
        let parsed = map_text::parse(map.as_bytes()).unwrap();
        let modules: &[&dyn modules::Module] =
            &[&mechanisms::MechanismsModule, &pushables::PushablesModule];
        let mut types: EntityTypes = modules::assemble(modules).unwrap().take().unwrap();
        let launcher = EntityType::new("launcher", "").logic(move |world, _| {
            let time = world.steps() as f64 / f64::from(TICKS_PER_SECOND);
            launcher(world, time);
            Ok(())
        });
        types.register(launcher).unwrap();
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

    fn step(&mut self) {
        self.now += TICK;
        self.network.advance(TICK);
        self.server.update(self.now);
    }
}

#[test]
fn a_player_sees_balls_where_they_were_on_a_bad_connection() {
    // Every half second from the second one on.
    let launcher = |world: &mut world::World, time: f64| {
        if time >= 2.0 && (time * 2.0).fract() == 0.0 {
            let turn = time as f32;
            let velocity = vec3(12.0 * turn.cos(), 12.0 * turn.sin(), 5.0);
            let owner = world.find("launcher").next();
            let ball = Projectile {
                owner,
                ..ball(velocity)
            };
            world.launch(ball).unwrap();
        }
        let owner = world.find("launcher").next().unwrap();
        while let Some((_, place)) = world.take_flight_end(owner).unwrap() {
            world.burst(Burst::new(place, 1.0, &[]).unwrap());
        }
    };
    let network = Network::with_faults(Duration::from_millis(100), 5);
    let mut game = Game::new(network, "", launcher);
    let mut session = game.session();
    let mut paths: Vec<(u32, Path)> = Vec::new();
    let mut before: Vec<(u32, Vec3)> = Vec::new();
    let (mut compared, mut wrong, mut bursts) = (0, 0, 0);
    for _ in 0..12 * TICKS_PER_SECOND {
        game.step();
        session.update(game.now, Command::default()).unwrap();
        for flying in game.server.world().flying() {
            let path = (flying.id().0, *flying.path());
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
        let Some(time) = session.view_time(game.now) else {
            continue;
        };
        let ticks = time * f64::from(TICKS_PER_SECOND);
        let now: Vec<(u32, Vec3)> = session
            .projectiles(game.now)
            .iter()
            .map(|seen| (seen.id.0, seen.position))
            .collect();
        for (id, seen) in &now {
            let mut own = paths.iter().filter(|(other, _)| other == id);
            let (_, path) = own.rfind(|(_, p)| p.starts() <= ticks).unwrap();
            compared += 1;
            wrong += usize::from(path.at(ticks).distance(*seen) > 0.03);
            // 13 metres a second, and nothing jumps.
            let last = before.iter().find(|(other, _)| other == id);
            assert!(last.is_none_or(|(_, last)| last.distance(*seen) < 0.35));
        }
        bursts += session.bursts(game.now).len();
        before = now;
    }
    println!("{wrong} of {compared} wrong, and {} paths", paths.len());
    assert!(compared > 2000, "{compared}");
    // After more losses in a row than there is time for.
    assert!(wrong * 200 < compared, "{wrong} of {compared}");
    assert!(bursts > 12 * 40, "{bursts}");
}

#[test]
fn a_ball_rides_a_lift() {
    let launcher = |world: &mut world::World, time: f64| {
        if time == 0.5 {
            let mut dropped = ball(Vec3::ZERO);
            dropped.after_ticks = None;
            world.launch(dropped).unwrap();
        }
        if time == 2.0 {
            let lift = world.find("lift").next().unwrap();
            world.activate(lift).unwrap();
        }
    };
    let lift = "box min -1 -1 0 max 1 1 0.5 texture a entity lift
        entity door name lift move \"0 0 3\" speed 2";
    let mut game = Game::new(Network::default(), lift, launcher);
    let mut session = game.session();
    let mut highest = 0.0f32;
    for tick in 0..6 * TICKS_PER_SECOND {
        game.step();
        session.update(game.now, Command::default()).unwrap();
        if tick < 90 {
            continue;
        }
        let world = game.server.world();
        let lift = world.find("lift").next().unwrap();
        let lift = world.body(lift).unwrap().motion;
        let flying = &world.flying()[0];
        let now = world.tick();
        let above = flying.path().at(now.into()).z - lift.at(now).z - 0.5;
        assert!((0.0..0.1).contains(&above), "{tick}: {above}");
        highest = highest.max(session.projectiles(game.now)[0].position.z);
    }
    assert!((3.5..3.6).contains(&highest), "{highest}");
}

#[test]
fn blows_to_all_that_is_near_break_and_push_it() {
    let launcher = |world: &mut world::World, time: f64| {
        if time == 1.0 {
            for near in world.reach_entities(Vec3::Z, 3.0, None) {
                world.strike(near.who, near.share, near.way * 8.0 * near.share, None);
            }
        }
    };
    let things = "box min 1.5 -0.4 0 max 2.3 0.4 0.8 texture a entity crate
        entity pushable name crate
        box min -2 -1 0 max -1.9 1 2 texture a entity pane
        entity breakable name pane
        box min -2.6 -1 0 max -2.5 1 2 texture a entity hidden
        entity breakable name hidden
        box min 4 -1 0 max 4.1 1 2 texture a entity far
        entity breakable name far";
    let mut game = Game::new(Network::default(), things, launcher);
    let (mut broken, mut was_moved) = (0, false);
    for _ in 0..3 * TICKS_PER_SECOND {
        game.step();
        let world = game.server.world();
        broken += world.broken().len();
        let pushed = world.find("crate").next().unwrap();
        let moved = world.body(pushed).unwrap().motion.at(world.tick());
        was_moved |= moved.x > 0.1;
        assert!(moved.x >= 0.0);
    }
    let is_there = |name| game.server.world().find(name).next().is_some();
    assert!(was_moved);
    assert_eq!(broken, 1);
    assert!(!is_there("pane") && is_there("hidden") && is_there("far"));
}
