// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What scripts can ask about entities: who carries them, their type and their size.

mod common;

use common::LONG;
use game_scripts::Times;
use glam::Vec3;
use physics_api::PlayerState;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;
use world::{EntityId, Player, PlayerId, World};

const HOLDER: PlayerId = PlayerId::from_bits(1);
const OTHER: PlayerId = PlayerId::from_bits(2);

/// A floor with two small crates, one that slides away, and a door.
const MAP: &str = "isotope-map 1
spawn at 0 0 0
box min -9 -9 -1 max 9 9 0 texture a
entity pushable name first carry true
box min 1 -0.2 0 max 1.4 0.2 0.4 texture a entity first
entity pushable name second carry true
box min 1 2 0 max 1.5 2.25 0.75 texture a entity second
entity door name gate
box min 5 -1 0 max 5.2 1 2 texture a entity gate
entity test name test";

/// A world with the script of the type `test`, and its entity.
fn world(script: &str) -> (World, EntityId) {
    let times = Times {
        step: LONG,
        call: LONG,
    };
    let (types, errors) = common::types(&[("test.luau", script)], times);
    assert!(errors.is_empty(), "{errors:?}");
    let mut world = World::new(types, Duration::from_secs(1) / 60);
    let map = map_text::parse(MAP.as_bytes()).unwrap();
    assert_eq!(game_server::create_entities(&mut world, &map).total, 0);
    let physics = (physics_classic::BACKEND.create)(&map);
    world.set_physics(Rc::new(RefCell::new(physics)));
    let player = |id, y| Player::new(id, PlayerState::at(Vec3::new(0.0, y, 0.0)), Vec3::X);
    world.set_players(vec![player(HOLDER, 0.0), player(OTHER, -5.0)]);
    let test = world.find("test").next().unwrap();
    (world, test)
}

/// Runs a step, and lets what has room appear, as the server does.
fn step(world: &mut World) {
    world.step();
    let ids: Vec<EntityId> = world.ids().collect();
    for id in ids {
        if let Ok(body) = world.body_mut(id) {
            body.is_there = true;
        }
    }
}

fn said(world: &World, test: EntityId) -> String {
    world.get(test, "said").unwrap()
}

#[test]
fn a_script_knows_who_carries_what_and_makes_them_let_go() {
    let script = "entity_type('test', 'x')
        state('said', '', 'x')
        function tick(self)
            local first, all = find('first'), players()
            local carried = player_carries(all[1])
            set(self, 'said', `{carrier(first) == all[1]} {carrier(find('second'))} \
{carried == first} {player_carries(all[2])} {carrier(self)}`)
        end
        function activated(self)
            local all = players()
            local dropped = player_let_go(all[1])
            set(self, 'said', `{dropped == find('first')} {player_let_go(all[1])} \
{player_let_go(all[2])} {carrier(find('first'))} {player_carries(all[1])}`)
        end";
    let (mut world, test) = world(script);
    let first = world.find("first").next().unwrap();
    step(&mut world);
    assert_eq!(said(&world, test), "false nil false nil nil");

    // It slides, and is then picked up.
    world.set(first, "velocity", Vec3::Y * 3.0).unwrap();
    world.press(first, HOLDER).unwrap();
    step(&mut world);
    step(&mut world);
    assert_eq!(world.body(first).unwrap().carried_by, Some(HOLDER));
    assert_eq!(said(&world, test), "true nil true nil nil");
    let held = world.pose(first).unwrap().place();
    assert!(held.z > 0.5, "{held}");

    world.activate(test).unwrap();
    step(&mut world);
    assert_eq!(world.body(first).unwrap().carried_by, None);
    step(&mut world);
    // The answers of `activated` were replaced by those of `tick`.
    assert_eq!(said(&world, test), "false nil false nil nil");
    // It falls straight down from where it was held, and the other crate stays.
    (0..120).for_each(|_| step(&mut world));
    let lies = world.pose(first).unwrap().place();
    assert!(lies.z.abs() < 0.01, "{lies}");
    assert!(lies.truncate().distance(held.truncate()) < 0.01, "{lies}");
    let second = world.find("second").next().unwrap();
    assert_eq!(world.pose(second).unwrap().place(), Vec3::ZERO);
}

#[test]
fn letting_go_tells_what_was_carried() {
    let script = "entity_type('test', 'x')
        state('said', '', 'x')
        function activated(self)
            local all = players()
            local dropped = player_let_go(all[1])
            set(self, 'said', `{dropped == find('first')} {player_let_go(all[1])} \
{player_let_go(all[2])} {carrier(find('first'))} {player_carries(all[1])}`)
        end";
    let (mut world, test) = world(script);
    let first = world.find("first").next().unwrap();
    world.body_mut(first).unwrap().carried_by = Some(HOLDER);
    world.activate(test).unwrap();
    step(&mut world);
    assert_eq!(said(&world, test), "true nil nil nil nil");
}

#[test]
fn nobody_carries_for_a_player_who_has_left() {
    let script = "entity_type('test', 'x')
        state('said', '', 'x')
        function activated(self)
            set(self, 'said', `{carrier(find('first'))}`)
        end";
    let (mut world, test) = world(script);
    let first = world.find("first").next().unwrap();
    world.body_mut(first).unwrap().carried_by = Some(PlayerId::from_bits(9));
    world.activate(test).unwrap();
    world.step();
    assert_eq!(said(&world, test), "nil");
}

#[test]
fn a_script_knows_types_and_finds_all_of_one_in_the_order_of_the_map() {
    let script = "entity_type('test', 'x')
        state('said', '', 'x')
        function started(self)
            local names = {}
            for _, crate in find_type('pushable') do
                table.insert(names, name(crate))
            end
            local _, unknown = pcall(find_type, 'nonsense')
            set(self, 'said', `{type_of(self)} {type_of(find('gate'))} {table.concat(names, ',')} \
{#find_type('test')} {#find_type('lift')} {unknown}`)
        end";
    let (mut world, test) = world(script);
    world.step();
    let said = said(&world, test);
    let start = "test door first,second 1 0 ";
    assert!(said.starts_with(start), "{said}");
    assert!(said.contains("there is no type `nonsense`"), "{said}");
}

#[test]
fn a_list_of_one_type_ends_at_a_thousand() {
    let script = "entity_type('test', 'x')
        state('said', '', 'x')
        function activated(self)
            local all = find_type('relay')
            set(self, 'said', `{#all} {name(all[1])} {name(all[1000])}`)
        end";
    let (mut world, test) = world(script);
    for number in 1..=1200 {
        let id = world.create("relay").unwrap();
        world.set_name(id, &number.to_string()).unwrap();
    }
    world.activate(test).unwrap();
    world.step();
    assert_eq!(said(&world, test), "1000 1 1000");
}

#[test]
fn a_script_knows_the_size_of_shapes_wherever_they_are() {
    let script = "entity_type('test', 'x')
        state('said', '', 'x')
        function activated(self)
            local box, middle = size(find('second'))
            local _, none = pcall(size, self)
            set(self, 'said', `{box} {middle} {none}`)
        end";
    let (mut world, test) = world(script);
    let second = world.find("second").next().unwrap();
    world.body_mut(second).unwrap().jump(Vec3::X * 3.0);
    world.activate(test).unwrap();
    world.step();
    let said = said(&world, test);
    assert!(
        said.starts_with("0.5, 0.25, 0.75 1.25, 2.125, 0.375 "),
        "{said}"
    );
    assert!(said.contains("shapes"), "{said}");
}
