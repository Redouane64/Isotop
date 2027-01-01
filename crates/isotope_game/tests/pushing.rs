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
use paths::Paths;
use physics_api::{Command, Motion, PlayerState};
use std::cell::RefCell;
use std::f32::consts::{FRAC_PI_2, PI};
use std::rc::Rc;
use std::time::Duration;
use world::{EntityType, EntityTypes, Player, PlayerId, World};

const STILL: Command = Command {
    forward: 0,
    side: 0,
    yaw: 0.0,
    pitch: 0.0,
    jump: false,
    duck: false,
    use_key: false,
};
const DELAY: Duration = Duration::from_millis(100);

/// The entity types `alarm`, which lets nothing sleep, and `trick`, which goes away
/// all at once after two seconds.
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
        let alarm = EntityType::new("alarm", "").logic(|world, _| {
            let ids: Vec<_> = world.ids().collect();
            ids.into_iter().try_for_each(|id| world.mark_changed(id))
        });
        let trick = EntityType::new("trick", "").property("how", "", "");
        let trick = trick.logic(|world, id| {
            if world.steps() != u64::from(2 * TICKS_PER_SECOND) {
                return Ok(());
            }
            match world.get(id, "how")? {
                "jump" => world.body_mut(id)?.jump(Vec3::X * 3.0),
                "hide" => world.body_mut(id)?.hidden = true,
                _ => world.remove(id)?,
            }
            Ok(())
        });
        let types = registry.slot::<EntityTypes>();
        types.register(alarm)?;
        types.register(trick)?;
        Ok(())
    }
}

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
        let modules: [&dyn modules::Module; 3] = [
            &mechanisms::MechanismsModule,
            &pushables::PushablesModule,
            &TestModule,
        ];
        let types = modules::assemble(&modules).unwrap().take().unwrap();
        let (mut server, address) =
            local_server(&network, physics, types, "test", (parsed(), 1), players).unwrap();
        server.set_actions(["kick", "throw"].map(String::from));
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

    /// Whether a player holds the key that throws, from now on.
    fn throw(&mut self, player: usize, throws: bool) {
        let actions: &[&str] = if throws { &["throw"] } else { &[] };
        self.players[player].hold(actions);
    }

    fn at(&self, player: usize) -> Vec3 {
        self.players[player].player().unwrap().position
    }

    /// How far something is from where the map puts it, for the server.
    fn moved(&self, name: &str) -> Vec3 {
        let world = self.server.world();
        let entity = world.find(name).next().unwrap();
        world.pose(entity).unwrap().place()
    }

    fn motion(&self, name: &str) -> Motion {
        let world = self.server.world();
        let entity = world.find(name).next().unwrap();
        world.body(entity).unwrap().motion
    }

    fn sleeps(&self, name: &str) -> bool {
        let world = self.server.world();
        let entity = world.find(name).next().unwrap();
        world.get::<f64>(entity, "rest") == Ok(2.0)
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
        let thingat = game.moved("crate");
        assert!((5.0..5.86).contains(&thingat.x), "{thingat}");
        assert!(thingat.y.abs() < 0.01, "{thingat}");
        game.run(4.0, |_, _| STILL);
        let thingat = game.moved("crate");
        assert!((thingat.z - 2.01).abs() < 0.01, "{thingat}");
        assert!((game.at(0).z - 2.01).abs() < 0.02, "{}", game.at(0));
        let seen = game.players[0].movers(game.now)[0].place();
        assert!(seen.distance(thingat) < 0.01, "{seen} {thingat}");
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
        assert_eq!(motion.time(), None);
        let place = motion.at(0, &Paths::default()).place();
        assert!((place.z + fall).abs() < 0.01, "{motion:?}");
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
        let [a, b] = [0, 1].map(|i| game.players[i].movers(game.now)[0].place());
        apart = apart.max(a.distance(b));
    }
    let pushed = game.moved("crate");
    assert!(pushed.x > 4.0 && pushed.y.abs() < 0.01, "{pushed}");
    // Two are faster than one, so 100 ms of delay are about half a metre.
    assert!(apart < 0.6, "{apart}");
    game.run(1.0, |_, _| STILL);
    let rest = game.moved("crate");
    for player in &game.players {
        assert!(player.movers(game.now)[0].place().distance(rest) < 0.001);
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
        let turned = game.players[0].movers(game.now)[0].place() + start;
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
        game.throw(0, true);
        game.run(1.5, |_, _| Command {
            yaw: -FRAC_PI_2,
            pitch: 0.4,
            ..STILL
        });
        let thrown = game.moved("can");
        assert!(thrown.y < set_down.y - 4.0, "{thrown} {set_down}");
        assert!(thrown.z.abs() < 0.01, "{thrown}");
        let seen = game.players[0].movers(game.now)[0].place();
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

#[test]
fn forces_move_crates() {
    let map = "spawn at -8 0 0
        force min -5 -9 0 max 5 -7 0.2 carry 2 0 0
        entity pushable name carried
        box min -5 -8.5 0 max -4 -7.5 1 texture a entity carried
        force min -5 -5 0 max -4 -4 0.1 throw 4 0 10
        entity pushable name thrown
        box min -5 -5 0 max -4 -4 1 texture a entity thrown
        force min -5 2 0 max -3 4 4 push 0 0 30
        entity pushable name lifted
        box min -4.5 2.5 0 max -3.5 3.5 1 texture a entity lifted
        force min 2 2 0 max 9 4 4 push 0 0 20
        entity pushable name heavy
        box min 3 2.5 0 max 4 3.5 1 texture a entity heavy";
    let mut game = Game::new(Network::with_faults(DELAY, 10), 1, map);
    let mut highest = 0.0f32;
    for _ in 0..400 {
        game.step(|_, _| STILL);
        highest = highest.max(game.moved("lifted").z);
    }
    // It lies still behind the end of the conveyor.
    let carried = game.moved("carried");
    assert!(
        (9.0..10.5).contains(&carried.x) && carried.z.abs() < 0.01,
        "{carried}"
    );
    assert!(game.sleeps("carried") && game.sleeps("heavy"));
    // It flew before the player had joined.
    let thrown = game.moved("thrown");
    assert!(thrown.x > 3.0 && thrown.z.abs() < 0.01, "{thrown}");
    assert!(highest > 2.0, "{highest}");
    assert!(game.moved("heavy").length() < 0.01);
}

#[test]
fn a_wind_that_begins_wakes_crates_and_its_own_crate_stays() {
    let map = "spawn at -8 0 0
        entity trigger min \"-9 -1 0\" max \"-7 1 2\" target \"belt\" delay 3
        entity flow name belt on false
        force min -5 -9 0 max 5 -7 0.2 carry 2 0 0 switch belt
        entity pushable name carried
        box min -5 -8.5 0 max -4 -7.5 1 texture a entity carried
        water min -5 3 -1 max 9 9 0.9 texture a current 1 0 0 switch belt
        entity pushable name floats
        box min -4 5 0 max -3 6 1 texture a entity floats
        entity pushable name blower
        box min -4 0 0 max -3 1 1 texture a entity blower
        force min -4 -1 0 max 1 2 1 push 8 0 0 entity blower
        entity pushable name blown
        box min -2 0 0 max -1 1 1 texture a entity blown";
    let mut game = Game::new(Network::default(), 1, map);
    game.run(1.0, |_, _| STILL);
    assert!(game.sleeps("carried"));
    assert!(game.moved("carried").x == 0.0 && game.moved("floats").x == 0.0);
    game.run(6.0, |_, _| STILL);
    assert!(game.moved("carried").x > 5.0, "{}", game.moved("carried"));
    assert!(game.moved("floats").x > 2.0, "{}", game.moved("floats"));
    // Nothing blows itself away, but it does blow others out of its wind.
    assert!(game.moved("blower").x == 0.0 && game.sleeps("blower"));
    assert!(game.moved("blown").x > 1.9, "{}", game.moved("blown"));
}

#[test]
fn a_crate_leaves_a_fast_lift_on_a_jump_pad() {
    let map = "spawn at -8 0 0
        entity lift name lift move \"0 0 6\" speed 5
        entity trigger min \"-9 -1 0\" max \"-7 1 2\" target lift delay 1
        box min 0 0 0 max 2 2 0.5 texture a entity lift
        entity pushable name crate
        box min 0.5 0.5 0.5 max 1.5 1.5 1.5 texture a entity crate
        force min 0 0 2 max 2 2 9 throw 0 0 2
        entity pushable name down
        box min 4 4 0 max 5 5 1 texture a entity down
        force min 4 4 0 max 5 5 1 throw 0 0 -5";
    let mut game = Game::new(Network::default(), 1, map);
    let mut highest = 0.0f32;
    for _ in 0..240 {
        game.step(|_, _| STILL);
        highest = highest.max(game.moved("crate").z);
    }
    assert!(highest > 7.0, "{highest}");
    assert!(game.sleeps("down"));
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

/// For three players, with ramps, trains and things to push and carry.
fn random_room(dice: &mut Dice) -> String {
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
    map
}

impl Dice {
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

    fn throws(&mut self) -> bool {
        self.between(0.0, 1.0) < 0.2
    }
}

#[test]
fn nothing_is_pushed_through_a_wall_in_random_rooms() {
    let mut dice = Dice(42);
    let mut moved = 0.0;
    for room in 0..12 {
        let map = random_room(&mut dice);
        let mut game = Game::new(Network::default(), 3, &map);
        let mut commands = [STILL; 3];
        for tick in 0..900 {
            if tick % 25 == 0 {
                for (player, command) in commands.iter_mut().enumerate() {
                    *command = dice.command();
                    game.throw(player, dice.throws());
                }
            }
            game.step(|player, _| commands[player]);
            let world = game.server.world();
            for id in world.ids() {
                let Ok(body) = world.body(id) else { continue };
                if !body.loose || !body.is_there {
                    continue;
                }
                let place = world.pose(id).unwrap().place();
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
    let count = 7;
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
            let seen = player.movers(game.now)[mover].place();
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
    game.throw(0, true);
    game.run(3.0, |_, _| STILL);
    // It flies against the wall.
    let thrown = game.moved("can");
    assert!((12.0..12.61).contains(&thrown.x), "{thrown}");
}

#[test]
fn the_map_chooses_the_action_that_throws() {
    // The game has the first two of these actions.
    for (property, key, flies) in [
        ("", "throw", true),
        ("throw_action kick", "kick", true),
        ("throw_action kick", "throw", false),
        ("throw_action hurl", "throw", false),
        ("throw_action \"\"", "throw", false),
    ] {
        let map = format!(
            "spawn at -4 0 0 facing 0
            entity pushable name can carry true {property}
            box min -3 -0.2 0 max -2.6 0.2 0.8 texture a entity can"
        );
        let mut game = Game::new(Network::default(), 1, &map);
        let press = Command {
            use_key: true,
            ..STILL
        };
        game.run(0.2, |_, _| press);
        assert!(game.is_carried("can"));
        game.players[0].hold(&[key]);
        game.run(1.0, |_, _| STILL);
        assert_eq!(!game.is_carried("can"), flies, "{property}, {key}");
        // The use key lets go of it in any case.
        if !flies {
            game.run(0.2, |_, _| press);
            assert!(!game.is_carried("can"));
        }
    }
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

/// Waits until these sleep, and gives them time to move although they should not.
fn fall_asleep(game: &mut Game, names: &[&str]) {
    game.run(1.0, |_, _| STILL);
    for name in names {
        assert!(game.sleeps(name), "{name}");
    }
}

#[test]
fn a_sleeping_stack_falls_when_its_lowest_thingis_taken() {
    let map = "spawn at -3 0 0
        entity pushable name can carry true
        box min -2 -0.2 0 max -1.6 0.2 0.4 texture a entity can
        entity pushable name b
        box min -2 -0.2 0.4 max -1.6 0.2 0.8 texture a entity b
        entity pushable name c
        box min -2 -0.2 0.8 max -1.6 0.2 1.2 texture a entity c";
    let mut game = Game::new(Network::default(), 1, map);
    fall_asleep(&mut game, &["can", "b", "c"]);
    let look = Command {
        pitch: -0.95,
        ..STILL
    };
    game.run(0.2, |_, _| look);
    game.run(0.2, |_, _| Command {
        use_key: true,
        ..look
    });
    assert!(game.is_carried("can"));
    // Up and away, not into the others.
    game.run(1.0, |_, _| walk(PI));
    for name in ["b", "c"] {
        let z = game.moved(name).z;
        assert!((z + 0.4).abs() < 0.01, "{name}: {z}");
    }
    fall_asleep(&mut game, &["b", "c"]);
}

#[test]
fn a_sleeping_stack_comes_along_when_its_lowest_thingis_pulled() {
    let map = "spawn at -3 0 0
        entity pushable name a
        box min -2 -0.6 0 max -0.8 0.6 1 texture a entity a
        entity pushable name b
        box min -2 -0.6 1 max -0.8 0.6 2 texture a entity b
        entity pushable name wide
        box min -1 -0.6 2 max 1 0.6 2.5 texture a entity wide
        box min 0 -0.6 0 max 1 0.6 1.999 texture a";
    let mut game = Game::new(Network::default(), 1, map);
    fall_asleep(&mut game, &["a", "b", "wide"]);
    game.run(1.5, |_, _| Command {
        forward: -40,
        pitch: -0.8,
        use_key: true,
        ..STILL
    });
    let (a, b) = (game.moved("a"), game.moved("b"));
    assert!(a.x < -1.5, "{a}");
    assert!(a.distance(b) < 0.1, "{a} {b}");
    fall_asleep(&mut game, &["a", "b"]);
}

#[test]
fn a_sleeping_stack_falls_when_what_is_below_it_breaks() {
    let map = "spawn at -8 0 0
        entity breakable name base
        box min 0 0 0 max 1 1 1 texture a entity base
        entity trigger min \"-9 -1 0\" max \"-7 1 2\" target base delay 2
        entity pushable name a
        box min 0 0 1 max 1 1 2 texture a entity a
        entity pushable name b
        box min 0 0 2 max 1 1 3 texture a entity b";
    let mut game = Game::new(Network::default(), 1, map);
    game.run(0.5, |_, _| STILL);
    assert!(game.sleeps("a") && game.sleeps("b"));
    assert_eq!(game.moved("a"), Vec3::ZERO);
    game.run(2.5, |_, _| STILL);
    for name in ["a", "b"] {
        let z = game.moved(name).z;
        assert!((z + 1.0).abs() < 0.01, "{name}: {z}");
    }
}

/// Whether its logic runs before or after that of what lies on it.
#[test]
fn a_sleeping_thingfalls_when_what_is_below_it_goes_away_at_once() {
    for how in ["jump", "hide", "remove"] {
        let trick = format!(
            "entity trick name base how {how}
            box min 0 0 0 max 1 1 1 texture a entity base\n"
        );
        let thing = "entity pushable name a
            box min 0 0 1 max 1 1 2 texture a entity a\n";
        for map in [format!("{trick}{thing}"), format!("{thing}{trick}")] {
            let mut game = Game::new(Network::default(), 1, &format!("spawn at -8 0 0\n{map}"));
            game.run(0.5, |_, _| STILL);
            assert!(game.sleeps("a"));
            assert_eq!(game.moved("a"), Vec3::ZERO);
            game.run(2.0, |_, _| STILL);
            let z = game.moved("a").z;
            assert!((z + 1.0).abs() < 0.01, "{how}: {z}");
        }
        // It has only just come to rest when that happens.
        for height in 0..40 {
            let z = 34.0 + height as f32 * 0.2;
            let map = format!(
                "spawn at -8 0 0\n{trick}entity pushable name a
                box min 0 0 {z} max 1 1 {} texture a entity a",
                z + 1.0
            );
            let mut game = Game::new(Network::default(), 1, &map);
            game.run(3.0, |_, _| STILL);
            let at = game.moved("a").z + z;
            assert!(at.abs() < 0.01, "{how}: {at}");
        }
    }
}

#[test]
fn sleeping_stacks_stay_on_a_lift_and_on_a_door_that_opens() {
    // The door opens like a trapdoor that sinks into a shaft.
    let map = "spawn at -8 0 0
        entity trigger min \"-9 -1 0\" max \"-7 1 2\" target \"lift door\" delay 3
        entity lift name lift move \"0 0 2\" speed 1 wait 2
        box min 0 0 0 max 2 2 0.5 texture a entity lift
        entity pushable name a
        box min 0.5 0.5 0.5 max 1.5 1.5 1.5 texture a entity a
        entity pushable name b
        box min 0.5 0.5 1.5 max 1.5 1.5 2.5 texture a entity b
        entity door name door move \"0 0 -2\" speed 1 wait -1
        box min 4 0 2 max 6 2 2.5 texture a entity door
        entity pushable name c
        box min 4.5 0.5 2.5 max 5.5 1.5 3.5 texture a entity c";
    let mut game = Game::new(Network::default(), 1, map);
    let names = ["a", "b", "c"];
    fall_asleep(&mut game, &names);
    let (mut highest, mut apart) = (0.0f32, 0.0f32);
    for tick in 0..600 {
        game.step(|_, _| STILL);
        let [a, b, c] = names.map(|name| game.moved(name));
        let (lift, door) = (game.moved("lift"), game.moved("door"));
        highest = highest.max(b.z);
        apart = apart
            .max(a.distance(lift))
            .max(b.distance(lift))
            .max(c.distance(door));
        if tick == 599 {
            assert!((c.z + 2.0).abs() < 0.01, "{c}");
            assert!(b.length() < 0.01, "{b}");
        }
    }
    assert!((highest - 2.0).abs() < 0.03, "{highest}");
    assert!(apart < 0.08, "{apart}");
    fall_asleep(&mut game, &names);
}

#[test]
fn what_floats_sleeps_until_it_is_moved_or_free_to_rise() {
    let map = "spawn at -8 0 0
        water min 3 -9 0 max 9 -3 3 texture a
        entity pushable name wood
        box min 4 -8 2 max 5 -7 3 texture a entity wood
        entity train name train first one speed 1
        entity stop name one next two
        entity stop name two move \"2 0 0\"
        box min 3 -8 2 max 3.5 -7 4 texture a entity train
        entity pushable name held
        box min 7 -8 1 max 8 -7 2 texture a entity held
        entity door name lid move \"0 4 0\" speed 4 wait -1
        box min 6.5 -8.5 2 max 8.5 -6.5 2.2 texture a entity lid
        entity trigger min \"-9 -1 0\" max \"-7 1 2\" target \"train lid\" delay 6";
    let mut game = Game::new(Network::default(), 1, map);
    game.run(3.0, |_, _| STILL);
    fall_asleep(&mut game, &["wood"]);
    let before = (game.moved("wood"), game.moved("held"));
    assert!((before.0.z - 0.5).abs() < 0.03, "{before:?}");
    assert!(before.1.z.abs() < 0.01, "{before:?}");
    game.run(7.0, |_, _| STILL);
    let (wood, held) = (game.moved("wood"), game.moved("held"));
    assert!((wood.x - 1.5).abs() < 0.05, "{wood}");
    assert!((held.z - 1.5).abs() < 0.03, "{held}");
    fall_asleep(&mut game, &["wood", "held"]);
}

#[test]
fn sleeping_changes_nothing_in_random_rooms() {
    let mut dice = Dice(7);
    let mut slept = 0;
    for room in 0..5 {
        let map = random_room(&mut dice);
        let awake = format!("{map}entity alarm\n");
        let mut games = [&map, &awake].map(|map| Game::new(Network::default(), 3, map));
        let mut commands = [STILL; 3];
        for tick in 0..900 {
            if tick % 50 == 0 {
                // Most stand still for a while, so that something can sleep.
                for (player, command) in commands.iter_mut().enumerate() {
                    let (now, throws) = match dice.between(0.0, 1.0) < 0.5 {
                        true => (dice.command(), dice.throws()),
                        false => (STILL, false),
                    };
                    *command = now;
                    for game in &mut games {
                        game.throw(player, throws);
                    }
                }
            }
            let ends = games.each_mut().map(|game| {
                game.step(|player, _| commands[player]);
                let world = game.server.world();
                let bodies = world.ids().filter_map(|id| world.body(id).ok());
                bodies.map(|body| body.motion).collect::<Vec<_>>()
            });
            assert_eq!(ends[0], ends[1], "room {room}, tick {tick}");
            let asleep = games.each_ref().map(|game| {
                let names = (0..14).map(|i| format!("p{i}"));
                let world = game.server.world();
                let mut there = names.filter(|name| world.find(name).next().is_some());
                there.any(|name| game.sleeps(&name))
            });
            assert!(!asleep[1]);
            slept += u32::from(asleep[0]);
        }
    }
    assert!(slept > 1000, "{slept}");
}

#[test]
fn a_click_counts_however_short_it_is() {
    let map = "spawn at -4 0 0 facing 0
        entity pushable name can carry true throw 0.5
        box min -3 -0.2 0 max -2.6 0.2 0.8 texture a entity can";
    let look = Command {
        pitch: -0.8,
        ..STILL
    };
    let clicks = [false, true, false, false];
    for network in [Network::default(), Network::with_faults(DELAY, 30)] {
        let mut game = Game::new(network, 1, map);
        for round in 0..10 {
            game.run(0.5, |_, _| look);
            game.run(0.1, |_, _| Command {
                use_key: true,
                ..look
            });
            game.run(0.5, |_, _| look);
            assert!(game.is_carried("can"), "round {round}");
            // The server does not get around to it for some ticks, and then has
            // several commands at once.
            for throws in clicks {
                let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
                game.now += tick;
                game.network.advance(tick);
                game.throw(0, throws);
                game.players[0].update(game.now, look).unwrap();
            }
            game.run(0.5, |_, _| look);
            assert!(!game.is_carried("can"), "round {round}");
        }
    }
}

#[test]
fn what_hits_a_crate_as_it_is_picked_up_does_not_throw_it_later() {
    let modules: [&dyn modules::Module; 1] = [&pushables::PushablesModule];
    let types = modules::assemble(&modules).unwrap().take().unwrap();
    let mut world = World::new(types, Duration::from_secs(1) / TICKS_PER_SECOND);
    let map = b"isotope-map 1
        spawn at 0 0 0
        box min -9 -9 -1 max 9 9 0 texture a
        box min 1 -0.2 0 max 1.4 0.2 0.4 texture a entity crate
        entity pushable name crate carry true";
    let map = map_text::parse(map).unwrap();
    assert_eq!(game_server::create_entities(&mut world, &map).total, 0);
    let physics = (physics_classic::BACKEND.create)(&map);
    world.set_physics(Rc::new(RefCell::new(physics)));
    let holder = PlayerId::from_bits(1);
    let state = PlayerState::at(Vec3::ZERO);
    world.set_players(vec![Player::new(holder, state, Vec3::X)]);
    let thing = world.find("crate").next().unwrap();

    world.strike(thing, 10.0, Vec3::Y * 8.0, None);
    world.press(thing, holder).unwrap();
    world.step();
    assert_eq!(world.body(thing).unwrap().carried_by, Some(holder));
    world.press(thing, holder).unwrap();
    world.step();
    let body = world.body_mut(thing).unwrap();
    assert_eq!(body.carried_by, None);
    // As the server does.
    body.is_there = true;
    world.step();
    let velocity: Vec3 = world.get(thing, "velocity").unwrap();
    assert_eq!(velocity.y, 0.0);
}
