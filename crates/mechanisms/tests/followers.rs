// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What follows a train on its path, a step at a time, without a server.

use mechanisms::MechanismsModule;
use physics_api::Way;
use std::time::Duration;
use world::{EntityId, Error, MapWarnings, Value, Vec3, World};

const STEPS: u32 = 60;
/// A straight of 100 m, and bends with a radius of 4 m.
const ROUND: &str = "path rails at 0 0 0 radius 4 at 108 0 0 radius 4 at 108 8 0 radius 4 \
    at 60 8 0 radius 4 at 60 16 3 radius 4 at 0 16 3 radius 4 closed";
const LINE: &str = "path rails at 0 0 0 at 60 0 0 radius 5 at 60 40 0";

fn try_world(map: &str) -> (World, MapWarnings) {
    let map = format!("isotope-map 1\nspawn at 0 0 9\n{map}");
    let map = map_text::parse(map.as_bytes()).unwrap();
    let mut registry = modules::assemble(&[&MechanismsModule]).unwrap();
    let step = Duration::from_secs(1) / STEPS;
    let mut world = World::new(registry.take().unwrap(), step);
    let warnings = game_server::create_entities(&mut world, &map);
    (world, warnings)
}

fn world(map: &str) -> World {
    let (world, warnings) = try_world(map);
    assert_eq!(warnings.total, 0, "{:?}", warnings.first);
    world
}

/// A train whose middle is at X = 90, and this many wagons behind it, each 5 m long and
/// half a metre behind the one before.
fn train(wagons: usize, rest: &str) -> String {
    let mut map = format!(
        "entity train name w0 path rails axles 3 {rest}
        box min 87.5 -1 0.3 max 92.5 1 0.5 texture a entity w0"
    );
    for i in 1..=wagons {
        let x = 90.0 - 5.5 * i as f32;
        // Even ones follow the train itself, and odd ones the wagon before.
        let leader = if i % 2 == 0 { 0 } else { i - 1 };
        map += &format!(
            "\nentity follower name w{i} leader w{leader}
            box min {} -1 0.3 max {} 1 0.5 texture a entity w{i}",
            x - 2.5,
            x + 2.5
        );
    }
    map
}

fn find(world: &World, name: &str) -> EntityId {
    world.find(name).next().unwrap()
}

fn wagon(world: &World, i: usize) -> EntityId {
    find(world, &format!("w{i}"))
}

/// How far along its path something is, from its motion.
fn distance(world: &World, i: usize) -> f64 {
    match world.body(wagon(world, i)).unwrap().motion.way() {
        Way::Follow(follow) => follow.distance(world.tick().saturating_sub(follow.start)),
        way => panic!("wagon {i} follows no path: {way:?}"),
    }
}

fn run(world: &mut World, seconds: f32) {
    for _ in 0..(seconds * STEPS as f32).round() as u32 {
        world.step();
    }
}

/// How far the axles of a wagon are from the path.
fn away(world: &World, i: usize) -> f32 {
    let id = wagon(world, i);
    let bounds = world.body(id).unwrap().bounds;
    let middle = ((bounds.min + bounds.max) / 2.0).with_z(0.0);
    let (pose, path) = (world.pose(id).unwrap(), world.paths().get(0).unwrap());
    let axles = [-1.5, 1.5].map(|x| pose.apply(middle + Vec3::X * x));
    let away = axles.map(|axle| path.at(path.nearest(axle)).place.distance(axle));
    away[0].max(away[1])
}

#[test]
fn ten_wagons_keep_their_distance_through_tight_bends() {
    let map = format!("{ROUND}\n{}", train(10, "speed 12 gain 3 runs true"));
    let mut world = world(&map);
    world.step();
    let start = distance(&world, 0);
    // Every one is where the map puts it.
    for i in 0..=10 {
        assert!(world.pose(wagon(&world, i)).unwrap().place().length() < 1e-4);
    }
    for _ in 0..40 * STEPS {
        world.step();
        for i in 1..=10 {
            let behind = distance(&world, 0) - distance(&world, i);
            assert!((behind - 5.5 * i as f64).abs() < 1e-4, "{i}: {behind}");
            assert!(away(&world, i) < 0.02, "{i}: {}", away(&world, i));
        }
    }
    // More than a whole round of 250 m.
    assert!(distance(&world, 0) - start > 300.0);
}

#[test]
fn all_wagons_stay_on_an_open_path_at_both_of_its_ends() {
    // The path ends 75 m after the train begins, and leaves 7 m behind the last wagon.
    let path = LINE.replace("60", "140");
    let train = train(10, "speed 15 gain 5 runs true ends return");
    let mut world = world(&format!("{path}\n{train}"));
    world.step();
    let length = world.paths().get(0).unwrap().length();
    let (mut least, mut most) = (f64::MAX, f64::MIN);
    for _ in 0..60 * STEPS {
        world.step();
        for i in 0..=10 {
            let here = distance(&world, i);
            (least, most) = (least.min(here), most.max(here));
            assert!(away(&world, i) < 0.02, "{i} at {here}: {}", away(&world, i));
        }
        let behind = distance(&world, 0) - distance(&world, 10);
        assert!((behind - 55.0).abs() < 1e-4, "{behind}");
    }
    assert!((least - 1.5).abs() < 1e-3, "{least}");
    assert!((length - most - 1.5).abs() < 1e-3, "{most} of {length}");
}

#[test]
fn a_wagon_can_be_put_at_a_distance_and_turns_as_it_wants() {
    let mut world = world(&format!(
        "{LINE}
        entity follower name w1 leader w0 distance 20 axles 1 faces nowhere
        box min 9 -1 0 max 11 1 1 texture a entity w1
        entity follower name w2 leader w0 distance -4
        box min 19 -1 0 max 21 1 1 texture a entity w2
        entity train name w0 path rails speed 9
        box min 49 -1 0 max 51 1 1 texture a entity w0"
    ));
    world.step();
    let place = |world: &World, i| world.pose(wagon(world, i)).unwrap().place().x;
    assert!((place(&world, 1) - 20.0).abs() < 1e-3);
    assert!((place(&world, 2) - 34.0).abs() < 1e-3);
    // Nobody in between is pushed along.
    assert!(world.body(wagon(&world, 1)).unwrap().jumped);
    world.activate(wagon(&world, 0)).unwrap();
    run(&mut world, 20.0);
    // The one in front is at the end.
    let end = world.paths().get(0).unwrap().length();
    assert!((distance(&world, 2) - end).abs() < 1e-3);
    assert!((distance(&world, 0) - end + 4.0).abs() < 1e-3);
    let yaw = |i| world.pose(wagon(&world, i)).unwrap().yaw();
    assert_eq!(yaw(1), 0.0);
    assert!(yaw(0) > 1.5 && yaw(2) > 1.5);
}

fn lead(world: &mut World, i: usize, leader: Option<usize>) {
    let leader = leader.map(|leader| wagon(world, leader));
    let id = wagon(world, i);
    world.set(id, "leader", Value::Entity(leader)).unwrap();
    world.mark_changed(id).unwrap();
}

/// Metres in the next step.
fn speed(world: &mut World, i: usize) -> f64 {
    let before = distance(world, i);
    world.step();
    distance(world, i) - before
}

#[test]
fn a_wagon_is_taken_off_and_put_on_again() {
    let map = train(4, "speed 6 gain 2 runs true");
    let mut world = world(&format!("{ROUND}\n{map}"));
    run(&mut world, 10.0);
    // The fourth one follows the train itself, but the third one goes with the second.
    lead(&mut world, 2, None);
    let mut last = speed(&mut world, 2);
    assert!((last - 0.1).abs() < 0.001, "{last}");
    for _ in 0..4 * STEPS {
        let now = speed(&mut world, 2);
        assert!((now - last).abs() < 0.0007, "{now} after {last}");
        last = now;
    }
    assert_eq!(last, 0.0);
    assert!((distance(&world, 2) - distance(&world, 3) - 5.5).abs() < 1e-4);
    assert!((distance(&world, 0) - distance(&world, 4) - 22.0).abs() < 1e-4);
    // From where both are now.
    let far = distance(&world, 0) - distance(&world, 2);
    assert!(far > 25.0, "{far}");
    lead(&mut world, 2, Some(0));
    run(&mut world, 3.0);
    for (i, far) in [(2, far), (3, far + 5.5)] {
        let now = distance(&world, 0) - distance(&world, i);
        assert!((now - far).abs() < 1e-3, "{i}: {now} instead of {far}");
    }
}

#[test]
fn without_their_leader_all_stop() {
    let map = train(3, "speed 6 gain 2 runs true");
    let mut world = world(&format!("{ROUND}\n{map}"));
    run(&mut world, 10.0);
    let before = distance(&world, 2);
    let train = wagon(&world, 0);
    world.remove(train).unwrap();
    run(&mut world, 10.0);
    // 6 m/s, and 2 less each second.
    let way = distance(&world, 2) - before;
    assert!((way - 9.0).abs() < 0.2, "{way}");
    assert_eq!(speed(&mut world, 1), 0.0);
    assert!((distance(&world, 1) - distance(&world, 3) - 11.0).abs() < 1e-4);
}

#[test]
fn those_that_follow_each_other_in_a_circle_stop() {
    let map = train(5, "speed 6 gain 2 runs true");
    let mut world = world(&format!("{ROUND}\n{map}"));
    run(&mut world, 5.0);
    lead(&mut world, 2, Some(3));
    world.step();
    for i in [2, 3] {
        assert_eq!(speed(&mut world, i), 0.0, "{i}");
    }
    for i in [1, 4] {
        assert!(speed(&mut world, i) > 0.05, "{i}");
    }
    lead(&mut world, 1, Some(1));
    world.step();
    assert_eq!(speed(&mut world, 1), 0.0);
    lead(&mut world, 2, Some(0));
    world.step();
    assert!(speed(&mut world, 3) > 0.05);
}

#[test]
fn a_wagon_put_on_behind_keeps_a_train_from_leaving_it_no_room() {
    let map = format!(
        "{LINE}
        entity train name w0 path rails speed 6 gain 2 ends return runs true
        box min 39 -1 0 max 41 1 1 texture a entity w0
        entity follower name w1
        box min 19 -1 0 max 21 1 1 texture a entity w1"
    );
    let mut world = world(&map);
    let goes_back = |world: &World| world.get::<bool>(wagon(world, 0), "back").unwrap();
    while !goes_back(&world) || distance(&world, 0) > 45.0 {
        world.step();
    }
    // It is on its way to the start of the path. With the wagon it can't get there.
    lead(&mut world, 1, Some(0));
    world.step();
    let far = distance(&world, 0) - distance(&world, 1);
    let mut least = f64::MAX;
    for _ in 0..20 * STEPS {
        world.step();
        least = least.min(distance(&world, 1));
        let now = distance(&world, 0) - distance(&world, 1);
        assert!((now - far).abs() < 1e-4, "{now} instead of {far}");
    }
    assert!(least.abs() < 1e-3, "{least}");
}

#[test]
fn a_saved_train_stays_together() {
    let map = format!("{ROUND}\n{}", train(4, "speed 6 gain 2 runs true"));
    let mut first = world(&map);
    run(&mut first, 7.0);
    lead(&mut first, 3, None);
    run(&mut first, 0.5);
    let saved = first.save();
    let mut second = world(&map);
    second.restore(&saved).unwrap();
    assert!(second.save() == saved);
    for world in [&mut first, &mut second] {
        lead(world, 1, None);
        run(world, 5.0);
    }
    assert!(first.save() == second.save());
    for length in (0..saved.len()).step_by(7) {
        assert!(world(&map).restore(&saved[..length]).is_err());
    }
}

#[test]
fn a_map_hears_what_is_wrong_with_its_wagons() {
    let messages = |map: &str| -> Vec<String> {
        let (_, warnings) = try_world(map);
        let errors = warnings.first.iter().map(|w| w.error.to_string());
        errors.collect()
    };
    let wagon = |name: &str, from: f32, rest: &str| {
        format!(
            "\nentity follower name {name} {rest}
            box min {from} -1 0 max {} 1 1 texture a entity {name}",
            from + 4.0
        )
    };
    let with = |rest: &str| {
        let train = "entity train name w0 path rails axles 2
            box min 40 -1 0 max 44 1 1 texture a entity w0
            entity door name door\nbox min 0 9 0 max 1 9.1 2 texture a entity door";
        messages(&format!("{LINE}\n{train}{rest}"))
    };
    let one = |from, rest: &str| with(&wagon("one", from, rest));
    assert_eq!(one(36.0, "leader w0"), [""; 0]);
    assert_eq!(one(20.0, ""), [""; 0]);
    assert_eq!(
        one(37.5, "leader w0"),
        [r#"this follower and "w0" are in each other by 1.5 m along the path "rails""#]
    );
    assert_eq!(
        one(20.0, "leader door"),
        [r#"its leader "door" follows no path: give the door "door" a `path`"#]
    );
    assert_eq!(
        one(20.0, "leader w0 distance 45"),
        [
            "the path \"rails\" is 97.9 m long, which is 4.0 m too short for this follower at its \
          place behind its leader"
        ]
    );
    let tight = "the bend at point 2 of the path \"rails\" has a radius of 5.00 m, which is too \
                 tight for 6 m between the axles: make the radius at least as large, or `axles` \
                 smaller";
    assert_eq!(one(20.0, "leader w0 axles 6"), [tight]);
    let others = wagon("one", 30.0, "leader two") + &wagon("two", 20.0, "leader one");
    let circle = "it follows others in a circle, so none of them is in front";
    assert_eq!(with(&others), [circle; 2]);
    // Two that are both right for themselves.
    let others = wagon("one", 30.0, "leader w0 distance 6") + &wagon("two", 35.0, "leader w0");
    assert_eq!(
        with(&others),
        [r#"this follower and "one" are in each other by 3.0 m along the path "rails""#]
    );
    // A load stands on its wagon, and a lamp hangs beside it. Neither is in it.
    let load = |min: &str, max: &str| {
        with(&format!(
            "\nentity follower name load leader w0 distance 0
            box min {min} max {max} texture a entity load"
        ))
    };
    assert_eq!(load("41 -0.8 1", "43 0.8 3"), [""; 0]);
    assert_eq!(load("41 1 0", "43 1.5 1"), [""; 0]);
    assert_eq!(load("41 -1.5 0.2", "43 -1 0.8"), [""; 0]);
    // But one that is sunk into it is.
    assert_eq!(
        load("41 -0.8 0.5", "43 0.8 2.5"),
        [r#"this follower and "w0" are in each other by 2.0 m along the path "rails""#]
    );
    // Around a short closed path, the last one comes before the first one.
    let round = "path rails at 0 0 0 radius 2 at 20 0 0 radius 2 at 20 4 0 radius 2 \
                 at 0 4 0 radius 2 closed";
    let long = |distance| {
        let follower = wagon("one", 8.0, &format!("leader w0 distance {distance}"));
        messages(&format!(
            "{round}\nentity train name w0 path rails
            box min 14 -1 0 max 18 1 1 texture a entity w0{follower}"
        ))
    };
    assert_eq!(long(20), [""; 0]);
    assert_eq!(
        long(42),
        [r#"this follower and "w0" are in each other by 1.4 m along the path "rails""#]
    );
    assert!(long(60)[0].contains("too short for this follower"));
}

#[test]
fn whatever_numbers_a_wagon_has_it_stays_finite() {
    for (distance, axles) in [(1e300, 0.0), (-1e300, 1e30), (1e-300, 1e-30), (-3.0, 1e9)] {
        for path in [ROUND, LINE] {
            let map = format!(
                "{path}
                entity train name w0 path rails speed 30 runs true
                box min 30 -1 0 max 32 1 1 texture a entity w0
                entity follower name w1 leader w0 distance {distance} axles {axles}
                box min 20 -1 0 max 22 1 1 texture a entity w1"
            );
            let mut world = try_world(&map).0;
            run(&mut world, 10.0);
            let place = world.pose(wagon(&world, 1)).unwrap().place();
            assert!(place.is_finite() && place.length() < 1e3, "{place}");
            let _: Result<(), Error> = world.remove(wagon(&world, 0));
            run(&mut world, 1.0);
        }
    }
}

#[test]
fn a_preview_shows_all_wagons_where_the_game_moves_them() {
    for path in [ROUND, LINE] {
        let (at, wagons) = if path == ROUND { (0.0, 10) } else { (-55.0, 3) };
        let map = format!("{path}\n{}", train(wagons, "speed 6 runs true"));
        let map = map.replace("min 87.5", &format!("min {}", 87.5 + at));
        let map = map.replace("max 92.5", &format!("max {}", 92.5 + at));
        let map = (1..=wagons).fold(map, |map, i| {
            let x = 90.0 - 5.5 * i as f32;
            map.replace(
                &format!("box min {} -1", x - 2.5),
                &format!("box min {} -1", x - 2.5 + at as f32),
            )
            .replace(
                &format!("max {} 1 0.5", x + 2.5),
                &format!("max {} 1 0.5", x + 2.5 + at as f32),
            )
        });
        let mut world = world(&map);
        let paths = world.paths().clone();
        let tour = world.tour(wagon(&world, 0)).unwrap();
        assert_eq!(tour.len(), wagons + 1);
        let Way::Follow(preview) = tour[0].1.way() else {
            panic!("{tour:?}");
        };
        for _ in 0..20 * STEPS {
            world.step();
            let share = (distance(&world, 0) - preview.from) / (preview.to - preview.from);
            for (id, motion) in &tour {
                let (shown, real) = (motion.at_share(share, &paths), world.pose(*id).unwrap());
                let away = shown.apply(Vec3::ONE).distance(real.apply(Vec3::ONE));
                assert!(away < 1e-3, "{away} at {share}");
            }
        }
    }
}
