// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Properties of entities that players far away know, because their types share them.

use game_client::session::Session;
use game_client::views;
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use game_shared::protocol::MAX_SHARED_VALUES;
use glam::Vec3;
use isotope_game::local_server;
use net_memory::Network;
use physics_api::{Command, Motion};
use script_api::Languages;
use settings::Settings;
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use view_scripts::{Form, Times, ViewScripts};
use world::{EntityType, EntityTypes, Value, World};

const START: &str = "isotope-map 1\nbox min -9 -9 -1 max 9 9 0 texture a\nspawn at 0 0 0\n";

type Change = Box<dyn FnOnce(&mut World) + Send>;

struct Game {
    network: Network,
    server: Server,
    address: SocketAddr,
    map: String,
    now: Duration,
    players: Vec<Session>,
    /// For the next step of the world.
    changes: Arc<Mutex<Vec<Change>>>,
}

impl Game {
    /// Over a connection that loses many packets.
    fn new(entity_type: EntityType, entities: &str) -> Self {
        let network = Network::with_faults(Duration::from_millis(60), 20);
        let map = format!("{START}{entities}\nentity hand");
        let parsed = map_text::parse(map.as_bytes()).unwrap();
        let mut types = EntityTypes::default();
        types.register(entity_type).unwrap();
        let changes = Arc::new(Mutex::new(Vec::<Change>::new()));
        let todo = Arc::clone(&changes);
        let hand = EntityType::new("hand", "").logic(move |world, _| {
            for change in todo.lock().unwrap().drain(..) {
                change(world);
            }
            Ok(())
        });
        types.register(hand).unwrap();
        let physics = physics_classic::BACKEND;
        let (server, address) =
            local_server(&network, physics, types, "test", (parsed, 1), 4).unwrap();
        Self {
            network,
            server,
            address,
            map,
            now: Duration::ZERO,
            players: Vec::new(),
            changes,
        }
    }

    fn change(&self, change: impl FnOnce(&mut World) + Send + 'static) {
        self.changes.lock().unwrap().push(Box::new(change));
    }

    fn join(&mut self) {
        let map = self.map.clone();
        let load_map = move |_: &str| Ok((map_text::parse(map.as_bytes()).unwrap(), 1));
        let transport = Box::new(self.network.endpoint());
        let physics = physics_classic::BACKEND;
        let session = Session::new(transport, self.address, physics, Box::new(load_map));
        self.players.push(session.unwrap());
    }

    fn run(&mut self, ticks: u32) {
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        for _ in 0..ticks {
            self.now += tick;
            self.network.advance(tick);
            self.server.update(self.now);
            for player in &mut self.players {
                player.update(self.now, Command::default()).unwrap();
            }
        }
    }

    fn number(&self, player: usize, entity: &str, property: &str) -> Option<f64> {
        match self.players[player].shared(entity, property)? {
            Value::Number(number) => Some(*number),
            other => panic!("{other:?} is no number"),
        }
    }
}

/// Its charge is the tick, rounded down to a multiple of `every`, up to a last one.
fn generator() -> EntityType {
    EntityType::new("generator", "")
        .property("every", 1.0, "")
        .property("last", 1e9, "")
        .state("charge", -1.0, "")
        .state("place", Vec3::ZERO, "")
        .state("secret", 0.0, "")
        .shares("charge")
        .shares("place")
        .logic(|world, id| {
            let every: f64 = world.get(id, "every")?;
            let last: f64 = world.get(id, "last")?;
            let charge = (f64::from(world.tick()) / every).floor() * every;
            world.set(id, "charge", charge.min(last))
        })
}

#[test]
fn everyone_knows_what_is_shared_and_nothing_else() {
    let mut game = Game::new(
        generator(),
        "entity generator name fast\n\
         entity generator name slow every 60\n\
         entity generator name done last 90\n\
         entity generator name done last 5\n\
         entity generator name hidden last 7\n\
         box min 5 5 0 max 6 6 1 texture a entity hidden\n\
         entity generator",
    );
    game.change(|world| {
        let hidden = world.find("hidden").next().unwrap();
        world.body_mut(hidden).unwrap().hidden = true;
    });
    game.join();
    game.run(300);
    game.join();
    let mut late_by = [0.0f64; 2];
    for tick in 0..240 {
        game.run(1);
        if tick >= 60 {
            let now = f64::from(game.server.world().tick());
            for (player, late_by) in late_by.iter_mut().enumerate() {
                let seen = game.number(player, "fast", "charge").unwrap();
                *late_by = late_by.max(now - seen);
            }
        }
    }
    // The way takes 4 ticks, and a few snapshots in a row get lost.
    assert!(late_by.iter().all(|late| *late < 20.0), "{late_by:?}");
    // It stays what it is for a while, and arrives.
    while !game.server.world().tick().is_multiple_of(60) {
        game.run(1);
    }
    game.run(50);
    for player in 0..2 {
        let slow = f64::from(game.server.world().tick() / 60 * 60);
        assert_eq!(game.number(player, "slow", "charge"), Some(slow));
        // Of two with the same name, the first one counts.
        assert_eq!(game.number(player, "done", "charge"), Some(90.0));
        assert_eq!(game.number(player, "hidden", "charge"), Some(7.0));
        let session = &game.players[player];
        assert_eq!(session.shared("slow", "place"), Some(&Vec3::ZERO.into()));
        assert_eq!(session.shared("slow", "secret"), None);
        assert_eq!(session.shared("", "charge"), None);
        assert_eq!(session.shared("none", "charge"), None);
    }
}

#[test]
fn a_value_that_changes_back_at_once_is_known_again() {
    let entity_type = EntityType::new("lamp", "")
        .state("on", false, "")
        .shares("on");
    let mut game = Game::new(entity_type, "entity lamp name lamp");
    game.join();
    game.run(60);
    let set = |game: &Game, on: bool| {
        game.change(move |world| {
            let lamp = world.find("lamp").next().unwrap();
            world.set(lamp, "on", on).unwrap();
        });
    };
    let on = |game: &Game| game.players[0].shared("lamp", "on") == Some(&true.into());
    let mut seen = 0;
    for round in 0..40 {
        assert!(!on(&game), "round {round}");
        set(&game, true);
        for _ in 0..2 + round % 7 {
            game.run(1);
            seen += u32::from(on(&game));
        }
        set(&game, false);
        for _ in 0..40 {
            game.run(1);
            seen += u32::from(on(&game));
        }
    }
    assert!(seen > 40, "it was only on for {seen} ticks");
}

#[test]
fn an_entity_that_takes_the_name_of_another_takes_its_place() {
    let mut game = Game::new(
        generator(),
        "entity generator name a last 1\nentity generator name b last 2",
    );
    game.join();
    game.run(60);
    let rename = |game: &mut Game, from: &'static str, to: &'static str| {
        game.change(move |world| {
            let id = world.find(from).next().unwrap();
            world.set_name(id, to).unwrap();
        });
        game.run(40);
    };
    rename(&mut game, "a", "c");
    assert_eq!(game.number(0, "a", "charge"), None);
    assert_eq!(game.number(0, "c", "charge"), Some(1.0));
    rename(&mut game, "b", "a");
    assert_eq!(game.number(0, "a", "charge"), Some(2.0));
    rename(&mut game, "a", "b");
    rename(&mut game, "c", "a");
    assert_eq!(game.number(0, "a", "charge"), Some(1.0));
}

#[test]
fn what_is_gone_makes_room_for_others() {
    const EACH: usize = 100;
    let entity_type = EntityType::new("wave", "").state("n", 0.0, "").shares("n");
    let mut game = Game::new(entity_type, "");
    game.join();
    game.run(60);
    let rounds = MAX_SHARED_VALUES / EACH + 2;
    for round in 0..rounds {
        game.change(move |world| {
            for i in 0..EACH {
                if round > 0 {
                    let old = world.find(&format!("{} {i}", round - 1)).next().unwrap();
                    world.remove(old).unwrap();
                }
                let id = world.create("wave").unwrap();
                world.set_name(id, &format!("{round} {i}")).unwrap();
                world.set(id, "n", i as f64).unwrap();
            }
        });
        game.run(60);
    }
    game.run(60);
    for i in 0..EACH {
        let last = format!("{} {i}", rounds - 1);
        assert_eq!(game.number(0, &last, "n"), Some(i as f64), "{last}");
        for gone in [0, rounds - 2] {
            assert_eq!(game.number(0, &format!("{gone} {i}"), "n"), None);
        }
    }
}

#[test]
fn an_entity_that_comes_back_at_once_is_known() {
    let mut game = Game::new(generator(), "entity generator name a last 0");
    game.join();
    game.run(60);
    for round in 1..40 {
        game.change(|world| {
            let id = world.find("a").next().unwrap();
            world.remove(id).unwrap();
        });
        game.run(1 + round % 9);
        game.change(move |world| {
            let id = world.create("generator").unwrap();
            world.set_name(id, "a").unwrap();
            world.set(id, "last", f64::from(round)).unwrap();
        });
        game.run(40);
        assert_eq!(game.number(0, "a", "charge"), Some(round.into()));
    }
}

#[test]
fn a_text_that_gets_too_long_is_gone_until_it_is_shorter() {
    let entity_type = EntityType::new("sign", "").state("text", "short", "");
    let mut game = Game::new(entity_type.shares("text"), "entity sign name sign");
    game.join();
    for (length, is_known) in [(5, true), (129, false), (128, true)] {
        game.change(move |world| {
            let sign = world.find("sign").next().unwrap();
            world.set(sign, "text", "x".repeat(length)).unwrap();
        });
        game.run(60);
        let expected = is_known.then(|| Value::Text("x".repeat(length)));
        assert_eq!(game.players[0].shared("sign", "text"), expected.as_ref());
    }
}

#[test]
fn values_and_movers_that_always_change_leave_room_for_each_other() {
    const COUNT: usize = 100;
    let entity_type = EntityType::new("busy", "")
        .state("step", 0.0, "")
        .state("text", "", "")
        .shares("step")
        .shares("text")
        .logic(|world, id| {
            let tick = world.tick();
            if let Ok(body) = world.body_mut(id) {
                body.motion = Motion::still(Vec3::Z * (tick as f32 / 100.0));
            }
            world.set(id, "step", f64::from(tick))?;
            world.set(id, "text", format!("{tick:0128}"))
        });
    let entity = |i| {
        let x = i as f32 * 0.1;
        format!(
            "entity busy name b{i}\nbox min {x} 5 0 max {} 6 1 texture a entity b{i}\n",
            x + 0.05
        )
    };
    let mut game = Game::new(entity_type, &(0..COUNT).map(entity).collect::<String>());
    game.join();
    // It takes 110 ticks to tell all values, and what gets lost waits for the next turn.
    game.run(900);
    let now = f64::from(game.server.world().tick());
    let movers = game.players[0].movers(game.now);
    for (i, mover) in movers.iter().enumerate().take(COUNT) {
        let name = format!("b{i}");
        let late = now - game.number(0, &name, "step").unwrap();
        assert!(late < 500.0, "{name} is {late} ticks late");
        let text = game.players[0].shared(&name, "text");
        let Some(Value::Text(text)) = text else {
            panic!("{name} has no text");
        };
        let late = now - text.parse::<f64>().unwrap();
        assert!(late < 500.0, "the text of {name} is {late} ticks late");
        let late = now - f64::from(mover.place().z * 100.0);
        assert!(late < 60.0, "the mover {name} is {late} ticks late");
    }
}

#[test]
fn a_view_script_shows_a_shared_value() {
    let mut game = Game::new(generator(), "entity generator name main last 42");
    game.join();
    let mut registry = modules::assemble(&[&script_luau::LuauModule]).unwrap();
    let source = "function draw()
        draw_text('top', `{shared_value('main', 'charge')} {shared_value('main', 'secret')}`)
    end";
    let long = Duration::from_secs(20);
    let times = Times {
        step: long,
        call: long,
    };
    let files = vec![("charge.luau".into(), source.into())];
    let (mut scripts, mistakes) = ViewScripts::new(files, registry.slot::<Languages>(), times);
    assert!(mistakes.is_empty(), "{mistakes:?}");
    game.run(120);
    let settings = Settings::new(Default::default());
    let known = views::known(
        &game.players[0],
        None,
        BTreeMap::new(),
        &settings,
        &Arc::default(),
        view_scripts::Screen::default(),
    );
    scripts.run(known.unwrap(), Duration::ZERO);
    let shapes: Vec<_> = scripts.shapes().collect();
    let [shape] = shapes[..] else {
        panic!("{shapes:?}");
    };
    assert!(matches!(&shape.form, Form::Text { text, .. } if text.as_str() == "42 nil"));
}
