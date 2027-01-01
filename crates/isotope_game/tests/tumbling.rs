// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Things to push that turn freely, on a real server with its clients.

use game_client::session::Session;
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use glam::{Quat, Vec3};
use isotope_game::local_server;
use net_memory::Network;
use physics_api::{Bounds, Command, Pose};
use std::f32::consts::{FRAC_PI_2, PI};
use std::net::SocketAddr;
use std::time::Duration;
use world::{EntityId, EntityType, EntityTypes, World};

const STILL: Command = Command {
    forward: 0,
    side: 0,
    yaw: 0.0,
    pitch: 0.0,
    jump: false,
    duck: false,
    use_key: false,
};
/// The entity type `trick`, which does something to `thing` after two seconds.
struct TestModule;

impl modules::Module for TestModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "test",
            version: "1",
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut modules::Registry) -> Result<(), modules::RegisterError> {
        let trick = EntityType::new("trick", "").property("how", "", "");
        let trick = trick.logic(|world, id| {
            let half_seconds = world.steps() * 2 / u64::from(TICKS_PER_SECOND);
            let is_first = (world.steps() * 2).is_multiple_of(TICKS_PER_SECOND.into());
            let Some(thing) = world.find("thing").next().filter(|_| is_first) else {
                return Ok(());
            };
            let here = world.pose(thing)?;
            match (world.get(id, "how")?, half_seconds) {
                ("put", 4) => world
                    .body_mut(thing)?
                    .jump(here.moved_to(Vec3::new(5.0, 0.0, 2.0))),
                ("hide", 4) => world.body_mut(thing)?.hidden = true,
                ("hide", 6) => world.body_mut(thing)?.hidden = false,
                ("stand", 4) => world.set(thing, "turns", false)?,
                // It lies, or stands on its narrow side.
                ("lie", 0) => {
                    let Bounds { min, max } = world.body(thing)?.bounds;
                    let middle = (min + max) / 2.0;
                    let up = (max - min).y / 2.0 - middle.z;
                    let turn = Quat::from_rotation_x(FRAC_PI_2);
                    let pose = Pose::new(Vec3::Z * up, turn, middle).unwrap();
                    world.body_mut(thing)?.jump(pose);
                }
                ("lie", 4) => world.set(thing, "turns", false)?,
                ("shatter", 4) => world.shatter(thing)?,
                _ => {}
            }
            Ok(())
        });
        registry.slot::<EntityTypes>().register(trick)?;
        Ok(())
    }
}

const DELAY: Duration = Duration::from_millis(100);

struct Game {
    network: Network,
    server: Server,
    address: SocketAddr,
    map: String,
    players: Vec<Session>,
    now: Duration,
}

impl Game {
    /// In a yard of 20 by 20 metres. With `turns`, the program has a simulation.
    fn new(network: Network, players: usize, map: &str, turns: bool) -> Self {
        let map = format!(
            "isotope-map 1
            box min -10 -10 -1 max 10 10 0 texture a
            box min -11 -10 0 max -10 10 9 texture a
            box min 10 -10 0 max 11 10 9 texture a
            box min -10 -11 0 max 10 -10 9 texture a
            box min -10 10 0 max 10 11 9 texture a
            {map}"
        );
        let parsed = || map_text::parse(map.as_bytes()).unwrap();
        let physics = physics_classic::BACKEND;
        let modules: [&dyn modules::Module; 3] = [
            &mechanisms::MechanismsModule,
            &pushables::PushablesModule,
            &TestModule,
        ];
        let types: EntityTypes = modules::assemble(&modules).unwrap().take().unwrap();
        let (mut server, address) = local_server(
            &network,
            physics,
            types,
            "test",
            (parsed(), 1),
            players.max(1),
        )
        .unwrap();
        server.set_actions(["throw"].map(String::from));
        if turns {
            server.let_fall(rigid_small::BACKEND, &parsed());
        }
        let mut game = Self {
            network,
            server,
            address,
            map,
            players: Vec::new(),
            now: Duration::ZERO,
        };
        (0..players).for_each(|_| game.join());
        game
    }

    fn join(&mut self) {
        let map = self.map.clone();
        let load_map = move |_: &str| Ok((map_text::parse(map.as_bytes()).unwrap(), 1));
        let transport = Box::new(self.network.endpoint());
        let physics = physics_classic::BACKEND;
        let session = Session::new(transport, self.address, physics, Box::new(load_map));
        self.players.push(session.unwrap());
        self.run(1.0, |_| STILL);
    }

    fn step(&mut self, mut command: impl FnMut(Vec3) -> Command) {
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        self.now += tick;
        self.network.advance(tick);
        self.server.update(self.now);
        for player in &mut self.players {
            let at = player.player().map_or(Vec3::ZERO, |state| state.position);
            player.update(self.now, command(at)).unwrap();
        }
    }

    fn run(&mut self, seconds: f32, mut command: impl FnMut(Vec3) -> Command) {
        for _ in 0..(seconds * TICKS_PER_SECOND as f32).round() as u32 {
            self.step(&mut command);
        }
    }

    fn world(&self) -> &World {
        self.server.world()
    }

    fn id(&self, name: &str) -> EntityId {
        self.world().find(name).next().unwrap()
    }

    fn pose(&self, name: &str) -> Pose {
        self.world().pose(self.id(name)).unwrap()
    }

    /// The middle of its shapes.
    fn middle(&self, name: &str) -> Vec3 {
        let Bounds { min, max } = self.world().body(self.id(name)).unwrap().bounds;
        self.pose(name).apply((min + max) / 2.0)
    }

    fn rests(&self, name: &str) -> bool {
        let world = self.world();
        let free = world.body(self.id(name)).unwrap().free;
        free.is_some_and(|free| free.rests)
    }

    fn at(&self, player: usize) -> Vec3 {
        self.players[player].player().unwrap().position
    }
}

fn walk(yaw: f32) -> Command {
    Command {
        forward: 127,
        yaw,
        ..STILL
    }
}

/// How far it is from lying on one of its sides, as the cosine of an angle.
fn flat(pose: Pose) -> f32 {
    let up = pose.turn().inverse() * Vec3::Z;
    up.abs().max_element()
}

const STAIRS: &str = "spawn at -6 0 2 facing 0
    box min -8 -2 0 max -3 2 2 texture a
    box min -3 -2 0 max -2.5 2 1.6 texture a
    box min -2.5 -2 0 max -2 2 1.2 texture a
    box min -2 -2 0 max -1.5 2 0.8 texture a
    box min -1.5 -2 0 max -1 2 0.4 texture a
    entity pushable name crate turns true
    box min -4.6 -0.4 2 max -3.8 0.4 2.8 texture a entity crate";

#[test]
fn a_crate_rolls_down_stairs_rests_exactly_and_is_seen_where_it_is() {
    for network in [Network::default(), Network::with_faults(DELAY, 10)] {
        let mut game = Game::new(network, 1, STAIRS, true);
        let mut turned = 0.0f32;
        let (mut last, mut way) = (game.pose("crate"), 0.0f32);
        for _ in 0..600 {
            // Until it falls.
            let pushes = game.middle("crate").x < -2.9;
            game.step(|_| if pushes { walk(0.0) } else { STILL });
            let pose = game.pose("crate");
            turned += last.turn().angle_between(pose.turn());
            let seen = game.players[0].movers(game.now)[0];
            way = way.max(seen.place().distance(pose.place()));
            last = pose;
        }
        let middle = game.middle("crate");
        assert!(middle.x > -1.0 && (middle.z - 0.4).abs() < 0.02, "{middle}");
        assert!(turned > 1.0 && flat(last) > 0.999, "{turned} {last:?}");
        assert!(way < 1.5, "{way}");
        assert!(game.rests("crate"));
        let world = game.world();
        let motion = world.body(game.id("crate")).unwrap().motion;
        assert!(motion.is_still());
        for _ in 0..60 {
            game.step(|_| STILL);
            assert_eq!(game.pose("crate"), last);
            assert_eq!(game.players[0].movers(game.now)[0], last);
        }
    }
}

#[test]
fn a_crate_tips_over_a_ledge_only_when_its_middle_is_beyond_it() {
    let map = |x: f32| {
        format!(
            "spawn at 8 8 0
            box min -5 -2 0 max 0 2 2 texture a
            entity pushable name crate turns true
            box min {} -0.5 2.02 max {} 0.5 3.02 texture a entity crate",
            x - 0.5,
            x + 0.5
        )
    };
    let mut stays = Game::new(Network::default(), 0, &map(-0.1), true);
    stays.run(3.0, |_| STILL);
    assert!((stays.middle("crate").z - 2.5).abs() < 0.01 && stays.rests("crate"));
    let mut falls = Game::new(Network::default(), 0, &map(0.1), true);
    falls.run(5.0, |_| STILL);
    let middle = falls.middle("crate");
    assert!(middle.z < 0.8 && middle.x > 0.4, "{middle}");
    assert!(falls.rests("crate"));
    // Without a simulation, the same map works as it always has.
    let mut upright = Game::new(Network::default(), 0, &map(0.1), false);
    upright.run(3.0, |_| STILL);
    assert!(!upright.pose("crate").is_turned());
    assert!((upright.middle("crate").z - 2.5).abs() < 0.01);
}

#[test]
fn a_stack_of_three_stands_and_falls_when_it_is_pushed_over() {
    let map = "spawn at -6 0 0 facing 0
        entity pushable name a turns true
        box min -1 -0.5 0 max 0 0.5 1 texture a entity a
        entity pushable name b turns true
        box min -0.95 -0.45 1 max 0.05 0.55 2 texture a entity b
        entity pushable name c turns true
        box min -1.05 -0.5 2 max -0.05 0.5 3 texture a entity c";
    let mut game = Game::new(Network::default(), 1, map, true);
    let names = ["a", "b", "c"];
    game.run(2.0, |_| STILL);
    let rest = names.map(|name| game.pose(name));
    for (name, pose) in names.iter().zip(rest) {
        assert!(game.rests(name) && flat(pose) > 0.999, "{name}: {pose:?}");
        assert!(pose.place().length() < 0.02, "{name}: {pose:?}");
    }
    for _ in 0..300 {
        game.step(|_| STILL);
        assert_eq!(names.map(|name| game.pose(name)), rest);
    }
    // The lowest one goes, and the others fall with it or beside it.
    game.run(5.0, |_| walk(0.0));
    assert!(game.middle("a").x > 2.0, "{}", game.middle("a"));
    game.run(6.0, |_| STILL);
    assert!(names.iter().all(|name| game.rests(name)));
}

/// A box 2 cm smaller on each side than each player meets nothing that turns, and no wall.
fn assert_nobody_is_inside(game: &Game, when: &str) {
    let world = game.world();
    for (i, player) in world.players().iter().enumerate() {
        let space = player.state.bounds();
        let (min, max) = (space.min, space.max);
        let (middle, half) = ((min + max) / 2.0, (max - min) / 2.0 - 0.02);
        let physics = world.physics().unwrap();
        let hit = physics.sweep(middle, Vec3::ZERO, half);
        // Trains and what stays upright are not the matter here.
        let is_other = world.ids().any(|id| {
            let free = world.body(id).map(|body| body.free);
            free == Ok(None) && world.bounds(id).unwrap().overlaps(&space)
        });
        assert!(
            hit.is_none() || is_other,
            "player {i} is in something {when}"
        );
    }
}

#[test]
fn players_push_it_stand_on_it_and_are_never_inside() {
    let map = "spawn at -6 0 0 facing 0
        entity pushable name crate turns true
        box min -2 -0.5 0 max -1 0.5 1 texture a entity crate
        entity pushable name post turns true
        box min 3 -0.3 0 max 3.5 0.3 1.9 texture a entity post";
    for network in [Network::default(), Network::with_faults(DELAY, 10)] {
        let mut game = Game::new(network, 1, map, true);
        let mut apart = 0.0f32;
        for tick in 0..300 {
            game.step(|at| Command {
                yaw: (-at.y).clamp(-0.5, 0.5),
                ..walk(0.0)
            });
            assert_nobody_is_inside(&game, &format!("after {tick}"));
            let seen = game.players[0].movers(game.now)[0].place();
            apart = apart.max(seen.distance(game.pose("crate").place()));
        }
        let crate_at = game.middle("crate");
        assert!(crate_at.x > 2.0, "{crate_at}");
        assert!(apart < 0.6, "{apart}");
        // Onto the crate, and it holds.
        game.run(0.5, |_| STILL);
        let mut ticks = 0;
        game.run(4.0, |at| {
            ticks += 1;
            let to = crate_at - at;
            let is_far = to.truncate().length() > 0.3;
            Command {
                forward: if is_far { 127 } else { 0 },
                yaw: to.y.atan2(to.x),
                jump: at.z < 0.9 && ticks % 40 < 20,
                ..STILL
            }
        });
        assert!(game.at(0).z > 0.9, "{}", game.at(0));
        assert_nobody_is_inside(&game, "on it");
    }
}

#[test]
fn what_is_thrown_turns_and_what_is_set_down_stands() {
    let map = "spawn at -3 0 0 facing 0
        entity pushable name can turns true carry true
        box min -2 -0.2 0 max -1.6 0.2 0.4 texture a entity can";
    for throws in [false, true] {
        let mut game = Game::new(Network::default(), 1, map, true);
        let look = Command {
            pitch: -0.7,
            ..STILL
        };
        game.run(0.2, |_| look);
        game.run(0.2, |_| Command {
            use_key: true,
            ..look
        });
        game.run(0.5, |_| look);
        let carried = |game: &Game| {
            let body = *game.world().body(game.id("can")).unwrap();
            body.carried_by.is_some()
        };
        assert!(carried(&game));
        assert!(!game.pose("can").is_turned());
        if throws {
            game.players[0].hold(&["throw"]);
            game.run(0.2, |_| STILL);
            game.players[0].hold(&[]);
        } else {
            game.run(0.2, |_| Command {
                use_key: true,
                ..look
            });
        }
        assert!(!carried(&game));
        let (mut turned, mut last) = (0.0f32, game.pose("can"));
        for _ in 0..360 {
            game.step(|_| STILL);
            turned += last.turn().angle_between(game.pose("can").turn());
            last = game.pose("can");
        }
        let middle = game.middle("can");
        assert_eq!(turned > FRAC_PI_2, throws, "{turned}");
        assert_eq!(middle.x > 1.0, throws, "{middle}");
        assert!(
            game.rests("can") && (middle.z - 0.2).abs() < 0.01,
            "{middle}"
        );
    }
}

#[test]
fn a_saved_game_goes_on_in_the_middle_of_a_fall() {
    let map = STAIRS
        .replace("-4.6 -0.4 2", "-3.6 -0.4 2")
        .replace("-3.8 0.4 2.8", "-2.8 0.4 2.8");
    let map = map
        .replace("box min -3.6", "box min -3.3")
        .replace("max -2.8", "max -2.5");
    let mut first = Game::new(Network::default(), 0, &map, true);
    first.run(0.7, |_| STILL);
    let before = (
        first.pose("crate"),
        first.world().body(first.id("crate")).unwrap().free,
    );
    assert!(
        before.0.is_turned() && before.1.unwrap().spin.length() > 0.5,
        "{before:?}"
    );
    let saved = first.server.save().unwrap();
    let mut second = Game::new(Network::default(), 0, &map, true);
    // The one of `new` may have run already.
    second.server.restore(&saved).unwrap();
    for tick in 0..20 {
        first.step(|_| STILL);
        second.step(|_| STILL);
        let apart = first.middle("crate").distance(second.middle("crate"));
        assert!(apart < 0.05, "{apart} after {tick}");
    }
    second.run(5.0, |_| STILL);
    assert!(second.rests("crate"));
    // At rest it stays exactly there.
    let rest = second.pose("crate");
    let saved = second.server.save().unwrap();
    let mut third = Game::new(Network::default(), 0, &map, true);
    third.server.restore(&saved).unwrap();
    third.run(2.0, |_| STILL);
    assert!(third.rests("crate"));
    assert!(
        third.middle("crate").distance(second.middle("crate")) < 0.003,
        "{rest:?}"
    );
    // A program without a simulation lets it stand.
    let mut upright = Game::new(Network::default(), 0, &map, false);
    upright.server.restore(&saved).unwrap();
    upright.run(1.0, |_| STILL);
    assert!(!upright.pose("crate").is_turned());
}

#[test]
fn a_lift_carries_it_with_its_load_and_a_door_without_room_goes_back() {
    let map = "spawn at -8 0 0
        entity lift name lift move \"0 0 2\" wait -1
        box min -1 -1 -0.99 max 2 2 0.01 texture a entity lift
        entity pushable name a turns true
        box min 0 0 0.02 max 1 1 1.02 texture a entity a
        entity pushable name b
        box min 0 0 1.04 max 1 1 2.04 texture a entity b
        entity trigger min \"-9 -1 0\" max \"-7 1 2\" target lift delay 2
        entity door name door move \"0 5 0\" wait -1 speed 1
        box min 4 -6 0 max 5 -5 2 texture a entity door
        box min 4 0 0 max 5 1 2 texture a
        entity trigger min \"-9 -1 0\" max \"-7 1 2\" target door
        entity pushable name c turns true
        box min 4 -2 0 max 4.8 -1.2 0.8 texture a entity c";
    let mut game = Game::new(Network::default(), 1, map, true);
    let mut furthest = 0.0f32;
    for _ in 0..600 {
        game.step(|_| STILL);
        furthest = furthest.max(game.pose("door").place().y);
        let c = game.middle("c");
        assert!((c.z - 0.4).abs() < 0.1 && c.y < 0.0, "{c}");
    }
    // The door has no room for it in front of the wall, and goes back.
    assert!((4.0..4.5).contains(&furthest), "{furthest}");
    assert!(game.pose("door").place().y < 0.1, "{:?}", game.pose("door"));
    let (a, b) = (game.middle("a"), game.middle("b"));
    assert!(
        (a.z - 2.51).abs() < 0.03 && (b.z - 3.51).abs() < 0.06,
        "{a} {b}"
    );
    assert!(game.rests("a"));
}

#[test]
fn it_floats_or_sinks_and_rests() {
    let map = "spawn at -8 -8 0
        water min 0 -4 0 max 8 4 3 texture a
        entity pushable name wood turns true
        box min 2 0 1 max 2.8 0.8 1.8 texture a entity wood
        entity pushable name stone turns true floats false
        box min 5 0 2 max 5.8 0.8 2.8 texture a entity stone";
    let mut game = Game::new(Network::default(), 0, map, true);
    game.run(12.0, |_| STILL);
    assert!((game.middle("wood").z - 3.0).abs() < 0.1);
    assert!((game.middle("stone").z - 0.4).abs() < 0.02);
    assert!(game.rests("wood") && game.rests("stone"));
}

#[test]
fn a_wind_that_begins_moves_what_rests() {
    let map = "spawn at -8 -8 0
        entity flow name wind on false settle 0.5
        force min 0 -9 0 max 8 9 3 push 0 30 0 switch wind
        entity trigger min \"-9 -9 0\" max \"-7 -7 1\" target wind delay 6
        entity pushable name thing turns true
        box min 2 -4 0.02 max 2.8 -3.2 0.82 texture a entity thing";
    let mut game = Game::new(Network::default(), 1, map, true);
    game.run(4.0, |_| STILL);
    assert!(game.rests("thing"));
    let before = game.middle("thing");
    game.run(4.0, |_| STILL);
    assert!(game.middle("thing").y > before.y + 2.0, "{before}");
}

#[test]
fn a_post_tips_over_when_it_is_pushed() {
    let map = "spawn at -6 0 0 facing 0
        entity pushable name post turns true
        box min -2 -0.3 0 max -1.5 0.3 1.9 texture a entity post";
    let mut game = Game::new(Network::default(), 1, map, true);
    for tick in 0..120 {
        game.step(|_| walk(0.0));
        assert_nobody_is_inside(&game, &format!("after {tick}"));
    }
    game.run(3.0, |_| STILL);
    assert!(game.middle("post").z < 0.4, "{}", game.middle("post"));
    assert!(game.rests("post"));
}

/// Something that has fallen on its side.
const TIPPED: &str = "spawn at -8 -8 0
    box min -2 -2 0 max 0 2 1 texture a
    entity pushable name thing turns true
    box min -0.45 -0.5 1.02 max 0.55 0.5 2.52 texture a entity thing";

#[test]
fn logic_can_still_put_hide_and_break_it() {
    let tipped = |how: &str| {
        let map = format!("{TIPPED}\nentity trick how {how}");
        let mut game = Game::new(Network::default(), 1, &map, true);
        game.run(0.9, |_| STILL);
        assert!(game.pose("thing").is_turned());
        game
    };
    let mut put = tipped("put");
    let turn = put.pose("thing").turn();
    put.run(0.2, |_| STILL);
    let pose = put.pose("thing");
    assert!(
        pose.place().distance(Vec3::new(5.0, 0.0, 2.0)) < 0.3,
        "{pose:?}"
    );
    assert!(pose.turn().angle_between(turn) < 0.5);
    put.run(5.0, |_| STILL);
    assert!(put.rests("thing") && put.middle("thing").z < 1.0);

    let mut hidden = tipped("hide");
    hidden.run(0.5, |_| STILL);
    let gone = hidden.pose("thing");
    assert!(hidden.players[0].movers(hidden.now)[0].is_gone());
    hidden.run(0.4, |_| STILL);
    assert_eq!(hidden.pose("thing"), gone);
    hidden.run(4.0, |_| STILL);
    assert!(hidden.rests("thing"));
    assert_eq!(
        hidden.players[0].movers(hidden.now)[0],
        hidden.pose("thing")
    );

    let mut stands = tipped("stand");
    stands.run(3.0, |_| STILL);
    assert!(!stands.pose("thing").is_turned());

    let mut broken = tipped("shatter");
    broken.players[0].take_breaks();
    broken.run(1.0, |_| STILL);
    let breaks = broken.players[0].take_breaks();
    assert!(
        breaks.len() == 1 && breaks[0].pose.is_turned(),
        "{breaks:?}"
    );
}

#[test]
fn what_is_told_to_stand_gets_out_of_the_floor_and_walls() {
    // A post that lies, and a board on its edge beside a wall that stands.
    for (shape, wall, height) in [
        ("min -0.3 -0.3 0 max 0.3 0.3 1.9", 3.0, 0.95),
        ("min -0.5 -0.5 0 max 0.5 0.5 0.1", 0.07, 0.05),
    ] {
        let map = format!(
            "spawn at -8 -8 0
            box min -5 {wall} 0 max 5 9 3 texture a
            entity pushable name thing turns true
            box {shape} texture a entity thing
            entity trick how lie"
        );
        let mut game = Game::new(Network::default(), 0, &map, true);
        game.run(1.9, |_| STILL);
        let lies = game.middle("thing");
        assert!(flat(game.pose("thing")) > 0.99 && (lies.z - height).abs() > 0.4);
        game.run(1.0, |_| STILL);
        let stands = game.middle("thing");
        assert!(!game.pose("thing").is_turned());
        assert!((stands.z - height).abs() < 0.01, "{lies} {stands}");
        let world = game.world();
        let space = world.bounds(game.id("thing")).unwrap();
        assert!(space.max.y < wall + 0.001, "{space:?}");
    }
}

#[test]
fn a_saved_player_a_little_inside_it_does_not_make_it_disappear() {
    let map = "spawn at -3 0 0
        entity pushable name thing turns true
        box min -1 -1 0 max 1 1 1 texture a entity thing";
    let mut game = Game::new(Network::default(), 1, map, true);
    game.run(2.0, |_| STILL);
    let mut saved = game.server.save().unwrap();
    // Where the player is, after the version and the number of players.
    let inside = game
        .at(0)
        .with_x(-1.0 - physics_api::PLAYER_WIDTH / 2.0 + 0.01);
    saved[8..12].copy_from_slice(&inside.x.to_le_bytes());
    let mut again = Game::new(Network::default(), 0, map, true);
    again.server.restore(&saved).unwrap();
    again.join();
    assert!((again.at(0).x - inside.x).abs() < 0.02);
    let world = again.world();
    assert!(world.body(again.id("thing")).unwrap().is_there);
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

    /// With ramps, a train, and things of which most turn.
    fn room(&mut self) -> String {
        let mut map = String::from("spawn at -9 -9 0\nspawn at 9 9 0\n");
        for i in 0..14 {
            let [x, y] = [(); 2].map(|()| self.between(-7.0, 5.5));
            let (size, height) = (self.between(0.3, 1.5), self.between(0.3, 1.5));
            let z = self.between(0.0, 3.0);
            let shape = format!(
                "min {x} {y} {z} max {} {} {}",
                x + size,
                y + size,
                z + height
            );
            map += &match i {
                0 => format!("box {shape} texture a turn 20\n"),
                1 | 2 => format!("wedge {shape} texture a rises +x\n"),
                3 => format!(
                    "entity train name t first s speed 2 runs true
                    entity stop name s move \"0 0 0\" next u
                    entity stop name u move \"3 2 1\" next s
                    box {shape} texture a entity t\n"
                ),
                _ => format!(
                    "entity pushable name p{i} carry {} turns {}
                    box {shape} texture a entity p{i}\n",
                    size < 0.8 && height < 0.8,
                    i != 4
                ),
            };
        }
        map
    }

    fn command(&mut self) -> Command {
        Command {
            forward: 127,
            yaw: self.between(-PI, PI),
            pitch: self.between(-0.8, 0.5),
            jump: self.between(0.0, 1.0) < 0.3,
            use_key: self.between(0.0, 1.0) < 0.5,
            ..STILL
        }
    }
}

#[test]
fn nothing_leaves_random_rooms_and_nobody_is_ever_inside() {
    let mut dice = Dice(7);
    for room in 0..12 {
        let map = dice.room();
        let mut game = Game::new(Network::default(), 2, &map, true);
        let mut commands = [STILL; 2];
        for tick in 0..900 {
            if tick % 25 == 0 {
                for (command, player) in commands.iter_mut().zip(&mut game.players) {
                    *command = dice.command();
                    let throws = dice.between(0.0, 1.0) < 0.2;
                    player.hold(if throws { &["throw"] } else { &[] });
                }
            }
            let mut next = commands.into_iter();
            game.step(|_| next.next().unwrap());
            let when = format!("in room {room} after {tick}");
            for id in game.world().ids() {
                let Ok(body) = game.world().body(id) else {
                    continue;
                };
                if body.free.is_none() || !body.is_there {
                    continue;
                }
                let Bounds { min, max } = body.bounds;
                let at = game.world().pose(id).unwrap().apply((min + max) / 2.0);
                let is_in = at.truncate().abs().max_element() < 10.0 && at.z > 0.0;
                assert!(is_in, "{when}: {at}");
            }
            assert_nobody_is_inside(&game, &when);
            for player in 0..2 {
                let at = game.at(player);
                assert!(
                    at.truncate().abs().max_element() < 9.7 && at.z > -0.01,
                    "{when}: {at}"
                );
            }
        }
        // Everything comes to rest once the players do.
        commands = [STILL; 2];
        game.players.iter_mut().for_each(|player| player.hold(&[]));
        game.run(8.0, |_| commands[0]);
        for id in game.world().ids() {
            if let Ok(body) = game.world().body(id)
                && let Some(free) = body.free.filter(|_| body.is_there)
            {
                assert!(free.rests, "something in room {room} still moves: {free:?}");
            }
        }
    }
}
