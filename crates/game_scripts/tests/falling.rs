// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where players who have fallen stand up, and what scripts hear of it.

mod common;

use common::LONG;
use game_scripts::Times;
use glam::Vec3;
use physics_api::{PLAYER_WIDTH, PlayerState};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;
use world::{EntityTypes, Player, PlayerId, World};

const PLAYER: PlayerId = PlayerId::from_bits(1);

/// A floor with a thin wall, a low table, a slope and a block that is too low to stand under.
const MAP: &str = "isotope-map 1
spawn at 0 0 0
box min -20 -20 -1 max 20 20 0 texture a
box min 1 -20 0 max 1.1 20 4 texture a
box min -6 -1 0.5 max -4 1 0.6 texture a
wedge min -12 -3 0 max -8 3 4 rises +x texture a
box min -3 10 1 max 3 16 2 texture a";

fn world(types: EntityTypes) -> World {
    let mut world = World::new(types, Duration::from_millis(16));
    let map = map_text::parse(MAP.as_bytes()).unwrap();
    let physics = (physics_classic::BACKEND.create)(&map);
    world.set_physics(Rc::new(RefCell::new(physics)));
    let state = PlayerState::at(Vec3::new(0.0, -10.0, 0.0));
    world.set_players(vec![Player::new(PLAYER, state, Vec3::X)]);
    world.set_falling(true);
    world
}

/// Where someone stands up whose middle is here.
fn rise(x: f32, y: f32, z: f32) -> Option<Vec3> {
    let mut world = world(EntityTypes::default());
    world.set_fallen([(PLAYER, Vec3::new(x, y, z))].into());
    let stands = world.rise(PLAYER);
    assert_eq!(world.fallen(PLAYER).is_none(), stands);
    stands.then(|| world.player(PLAYER).unwrap().state.position)
}

#[test]
fn who_has_fallen_stands_up_on_the_floor_right_there() {
    let feet = rise(0.0, 0.0, 0.2).unwrap();
    assert!(feet.distance(Vec3::ZERO) < 0.02, "{feet}");
    // In the air, they stay there.
    let feet = rise(0.0, 0.0, 3.0).unwrap();
    assert!((2.0..2.2).contains(&feet.z), "{feet}");
}

#[test]
fn nobody_stands_up_behind_a_wall_or_on_a_table_that_they_lie_under() {
    let feet = rise(0.9, 0.0, 0.2).unwrap();
    assert!(feet.x <= 1.0 - PLAYER_WIDTH / 2.0, "{feet}");
    let feet = rise(1.2, 0.0, 0.2).unwrap();
    assert!(feet.x >= 1.1 + PLAYER_WIDTH / 2.0, "{feet}");
    let feet = rise(-5.9, 0.0, 0.2).unwrap();
    assert!(feet.z < 0.1 && feet.x < -6.0, "{feet}");
}

#[test]
fn who_lies_on_a_slope_stands_up_there() {
    let feet = rise(-10.0, 0.0, 2.2).unwrap();
    assert!(feet.truncate().length() > 9.5 && feet.z > 1.5, "{feet}");
}

#[test]
fn without_room_they_stay_on_the_floor() {
    assert_eq!(rise(0.0, 13.0, 0.2), None);
}

#[test]
fn a_script_can_ask_right_after_it_lets_someone_fall() {
    let script = "entity_type('test', 'x')
        state('result', '', 'x')
        function tick(self)
            local player = players()[1]
            local before = player_fallen(player)
            local fell = player_fall(player)
            local middle = player_fallen(player)
            local stands = player_rise(player)
            local _, seconds = pcall(player_leave_body, player, 601)
            local _, push = pcall(player_fall, player, vector.create(0, 0, 1001))
            set(self, 'result', `{before} {fell} {middle ~= nil} {stands} {player_fallen(player)} \
{player_rise(player)} {player_leave_body(player, 600)} {seconds} {push}`)
        end";
    let times = Times {
        step: LONG,
        call: LONG,
    };
    let (types, errors) = common::types(&[("test.luau", script)], times);
    assert!(errors.is_empty(), "{errors:?}");
    let mut world = world(types);
    let id = world.create("test").unwrap();
    world.step();
    let result: String = world.get(id, "result").unwrap();
    let start = "nil true true true nil false true ";
    assert!(result.starts_with(start), "{result}");
    assert!(result.contains("from 0 to 600"), "{result}");
    assert!(result.contains("1000 metres per second"), "{result}");

    // A game without the module.
    world.set_falling(false);
    world.step();
    let result: String = world.get(id, "result").unwrap();
    let start = "nil false false false nil false false ";
    assert!(result.starts_with(start), "{result}");
}
