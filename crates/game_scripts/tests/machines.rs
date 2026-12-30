// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The gates, lifts and fragile things of `examples/crossfire` do what they should,
//! also if their script was stopped in the middle.

mod common;

use common::log::logged;
use game_scripts::Times;
use physics_api::PlayerState;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;
use world::{EntityId, Player, PlayerId, SharedPhysics, Vec3, World};

const GATE: &str = include_str!("../../../examples/crossfire/scripts/gate.luau");
const FRAGILE: &str = include_str!("../../../examples/crossfire/scripts/fragile.luau");
const LIFT: &str = include_str!("../../../examples/crossfire/scripts/elevator.luau");

const MAP: &str = "isotope-map 1
spawn at 0 0 0
box min -9 -9 -1 max 9 9 0 texture a
entity gate name left move \"-1 0 0\" open true leaves right
box min 3 3 0 max 4 4 2 texture a entity left
entity gate name right move \"2 0 0\"
box min 4 3 0 max 5 4 2 texture a entity right
entity elevator name lift move \"0 0 3\"
box min -4 -4 0 max -2 -2 0.2 texture a entity lift";

struct Game {
    world: World,
    physics: SharedPhysics,
}

impl Game {
    fn new(gate: &str, lift: &str) -> Self {
        let times = Times {
            step: common::LONG,
            ..Times::default()
        };
        let (types, errors) = common::types(&[("gate.luau", gate), ("lift.luau", lift)], times);
        assert!(errors.is_empty(), "{errors:?}");
        let map = map_text::parse(MAP.as_bytes()).unwrap();
        let mut world = World::new(types, Duration::from_secs(1) / 60);
        assert_eq!(game_server::create_entities(&mut world, &map).total, 0);
        let physics = Rc::new(RefCell::new((physics_classic::BACKEND.create)(&map)));
        world.set_physics(physics.clone());
        Self { world, physics }
    }

    fn play(&mut self, seconds: f32) {
        for _ in 0..(seconds * 60.0) as u32 {
            self.world.step();
            for name in ["left", "right", "lift"] {
                let id = self.find(name);
                let tick = self.world.tick();
                let body = self.world.body_mut(id).unwrap();
                body.blocked = false;
                let place = body.motion.at(tick);
                let mover = body.mover;
                self.physics.borrow_mut().place_mover(mover, place);
            }
        }
    }

    fn block(&mut self, name: &str) {
        let (id, tick) = (self.find(name), self.world.tick());
        let body = self.world.body_mut(id).unwrap();
        body.motion = physics_api::Motion::still(body.motion.at(tick));
        body.blocked = true;
    }

    fn find(&self, name: &str) -> EntityId {
        self.world.find(name).next().unwrap()
    }

    fn activate(&mut self, name: &str) {
        self.world.activate(self.find(name)).unwrap();
    }

    fn offset(&self, name: &str) -> Vec3 {
        let body = self.world.body(self.find(name)).unwrap();
        body.motion.at(self.world.tick())
    }

    /// Whether both leaves are where they are if the gate is open or closed.
    fn assert_gate(&self, stage: &str) {
        let open = f32::from(stage == "open");
        let offsets = ["left", "right"].map(|name| self.offset(name).x);
        assert_eq!(offsets, [-open, 2.0 * open]);
        let left = self.find("left");
        assert_eq!(self.world.get::<&str>(left, "stage").unwrap(), stage);
    }

    fn assert_lift(&self, is_up: bool) {
        assert_eq!(self.offset("lift"), Vec3::Z * if is_up { 3.0 } else { 0.0 });
    }

    /// Someone who stands still at this height above the lift.
    fn stand_on_lift(&mut self, height: f32) {
        let mut state = PlayerState::at(Vec3::new(-3.0, -3.0, height));
        state.on_ground = true;
        let player = Player::new(PlayerId::from_bits(1), state, Vec3::X);
        self.world.set_players(vec![player]);
    }
}

/// The same script, but the first call of this function never ends.
fn stuck_once(script: &str, function: &str) -> String {
    let (start, rest) = script.split_once("\nfunction ").unwrap();
    let rest = format!("\nfunction {rest}");
    let head = format!("\nfunction {function}(self)\n");
    assert!(rest.contains(&head), "{function}");
    let stuck = format!(
        "{head}if get(self, 'stuck') then set(self, 'stuck', false) while true do end end\n"
    );
    let rest = rest.replace(&head, &stuck);
    format!("{start}\nstate('stuck', true, 'For the test')\n{rest}")
}

/// Everything that can happen to them.
fn check(gate: &str, lift: &str) {
    let mut game = Game::new(gate, lift);
    game.play(0.5);
    game.assert_gate("open");
    game.assert_lift(false);
    for stage in ["closed", "open"] {
        game.activate("right");
        game.play(3.0);
        game.assert_gate(stage);
    }
    // Something is in the way of one leaf.
    game.activate("left");
    game.play(0.3);
    game.block("right");
    game.play(3.0);
    game.assert_gate("open");
    let left = game.find("left");
    // As a script of another type does it.
    game.world.set(left, "locked", true).unwrap();
    game.world.mark_changed(left).unwrap();
    game.play(3.0);
    game.assert_gate("closed");
    game.activate("left");
    game.play(3.0);
    game.assert_gate("closed");
    game.world.set(left, "locked", false).unwrap();
    game.world.set(left, "open_after", 1.0).unwrap();
    game.world.mark_changed(left).unwrap();
    game.play(4.0);
    game.assert_gate("open");

    for is_up in [true, false] {
        game.activate("lift");
        game.play(3.0);
        game.assert_lift(is_up);
    }
    game.activate("lift");
    game.play(1.0);
    game.block("lift");
    game.play(3.0);
    game.assert_lift(false);
    // It leaves with whoever steps on and stays, once.
    game.stand_on_lift(0.2);
    game.play(0.5);
    game.world.set_players(Vec::new());
    game.play(3.0);
    game.assert_lift(false);
    game.stand_on_lift(0.2);
    game.play(4.0);
    game.assert_lift(true);
    game.stand_on_lift(3.2);
    game.play(4.0);
    game.assert_lift(false);
}

#[test]
fn gates_and_lifts_go_where_they_should() {
    let log = logged(|| check(GATE, LIFT));
    assert!(!log.contains("WARN"), "{log}");
}

#[test]
fn gates_and_lifts_recover_after_their_script_was_stopped() {
    let functions = [
        "started",
        "arrived",
        "activated",
        "blocked",
        "changed",
        "timer",
    ];
    for function in functions {
        println!("gate: {function}");
        let log = logged(|| check(&stuck_once(GATE, function), LIFT));
        assert!(log.contains("a script reached a limit"), "{log}");
    }
    for function in ["started", "stepped_on", "activated", "blocked", "timer"] {
        println!("lift: {function}");
        let log = logged(|| check(GATE, &stuck_once(LIFT, function)));
        assert!(log.contains("a script reached a limit"), "{log}");
    }
}

/// A world with one fragile thing.
fn fragile(script: &str, properties: &str) -> (World, EntityId) {
    let times = Times {
        step: common::LONG,
        ..Times::default()
    };
    let (types, errors) = common::types(&[("fragile.luau", script)], times);
    assert!(errors.is_empty(), "{errors:?}");
    let map = format!(
        "isotope-map 1
spawn at 0 0 0
box min -9 -9 -1 max 9 9 0 texture a
entity fragile name pane {properties}
box min 3 3 0 max 4 4 2 texture a entity pane"
    );
    let map = map_text::parse(map.as_bytes()).unwrap();
    let mut world = World::new(types, Duration::from_secs(1) / 60);
    assert_eq!(game_server::create_entities(&mut world, &map).total, 0);
    let pane = world.find("pane").next().unwrap();
    (world, pane)
}

#[test]
fn something_fragile_comes_back_even_if_its_script_is_stopped() {
    let breaks = "\tshatter(self, true)\n";
    assert!(FRAGILE.contains(breaks));
    let stuck = format!(
        "{breaks}if get(self, 'stuck') then set(self, 'stuck', false) while true do end end\n"
    );
    let script = FRAGILE.replace(breaks, &stuck);
    let script = format!("{script}\nstate('stuck', true, 'For the test')");
    let (mut world, pane) = fragile(&script, "return_after 1");
    world.activate(pane).unwrap();
    let log = logged(|| world.step());
    assert!(log.contains("a script reached a limit"), "{log}");
    assert!(world.body(pane).unwrap().hidden);
    (0..120).for_each(|_| world.step());
    assert!(!world.body(pane).unwrap().hidden);
}

#[test]
fn something_fragile_with_a_negative_time_never_comes_back() {
    let (mut world, pane) = fragile(FRAGILE, "return_after -1");
    world.activate(pane).unwrap();
    let log = logged(|| (0..120).for_each(|_| world.step()));
    assert!(!log.contains("WARN"), "{log}");
    assert!(world.body(pane).unwrap().hidden);
}

#[test]
fn something_fragile_breaks_after_enough_uses() {
    // How often it was used before, and whether the next use breaks it.
    for (uses, knocks, breaks) in [(3, 1, false), (3, 2, true), (3, 5, true), (0, -1, false)] {
        let (mut world, pane) = fragile(FRAGILE, &format!("uses {uses}"));
        world.set(pane, "knocks", f64::from(knocks)).unwrap();
        world.press(pane, PlayerId::from_bits(1)).unwrap();
        world.step();
        let hidden = world.body(pane).unwrap().hidden;
        assert_eq!(hidden, breaks, "{uses} {knocks}");
    }
}
