// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Trains that change from one path to another on their way, a step at a time, without a
//! server.

use mechanisms::MechanismsModule;
use physics_api::Way;
use std::time::Duration;
use world::{EntityId, Vec3, World};

const STEPS: u32 = 60;
const WAGONS: usize = 4;
/// From X = 70 on, `exit` bends to the right, and `yard` leaves that 20 m later to the
/// left. `rails` goes straight on, and around. All wagons begin on its straight part.
const TRACKS: &str = "path rails at 0 0 0 radius 10 at 120 0 0 radius 10 at 120 40 0 radius 10 \
        at 0 40 0 radius 10 closed
    path exit at 12 0 0 at 80 0 0 radius 10 at 80 -90 0
    path yard at 80 -12 0 at 80 -40 0 radius 10 at 130 -40 0
    path far at 0 99 0 at 50 99 0";

fn world(map: &str) -> World {
    let map = format!("isotope-map 1\nspawn at 0 0 9\n{map}");
    let map = map_text::parse(map.as_bytes()).unwrap();
    let mut registry = modules::assemble(&[&MechanismsModule]).unwrap();
    let step = Duration::from_secs(1) / STEPS;
    let mut world = World::new(registry.take().unwrap(), step);
    let warnings = game_server::create_entities(&mut world, &map);
    assert_eq!(warnings.total, 0, "{:?}", warnings.first);
    world.step();
    world
}

/// The middle of the first wagon is at X = 40. Each is 4 m long, and half a metre behind
/// the one before.
fn train(rest: &str) -> String {
    let wagons = (0..WAGONS).map(|i| {
        let x = 40.0 - 4.5 * i as f32;
        let (from, to) = (x - 2.0, x + 2.0);
        let entity = match i {
            0 => format!("entity train name w0 path rails axles 3 {rest}"),
            _ => format!("entity follower name w{i} leader w{}", i - 1),
        };
        format!("\n{entity}\nbox min {from} -1 0.3 max {to} 1 0.5 texture a entity w{i}")
    });
    wagons.collect()
}

fn wagon(world: &World, i: usize) -> EntityId {
    world.find(&format!("w{i}")).next().unwrap()
}

fn take(world: &mut World, path: &str) {
    world.set(wagon(world, 0), "path", path).unwrap();
}

/// The number of the path that a wagon is on, and how far along it.
fn spot(world: &World, i: usize) -> (u16, f64) {
    match world.body(wagon(world, i)).unwrap().motion.way() {
        Way::Follow(follow) => {
            let passed = world.tick().saturating_sub(follow.start);
            (follow.path, follow.distance(passed))
        }
        way => panic!("wagon {i} follows no path: {way:?}"),
    }
}

/// Where the front and the back end of each wagon are, in the middle of its floor.
fn ends(world: &World) -> Vec<Vec3> {
    let ends = (0..WAGONS).flat_map(|i| {
        let pose = world.pose(wagon(world, i)).unwrap();
        let x = 40.0 - 4.5 * i as f32;
        [x + 2.0, x - 2.0].map(|x| pose.apply(Vec3::new(x, 0.0, 0.3)))
    });
    ends.collect()
}

/// Goes on for some steps. Checks in each that no wagon jerks, or comes off the path it is
/// on. Returns how fast the train was at least and at most, in metres per second.
fn ride(world: &mut World, steps: u32) -> (f32, f32) {
    let paths = world.paths().clone();
    let (mut least, mut most) = (f32::MAX, 0.0f32);
    for _ in 0..steps {
        let before = ends(world);
        let (_, was) = spot(world, 0);
        let on = spot(world, 0).0;
        world.step();
        let (now_on, is) = spot(world, 0);
        for (before, now) in before.iter().zip(ends(world)) {
            let by = before.distance(now);
            // The ends swing out in bends.
            assert!(by < 0.17, "{by} m at {now}");
        }
        for i in 0..WAGONS {
            let (path, distance) = spot(world, i);
            assert_eq!(path, now_on);
            assert!((is - distance - 4.5 * i as f64).abs() < 1e-3);
            let pose = world.pose(wagon(world, i)).unwrap();
            let x = 40.0 - 4.5 * i as f32;
            for axle in [x - 1.5, x + 1.5].map(|x| pose.apply(Vec3::X * x)) {
                let path = paths.get(path).unwrap();
                let away = path.at(path.nearest(axle)).place.distance(axle);
                assert!(away < 0.02, "{away} m at {axle}");
            }
        }
        if on == now_on {
            let speed = (is - was).abs() as f32 * STEPS as f32;
            (least, most) = (least.min(speed), most.max(speed));
        }
    }
    (least, most)
}

fn ride_until(world: &mut World, is_there: impl Fn(&World) -> bool) -> (f32, f32) {
    let (mut least, mut most) = (f32::MAX, 0.0f32);
    for _ in 0..200 * STEPS {
        let (slow, fast) = ride(world, 1);
        (least, most) = (least.min(slow), most.max(fast));
        if is_there(world) {
            return (least, most);
        }
    }
    panic!("it never gets there: {:?}", spot(world, 0));
}

#[test]
fn a_moving_train_takes_another_track_without_losing_speed() {
    let mut world = world(&format!("{TRACKS}{}", train("speed 8 gain 4 runs true")));
    ride(&mut world, 3 * STEPS);
    assert_eq!(spot(&world, 0).0, 0);
    take(&mut world, "exit");
    let (least, most) = ride(&mut world, 1);
    assert_eq!(spot(&world, 0).0, 1);
    // All the way down, to another track that it was never drawn on.
    take(&mut world, "yard");
    let (slow, fast) = ride_until(&mut world, |world| spot(world, 0).0 == 2);
    assert!(least.min(slow) > 7.99 && most.max(fast) < 8.01, "{slow}");
    // All of it was past the bend.
    let back = ends(&world)[2 * WAGONS - 1];
    assert!(back.y < -11.0 && back.y > -13.0, "{back}");
    // It brakes for the end of the last one.
    ride(&mut world, 20 * STEPS);
    let length = world.paths().get(2).unwrap().length();
    assert!((spot(&world, 0).1 - length + 1.5).abs() < 1e-3);
    let front = ends(&world)[0];
    assert!(
        front.distance(Vec3::new(130.5, -40.0, 0.3)) < 0.02,
        "{front}"
    );
}

#[test]
fn a_train_waits_until_all_its_wagons_are_past_the_points() {
    let mut world = world(&format!("{TRACKS}{}", train("speed 8 gain 4 runs true")));
    // Its first wagon has passed the place where both part, and the last one has not.
    ride_until(&mut world, |world| ends(world)[0].x > 75.0);
    assert!(ends(&world)[2 * WAGONS - 1].x < 65.0);
    take(&mut world, "exit");
    // So it goes around once more, and changes as soon as its last wagon is on the shared part.
    let (slow, _) = ride_until(&mut world, |world| spot(world, 0).0 == 1);
    assert!(slow > 7.99, "{slow}");
    let back = ends(&world)[2 * WAGONS - 1];
    assert!(back.x > 11.0 && back.x < 13.0, "{back}");
    let (slow, _) = ride(&mut world, 10 * STEPS);
    assert!(slow > 7.99 && ends(&world)[0].y < -5.0, "{slow}");
}

#[test]
fn a_train_that_goes_back_comes_back_to_its_first_track() {
    let rest = "speed 8 gain 4 runs true ends return";
    let mut world = world(&format!("{TRACKS}{}", train(rest)));
    take(&mut world, "exit");
    ride_until(&mut world, |world| ends(world)[0].y < -50.0);
    // It gets to the end, and comes back with its last wagon first.
    take(&mut world, "rails");
    ride(&mut world, 10 * STEPS);
    let (slow, _) = ride_until(&mut world, |world| spot(world, 0).0 == 0);
    assert!(slow > 7.99, "{slow}");
    // All of it was back on the straight part.
    let front = ends(&world)[0];
    assert!(front.x < 71.0 && front.x > 69.0, "{front}");
    // From there, it goes around the closed one, still backwards.
    let (_, before) = spot(&world, 0);
    let (slow, _) = ride(&mut world, 60 * STEPS);
    assert!(slow > 7.99, "{slow}");
    assert!((before - spot(&world, 0).1 - 480.0).abs() < 0.1);
}

#[test]
fn a_train_changes_while_it_stands_and_keeps_waiting() {
    let stops = "\nentity stop path rails at \"60 0 0\" wait 6
        entity stop path exit at \"80 -30 0\" wait -1";
    let rest = "speed 8 gain 4 runs true";
    let mut world = world(&format!("{TRACKS}{}{stops}", train(rest)));
    ride(&mut world, 8 * STEPS);
    let at = ends(&world);
    take(&mut world, "exit");
    // Its stop let it wait for 6 s, of which more than 2 are left.
    ride(&mut world, STEPS);
    assert_eq!(spot(&world, 0).0, 1);
    assert!(
        ends(&world)
            .iter()
            .zip(&at)
            .all(|(a, b)| a.distance(*b) < 0.02)
    );
    ride(&mut world, 20 * STEPS);
    // The stops of its new path count from then on.
    let there = ends(&world)[0];
    assert!(
        there.distance(Vec3::new(80.0, -32.0, 0.3)) < 0.02,
        "{there}"
    );
    let id = wagon(&world, 0);
    assert_eq!(world.get::<&str>(id, "rides"), Ok("exit"));
    assert_eq!(world.get::<bool>(id, "travelling"), Ok(false));
}

#[test]
fn a_train_stays_on_its_track_if_the_other_one_is_elsewhere() {
    for path in ["far", "nowhere", "yard"] {
        let mut world = world(&format!("{TRACKS}{}", train("speed 8 gain 4 runs true")));
        ride(&mut world, 3 * STEPS);
        take(&mut world, path);
        let (slow, _) = ride(&mut world, 40 * STEPS);
        assert!(slow > 7.99 && spot(&world, 0).0 == 0, "{path}: {slow}");
        // It can still be stopped.
        world.activate(wagon(&world, 0)).unwrap();
        ride(&mut world, 5 * STEPS);
        assert_eq!(ride(&mut world, 1), (0.0, 0.0), "{path}");
    }
}

#[test]
fn a_wagon_left_behind_is_put_on_again_from_another_track() {
    let mut world = world(&format!("{TRACKS}{}", train("speed 8 gain 4 runs true")));
    let lead = |world: &mut World, leader: Option<EntityId>| {
        let id = wagon(world, 3);
        world
            .set(id, "leader", world::Value::Entity(leader))
            .unwrap();
        world.mark_changed(id).unwrap();
    };
    (0..STEPS).for_each(|_| world.step());
    take(&mut world, "exit");
    world.step();
    lead(&mut world, None);
    (0..7 * STEPS).for_each(|_| world.step());
    // It stands on the shared part, and the others are on the way down.
    assert!(ends(&world)[0].y < -5.0);
    let (left, was) = (ends(&world)[6], spot(&world, 3));
    let leader = wagon(&world, 2);
    lead(&mut world, Some(leader));
    world.step();
    assert!(ends(&world)[6].distance(left) < 0.2);
    let far = spot(&world, 2).1 - spot(&world, 3).1;
    for _ in 0..8 * STEPS {
        world.step();
        assert!((spot(&world, 2).1 - spot(&world, 3).1 - far).abs() < 1e-3);
    }
    assert!(spot(&world, 3).1 > was.1 + 30.0 && ends(&world)[6].y < -5.0);
}

#[test]
fn a_saved_train_goes_on_along_its_new_track() {
    let map = format!("{TRACKS}{}", train("speed 8 gain 4 runs true"));
    for (before, path) in [(3, "exit"), (8, "exit"), (3, "yard")] {
        let mut first = world(&map);
        ride(&mut first, before * STEPS);
        take(&mut first, path);
        ride(&mut first, 2 * STEPS);
        let mut second = world(&map);
        second.restore(&first.save()).unwrap();
        for _ in 0..60 {
            ride(&mut first, STEPS / 2);
            ride(&mut second, STEPS / 2);
            assert_eq!(ends(&first), ends(&second));
        }
        assert!(first.save() == second.save());
    }
}

/// Both paths have a stop at the same place, and the train brakes for it in 8 m.
#[test]
fn a_train_that_is_about_to_stop_still_does_after_a_switch() {
    let stops = "\nentity stop path rails at \"65 0 0\" wait -1
        entity stop path exit at \"65 0 0\" wait -1";
    for (left, is_told) in [
        (12.0, true),
        (9.0, true),
        (7.0, true),
        (9.0, false),
        (0.5, false),
    ] {
        let map = train("speed 8 gain 4 runs true");
        let mut world = world(&format!("{TRACKS}{map}{stops}"));
        ride_until(&mut world, |world| ends(world)[0].x > 52.0);
        if is_told {
            world.activate(wagon(&world, 0)).unwrap();
        }
        ride_until(&mut world, |world| ends(world)[0].x > 67.0 - left);
        take(&mut world, "exit");
        ride(&mut world, 10 * STEPS);
        assert_eq!(spot(&world, 0).0, 1);
        let front = ends(&world)[0].x;
        assert!((front - 67.0).abs() < 0.02, "{front} from {left}");
    }
}

#[test]
fn a_train_does_not_brake_hard_for_a_stop_that_it_hears_of_too_late() {
    let stop = "\nentity stop path exit at \"65 0 0\" wait -1 target late
        entity relay name late";
    let mut world = world(&format!(
        "{TRACKS}{}{stop}",
        train("speed 8 gain 4 runs true")
    ));
    ride_until(&mut world, |world| ends(world)[0].x > 66.0);
    take(&mut world, "exit");
    let (slow, _) = ride(&mut world, 5 * STEPS);
    assert!(slow > 7.99 && ends(&world)[0].y < -5.0, "{slow}");
}

#[test]
fn a_train_that_a_script_led_to_another_track_goes_on_from_there() {
    let mut world = world(&format!("{TRACKS}{}", train("speed 8 gain 4")));
    let id = wagon(&world, 0);
    let (exit, _) = world.paths().find("exit").unwrap();
    assert!(world.switch_path(id, exit).unwrap());
    take(&mut world, "exit");
    ride(&mut world, 2);
    assert_eq!(world.get::<&str>(id, "rides"), Ok("exit"));
    world.activate(id).unwrap();
    ride(&mut world, 10 * STEPS);
    assert!(ends(&world)[0].y < -5.0);
}
