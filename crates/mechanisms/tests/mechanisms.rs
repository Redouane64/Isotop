// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the parts of a map do, a step at a time, without a server.

use mechanisms::MechanismsModule;
use physics_api::{Bounds, Motion};
use std::time::Duration;
use world::{EntityId, Vec3, World};

const STEPS: u32 = 60;

/// A world of this map, whose entities must be right.
fn world(entities: &str) -> World {
    let map = format!("isotope-map 1\nspawn at 0 0 0\n{entities}");
    let map = map_text::parse(map.as_bytes()).unwrap();
    let mut registry = modules::assemble(&[&MechanismsModule]).unwrap();
    let step = Duration::from_secs(1) / STEPS;
    let mut world = World::new(registry.take().unwrap(), step);
    let warnings = game_server::create_entities(&mut world, &map);
    assert_eq!(warnings.total, 0, "{:?}", warnings.first);
    world
}

fn find(world: &World, name: &str) -> EntityId {
    world.find(name).next().unwrap()
}

fn activate(world: &mut World, name: &str) {
    world.activate(find(world, name)).unwrap();
}

fn height(world: &World, name: &str) -> f32 {
    let body = world.body(find(world, name)).unwrap();
    body.motion.at(world.tick()).z
}

fn run(world: &mut World, seconds: f32) {
    for _ in 0..(seconds * STEPS as f32).round() as u32 {
        world.step();
    }
}

/// Someone who stands with their feet there.
fn stand(world: &mut World, at: [f32; 3]) {
    let min = Vec3::from(at) - Vec3::new(0.4, 0.4, 0.0);
    let max = min + Vec3::new(0.8, 0.8, 1.8);
    world.set_players(vec![Bounds { min, max }]);
}

/// What a server does when someone is in the way.
fn block(world: &mut World, name: &str) {
    let tick = world.tick();
    let id = find(world, name);
    let body = world.body_mut(id).unwrap();
    body.motion = Motion::still(body.motion.at(tick - 1));
    body.blocked = true;
    world.step();
    world.body_mut(id).unwrap().blocked = false;
}

const DOOR: &str = "box min 0 0 0 max 1 0.2 2 texture a entity door
    entity door name door move \"0 0 2\" speed 2 wait 3";

#[test]
fn a_door_opens_waits_and_closes() {
    let mut world = world(DOOR);
    run(&mut world, 1.0);
    assert_eq!(height(&world, "door"), 0.0);
    activate(&mut world, "door");
    run(&mut world, 0.5);
    assert!((height(&world, "door") - 1.0).abs() < 0.01);
    run(&mut world, 0.5);
    assert_eq!(height(&world, "door"), 2.0);
    run(&mut world, 2.9);
    assert_eq!(height(&world, "door"), 2.0);
    // Activated while open, it waits for 3 seconds from then.
    activate(&mut world, "door");
    run(&mut world, 2.9);
    assert_eq!(height(&world, "door"), 2.0);
    run(&mut world, 0.6);
    let closing = height(&world, "door");
    assert!((0.5..1.5).contains(&closing), "{closing}");
    // Activated while it closes, it opens again from there.
    activate(&mut world, "door");
    world.step();
    assert!((height(&world, "door") - closing).abs() < 0.05);
    run(&mut world, 1.0);
    assert_eq!(height(&world, "door"), 2.0);
    run(&mut world, 4.1);
    assert_eq!(height(&world, "door"), 0.0);
}

#[test]
fn a_door_that_does_not_return_stays_until_it_is_activated_again() {
    let mut world = world(&DOOR.replace("wait 3", "wait -1"));
    for expected in [2.0, 0.0, 2.0] {
        activate(&mut world, "door");
        run(&mut world, 1.1);
        assert_eq!(height(&world, "door"), expected);
        run(&mut world, 30.0);
        assert_eq!(height(&world, "door"), expected);
    }
}

#[test]
fn a_blocked_door_turns_around() {
    let mut world = world(DOOR);
    activate(&mut world, "door");
    run(&mut world, 4.5);
    let closing = height(&world, "door");
    assert!((0.5..1.5).contains(&closing), "{closing}");
    block(&mut world, "door");
    run(&mut world, 1.0);
    assert_eq!(height(&world, "door"), 2.0);
    run(&mut world, 4.1);
    assert_eq!(height(&world, "door"), 0.0);

    // One that can't open closes, and does not try again by itself.
    activate(&mut world, "door");
    run(&mut world, 0.5);
    block(&mut world, "door");
    run(&mut world, 10.0);
    assert_eq!(height(&world, "door"), 0.0);
}

#[test]
fn a_lift_says_in_time_when_it_starts() {
    let map = "box min 0 0 0 max 2 2 0.2 texture a entity lift
        entity lift name lift move \"0 0 4\" speed 2 wait 1 touch true";
    let mut world = world(map);
    world.step();
    // Steps onto it, and never leaves.
    let ride = |world: &mut World, seconds: f32| {
        for _ in 0..(seconds * STEPS as f32).round() as u32 {
            let floor = height(world, "lift") + 0.2;
            stand(world, [1.0, 1.0, floor]);
            world.step();
        }
    };
    ride(&mut world, 1.0 / STEPS as f32);
    let motion = |world: &World| world.body(find(world, "lift")).unwrap().motion;
    let (_, start, _) = motion(&world).path().unwrap();
    assert_eq!(start, world.tick() - 1 + STEPS / 4);
    ride(&mut world, 0.2);
    assert_eq!(height(&world, "lift"), 0.0);
    ride(&mut world, 2.1);
    assert_eq!(height(&world, "lift"), 4.0);
    // The way back is known as soon as it arrives.
    let (_, start, _) = motion(&world).path().unwrap();
    assert!(start > world.tick() + STEPS / 2);
    ride(&mut world, 10.0);
    assert_eq!(height(&world, "lift"), 0.0);
    // Someone has to step on it anew.
    world.set_players(Vec::new());
    world.step();
    ride(&mut world, 2.3);
    assert_eq!(height(&world, "lift"), 4.0);
}

/// Counts how often a door starts to open, while someone comes and goes.
fn openings(starter: &str, visits: u32) -> u32 {
    let mut world = world(&format!(
        "box min 0 0 0 max 1 0.2 2 texture a entity door
         entity door name door move \"0 0 0.1\" speed 9 wait 0
         box min 5 0 1 max 5.2 0.2 1.2 texture a entity button
         entity trigger name unused\nentity door name button\n{starter}"
    ));
    let mut count = 0;
    for _ in 0..visits {
        for (x, steps) in [(4.62, 12), (0.0, 12)] {
            stand(&mut world, [x, 0.1, 0.0]);
            for _ in 0..steps {
                let before = height(&world, "door");
                world.step();
                count += u32::from(before == 0.0 && height(&world, "door") > 0.0);
            }
        }
    }
    count
}

#[test]
fn a_trigger_works_when_someone_enters_and_its_wait_is_over() {
    // A visit every 0.4 seconds.
    let trigger = "entity trigger min \"4 0 0\" max \"5 1 1\" target door";
    assert_eq!(openings(&format!("{trigger} wait 0"), 10), 10);
    assert_eq!(openings(&format!("{trigger} wait 1"), 10), 4);
    assert_eq!(openings(&format!("{trigger} wait -1"), 10), 1);
    assert_eq!(openings(&trigger.replace("4 0 0", "4 2 0"), 10), 0);
}

#[test]
fn a_button_starts_several_things_after_a_delay() {
    let mut world = world(
        "box min 0 0 1 max 0.2 0.2 1.2 texture a entity button
        entity button name button target \"left relay\" delay 0.5
        entity relay name relay target right delay 1
        box min 0 3 0 max 1 3.2 2 texture a entity left
        box min 0 5 0 max 1 5.2 2 texture a entity right
        entity door name left move \"0 0 2\" speed 2
        entity door name right move \"0 0 2\" speed 2",
    );
    let heights = |world: &World| (height(world, "left"), height(world, "right"));
    run(&mut world, 1.0);
    stand(&mut world, [-0.42, 0.1, 0.0]);
    run(&mut world, 0.45);
    assert_eq!(heights(&world), (0.0, 0.0));
    run(&mut world, 1.0);
    let (left, right) = heights(&world);
    assert!(left > 1.7 && right == 0.0, "{left} {right}");
    run(&mut world, 1.0);
    let (left, right) = heights(&world);
    assert!(left == 2.0 && right > 1.7, "{left} {right}");
}

#[test]
fn numbers_of_a_hostile_map_do_no_harm() {
    let mut world = world(
        "box min 0 0 0 max 1 1 1 texture a entity door
        entity door name door move \"1e38 -1e38 0\" speed -5 wait 1e300
        entity relay name a target \"a b door\" wait 1e300 delay 1e300
        entity relay name b target \"a b door\" wait -1e300 delay -1e300
        entity trigger min \"9 9 9\" max \"-9 -9 -9\" target a",
    );
    stand(&mut world, [0.0; 3]);
    for name in ["a", "b", "door"] {
        activate(&mut world, name);
    }
    run(&mut world, 5.0);
    let door = world.body(find(&world, "door")).unwrap();
    for tick in [0, world.tick(), u32::MAX] {
        assert!(door.motion.at(tick).abs().max_element() <= 2000.0);
    }
}
