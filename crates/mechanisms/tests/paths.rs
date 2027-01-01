// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Trains on paths, a step at a time, without a server.

use mechanisms::MechanismsModule;
use physics_api::{Motion, Way};
use std::time::Duration;
use world::{EntityId, MapWarnings, Vec3, World};

const STEPS: u32 = 60;

/// Two straights of 20 m and two half circles with a radius of 5 m: 71.4 m. The train
/// starts 10 m after the beginning of the path, and its floor is 0.3 m above the rails.
const ROUND: &str = "path round at 0 0 0 at 30 0 0 at 30 10 0 at 0 10 0 closed
    box min 14 -1 0.1 max 16 1 0.3 texture a entity train";
/// 40 m and then 10 m uphill, as steep as 3 to 4, with a bend between them. The train starts 5 m after its beginning.
const LINE: &str = "path line at 0 0 0 at 40 0 0 radius 3 at 48 0 6
    box min 4 -1 0 max 6 1 0.2 texture a entity train";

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

fn find(world: &World, name: &str) -> EntityId {
    world.find(name).next().unwrap()
}

fn activate(world: &mut World) {
    world.activate(find(world, "train")).unwrap();
}

fn place(world: &World, name: &str) -> Vec3 {
    world.pose(find(world, name)).unwrap().place()
}

fn motion(world: &World) -> Motion {
    world.body(find(world, "train")).unwrap().motion
}

fn run(world: &mut World, seconds: f32) {
    for _ in 0..(seconds * STEPS as f32).round() as u32 {
        world.step();
    }
}

/// Runs until the train stands still for a second. Returns how far it got on its path, and
/// checks that it never changes its speed by more than its gain.
fn run_to_stop(world: &mut World) -> f64 {
    // By then it is on its way, and a wait is over.
    run(world, 2.0);
    let (mut last, mut speed, mut rest) = (distance(world), None, 0);
    for _ in 0..200 * STEPS {
        world.step();
        let now = distance(world) - last;
        let change = now - speed.unwrap_or(now);
        assert!(change.abs() < 1.1 / 3600.0, "{change} to {now} at {last}");
        (last, speed) = (distance(world), Some(now));
        rest = if now == 0.0 { rest + 1 } else { 0 };
        if rest == STEPS {
            return last;
        }
    }
    panic!("it never stops: {last} {speed:?} {:?}", motion(world));
}

#[test]
fn a_closed_path_goes_on_forever_with_one_motion() {
    let mut world = world(&format!(
        "{ROUND}\nentity train name train path round speed 6 runs true axles 1.5
        entity stop path round at \"30 5 0\" target door
        entity door name door wait 0 speed 30
        box min 90 0 0 max 91 1 2 texture a entity door"
    ));
    run(&mut world, 1.0);
    let first = motion(&world);
    assert!(matches!(first.way(), Way::Follow(_)), "{first:?}");
    let (mut opened, mut was_open) = (0, false);
    for _ in 0..60 * STEPS {
        world.step();
        assert_eq!(motion(&world), first);
        let is_open = place(&world, "door").z > 0.0;
        opened += u32::from(is_open && !was_open);
        was_open = is_open;
    }
    // 360 m, less what it lost at the start.
    assert_eq!(opened, 5);
}

#[test]
fn a_train_is_even_and_never_leaves_its_path_for_ten_minutes() {
    let mut world = world(
        "path round at 0 0 0 at 60 0 0 radius 9 at 60 40 3 radius 9 at 40 40 3 radius 9
            at 40 20 0 radius 9 at 0 20 0 radius 9 closed
        box min 24 -1 0.1 max 28 1 0.3 texture a entity train
        entity train name train path round speed 5 runs true axles 2"
            .replace("\n            at", " at")
            .as_str(),
    );
    run(&mut world, 10.0);
    let train = find(&world, "train");
    let paths = world.paths().clone();
    let path = paths.get(0).unwrap();
    let mut last = distance(&world);
    for _ in 0..600 * STEPS {
        world.step();
        let way = distance(&world) - last;
        assert!((way * 60.0 - 5.0).abs() < 1e-3, "{way}");
        last = distance(&world);
        let pose = world.pose(train).unwrap();
        for axle in [25.0, 27.0].map(|x| pose.apply(Vec3::X * x)) {
            let away = path.at(path.nearest(axle)).place.distance(axle);
            assert!(away < 0.01, "{away} at {axle}");
        }
    }
}

#[test]
fn a_train_brakes_for_a_stop_and_waits_there() {
    // The stop is 10 m further, and the other one half a round after it.
    let mut world = world(&format!(
        "{ROUND}\nentity train name train path round speed 4 runs true
        entity stop path round at \"25 -1 0\" wait 2
        entity stop path round at \"5 11 0\" wait 2"
    ));
    let start = run_to_stop(&mut world);
    assert!((start - 20.0).abs() < 1e-3, "{start}");
    let at = place(&world, "train");
    assert!(at.distance(Vec3::X * 10.0) < 1e-3, "{at}");
    let next = run_to_stop(&mut world);
    let half = 20.0 + 5.0 * std::f64::consts::PI;
    assert!((next - 20.0 - half).abs() < 1e-3, "{next}");
    let pose = world.pose(find(&world, "train")).unwrap();
    assert!(pose.yaw().abs() > 3.1, "{}", pose.yaw());
    // And back to the first one, from the end of the path to its beginning.
    let last = run_to_stop(&mut world);
    assert!((last - 20.0 - 2.0 * half).abs() < 1e-3, "{last}");
    assert!(place(&world, "train").distance(Vec3::X * 10.0) < 1e-3);
}

#[test]
fn at_the_ends_it_stays_or_returns() {
    for (ends, returns) in [("stay", false), ("return", true)] {
        let map = format!("{LINE}\nentity train name train path line speed 9 axles 2 ends {ends}");
        let mut world = world(&map);
        run(&mut world, 1.0);
        assert_eq!(place(&world, "train"), Vec3::ZERO);
        activate(&mut world);
        let end = run_to_end(&mut world);
        // Both axles are still on the path, whose bend cuts the corner.
        assert!((end - 48.93).abs() < 0.01, "{end}");
        run(&mut world, 5.0);
        let is_there = (distance(&world) - end).abs() < 1e-3;
        assert_eq!(is_there, !returns);
        if !returns {
            activate(&mut world);
        }
        let start = run_to_end(&mut world);
        assert!((start - 1.0).abs() < 1e-3, "{start}");
        assert!((place(&world, "train").x + 4.0).abs() < 1e-3);
    }
}

fn distance(world: &World) -> f64 {
    world.get(find(world, "train"), "place").unwrap()
}

/// Until it is hardly faster than standing still, after it was faster.
fn run_to_end(world: &mut World) -> f64 {
    world.step();
    let (mut was_fast, mut last) = (false, distance(world));
    for _ in 0..60 * STEPS {
        world.step();
        let speed = (distance(world) - last).abs();
        last = distance(world);
        was_fast |= speed > 0.05;
        if was_fast && speed < 1e-4 {
            return last;
        }
    }
    panic!("it never stops");
}

#[test]
fn a_train_uphill_turns_as_its_map_says() {
    for (faces, up) in [("nowhere", 0.0), ("sides", 0.0), ("everywhere", 0.6)] {
        let map = format!("{LINE}\nentity train name train path line speed 9 runs true");
        let mut world = world(&format!("{map} faces {faces}"));
        run_to_end(&mut world);
        let pose = world.pose(find(&world, "train")).unwrap();
        let ahead = pose.turn() * Vec3::X;
        assert!((ahead.z - up).abs() < 1e-3, "{faces}: {ahead}");
        let at = pose.place();
        assert!(at.distance(Vec3::new(43.0, 0.0, 6.0)) < 0.01, "{at}");
    }
}

#[test]
fn told_to_stay_it_goes_to_the_next_stop_or_brakes_gently() {
    // Without a stop. It needs 4.5 m and a quarter of a second to brake.
    let train = "entity train name train path round speed 3";
    let mut free = world(&format!("{ROUND}\n{train}"));
    run(&mut free, 0.1);
    activate(&mut free);
    run(&mut free, 10.0);
    let before = distance(&free);
    activate(&mut free);
    let stopped = run_to_stop(&mut free);
    assert!((stopped - before - 5.25).abs() < 0.1, "{before} {stopped}");

    // A stop where it usually doesn't wait, now too near to brake. So it goes round again.
    let mut near = world(&format!(
        "{ROUND}\n{train}\nentity stop path round at \"25 0 0\""
    ));
    run(&mut near, 0.1);
    activate(&mut near);
    while distance(&near) < 18.0 {
        near.step();
    }
    activate(&mut near);
    let stopped = run_to_stop(&mut near);
    assert!((stopped - 20.0 - 71.416).abs() < 0.01, "{stopped}");

    // Told in time, it stops there, and told to go on meanwhile, it does not.
    activate(&mut near);
    while distance(&near) < 91.0 + 71.0 - 7.0 {
        near.step();
    }
    activate(&mut near);
    while speed(&near) > 1.5 {
        near.step();
    }
    activate(&mut near);
    run(&mut near, 20.0);
    assert!(distance(&near) > 190.0);
    activate(&mut near);
    let stopped = run_to_stop(&mut near);
    assert!((stopped - 20.0 - 3.0 * 71.416).abs() < 0.01, "{stopped}");

    // Told so before it leaves, it does not even leave.
    activate(&mut near);
    near.step();
    activate(&mut near);
    run(&mut near, 5.0);
    assert!((distance(&near) - stopped).abs() < 1e-9);
}

/// In metres per second.
fn speed(world: &World) -> f32 {
    match motion(world).way() {
        Way::Follow(follow) => follow.speed_at(world.tick().saturating_sub(follow.start)) * 60.0,
        _ => 0.0,
    }
}

/// What a server does when someone is in the way.
fn block(world: &mut World) {
    let pose = motion(world).at(world.tick() - 1, world.paths());
    let body = world.body_mut(find(world, "train")).unwrap();
    body.motion = Motion::still(pose);
    body.blocked = true;
    world.step();
    world.body_mut(find(world, "train")).unwrap().blocked = false;
}

#[test]
fn a_blocked_train_keeps_its_place_and_goes_on_by_itself() {
    // On its second round, in a bend.
    let mut world = world(&format!(
        "{ROUND}\nentity train name train path round speed 6 runs true
        entity stop path round at \"25 0 0\" wait 3"
    ));
    while distance(&world) < 90.0 {
        world.step();
    }
    assert!(run_to_stop(&mut world) > 91.0);
    while distance(&world) < 100.0 {
        world.step();
    }
    for _ in 0..3 {
        let place = distance(&world);
        block(&mut world);
        assert!((distance(&world) - place).abs() < 1e-3);
        run(&mut world, 0.2);
        assert!((distance(&world) - place).abs() < 1e-3);
        run(&mut world, 1.0);
        assert!(distance(&world) > place + 0.3);
    }
    let stopped = run_to_stop(&mut world);
    assert!((stopped - 20.0 - 2.0 * 71.416).abs() < 0.01, "{stopped}");
}

#[test]
fn a_map_hears_what_is_wrong_with_its_trains() {
    let messages = |map: &str| -> Vec<String> {
        let (_, warnings) = try_world(map);
        let errors = warnings.first.iter().map(|w| w.error.to_string());
        errors.collect()
    };
    let train = |rest: &str| messages(&format!("{ROUND}\nentity train name train {rest}"));
    assert_eq!(train("path round axles 5"), [""; 0]);
    assert_eq!(
        train("path ruond"),
        [r#""path" names the path "ruond", which does not exist"#]
    );
    let tight = "the bend at point 2 of the path \"round\" has a radius of 5.00 m, which is too \
                 tight for 6 m between the axles: make the radius at least as large, or `axles` \
                 smaller";
    assert_eq!(train("path round axles 6"), [tight]);
    assert_eq!(
        messages(
            "path far at 0 9 0 at 9 9 0
            entity train name train path far axles 9
            box min 0 0 0 max 2 2 1 texture a entity train
            entity stop path far at \"0 20 0\"
            entity stop path near"
        ),
        [
            r#""path" names the path "near", which does not exist"#,
            r#"this train is 8.0 m away from the path "far""#,
            "the path \"far\" is only 9.0 m long, so a train with 9 m between its axles has no \
             room on it",
            r#"this stop is 11.0 m away from the path "far""#,
        ]
    );
}

#[test]
fn whatever_happens_a_train_stays_on_its_path_and_never_jumps() {
    for seed in 0..40 {
        // Any number from 0 up to this one.
        let mut random: u64 = seed;
        let mut dice = |most: u64| {
            random = (random + 1).wrapping_mul(6_364_136_223_846_793_005);
            (random >> 20) % most
        };
        let (path, name) = [(ROUND, "round"), (LINE, "line")][dice(2) as usize];
        let mut map = format!(
            "{path}\nentity train name train path {name} speed {} gain {} axles {} ends {}",
            1 + dice(20),
            1 + dice(3),
            dice(3),
            ["stay", "return"][dice(2) as usize]
        );
        for _ in 0..dice(4) {
            let (x, wait) = (dice(31), dice(3) as i32 - 1);
            map += &format!("\nentity stop path {name} at \"{x} 0 0\" wait {wait}");
        }
        let mut world = world(&map);
        run(&mut world, 0.1);
        let (mut last, mut speed) = (distance(&world), 0.0);
        for _ in 0..60 * STEPS {
            let happens = dice(200);
            if happens == 0 {
                block(&mut world);
                speed = 0.0;
            } else {
                if happens < 3 {
                    activate(&mut world);
                }
                world.step();
            }
            let now = distance(&world) - last;
            last = distance(&world);
            let change = (now - speed).abs() * 3600.0;
            assert!(change < 3.1, "{change} at {last} of\n{map}");
            assert!(now.abs() <= 21.0 / 60.0, "{now} at {last} of\n{map}");
            assert!(name == "round" || (-0.01..50.0).contains(&last), "{last}");
            speed = now;
        }
    }
}

#[test]
fn a_preview_shows_the_train_exactly_where_the_game_moves_it() {
    for (map, train) in [
        (ROUND, "path round axles 3 speed 6"),
        (LINE, "path line ends return faces sides axles 1.2 speed 4"),
    ] {
        let mut world = world(&format!("{map}\nentity train name train runs true {train}"));
        let id = find(&world, "train");
        let paths = world.paths().clone();
        let tour = world.tour(id).unwrap();
        let [(same, motion)] = tour[..] else {
            panic!("{tour:?}");
        };
        let Way::Follow(preview) = motion.way() else {
            panic!("{motion:?}");
        };
        assert_eq!(same, id);
        let (mut low, mut high) = (f64::MAX, f64::MIN);
        for _ in 0..60 * STEPS {
            world.step();
            let Way::Follow(now) = world.body(id).unwrap().motion.way() else {
                continue;
            };
            let numbers =
                |f: physics_api::Follow| (f.path, f.home, f.speed, f.gain, f.axles, f.faces);
            assert_eq!(numbers(now), numbers(preview));
            let length = preview.to - preview.from;
            let distance = now.distance(world.tick().saturating_sub(now.start));
            let share = (distance - preview.from) / length;
            (low, high) = (low.min(share), high.max(share));
            let (shown, real) = (motion.at_share(share, &paths), world.pose(id).unwrap());
            for p in [Vec3::ZERO, Vec3::new(9.0, 2.0, 1.0)] {
                let away = shown.apply(p).distance(real.apply(p));
                assert!(away < 1e-3, "{away} at {share}");
            }
        }
        // The whole way, and no further on an open path.
        assert!(high > 0.999, "{low} {high}");
        assert!(map == ROUND || low < 0.001 && high < 1.001, "{low} {high}");
    }
}

#[test]
fn a_preview_opens_doors_as_the_game_does() {
    let mut world = world(
        "box min 1 0 0 max 2 0.1 2 texture a entity slides
        entity door name slides move \"0 0 2\" wait -1
        box min 4 0 0 max 5 0.1 2 texture a entity swings
        entity swinging_door name swings angle -70 wait -1",
    );
    let paths = world.paths().clone();
    for name in ["slides", "swings"] {
        let id = find(&world, name);
        let tour = world.tour(id).unwrap();
        assert!(!tour[0].1.at_share(0.0, &paths).is_turned());
        world.activate(id).unwrap();
        run(&mut world, 5.0);
        let (shown, real) = (tour[0].1.at_share(1.0, &paths), world.pose(id).unwrap());
        assert!(real.apply(Vec3::ONE).distance(Vec3::ONE) > 1.0);
        assert!(shown.apply(Vec3::ONE).distance(real.apply(Vec3::ONE)) < 1e-4);
    }
}
