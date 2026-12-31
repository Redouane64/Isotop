// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the parts of a map do, a step at a time, without a server.

use mechanisms::MechanismsModule;
use physics_api::{Motion, PlayerState};
use std::time::Duration;
use world::{EntityId, Player, PlayerId, Vec3, World};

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
    world.pose(find(world, name)).unwrap().place().z
}

fn run(world: &mut World, seconds: f32) {
    for _ in 0..(seconds * STEPS as f32).round() as u32 {
        world.step();
    }
}

const PLAYER: PlayerId = PlayerId::from_bits(1);

/// Someone who stands with their feet there.
fn stand(world: &mut World, at: [f32; 3]) {
    let state = PlayerState::at(at.into());
    world.set_players(vec![Player::new(PLAYER, state, Vec3::X)]);
}

/// What a server does when someone is in the way.
fn block(world: &mut World, name: &str) {
    let tick = world.tick();
    let id = find(world, name);
    let before = world.body(id).unwrap().motion.at(tick - 1, world.paths());
    let body = world.body_mut(id).unwrap();
    body.motion = Motion::still(before);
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
    let (start, _) = motion(&world).time().unwrap();
    assert_eq!(start, world.tick() - 1 + STEPS / 4);
    ride(&mut world, 0.2);
    assert_eq!(height(&world, "lift"), 0.0);
    ride(&mut world, 2.1);
    assert_eq!(height(&world, "lift"), 4.0);
    // The way back is known as soon as it arrives.
    let (start, _) = motion(&world).time().unwrap();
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
fn maps_choose_whether_touch_or_the_use_key_starts_things() {
    let button = "box min 5 0 0 max 6 1 1 texture a entity it
        entity button name it target door";
    // Whether touch and use open the door.
    for (properties, by_button, by_door) in [
        ("", [true, false], [false, false]),
        ("touch false", [false, false], [false, false]),
        ("use true", [true, true], [false, true]),
        ("touch false use true", [false, true], [false, true]),
        ("touch true", [true, false], [true, false]),
    ] {
        let maps = [
            (
                format!("{DOOR}\n{button} {properties}"),
                "it",
                5.5,
                by_button,
            ),
            (format!("{DOOR} {properties}"), "door", 0.5, by_door),
        ];
        for (map, name, x, [by_touch, by_use]) in maps {
            let mut touched = world(&map);
            stand(&mut touched, [x, 0.0, 0.0]);
            run(&mut touched, 0.5);
            assert_eq!(height(&touched, "door") > 0.0, by_touch, "{map}");

            let mut used = world(&map);
            let id = find(&used, name);
            used.press(id, PLAYER).unwrap();
            used.release(id).unwrap();
            run(&mut used, 0.5);
            assert_eq!(height(&used, "door") > 0.0, by_use, "{map}");
        }
    }
}

const TRAIN: &str = "box min 0 0 0 max 2 1 0.2 texture a entity train
    entity train name train first a speed 6
    entity stop name a move \"3 0 0\" next b wait 1
    entity stop name b move \"3 0 6\" next c target door
    entity stop name c next a
    box min 9 0 0 max 9.2 1 2 texture a entity door
    entity door name door move \"0 0 2\" speed 10 wait -1";

fn train(world: &World) -> Vec3 {
    world.pose(find(world, "train")).unwrap().place()
}

#[test]
fn a_train_goes_from_stop_to_stop_until_it_is_told_to_stay() {
    let (a, b) = (Vec3::new(3.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 6.0));
    let mut world = world(TRAIN);
    run(&mut world, 3.0);
    assert_eq!(train(&world), Vec3::ZERO);
    activate(&mut world, "train");
    // A quarter of a second until it leaves, and half a second on the way.
    run(&mut world, 0.8);
    assert_eq!(train(&world), a);
    // It waits here for a second, and only for a moment at the others.
    run(&mut world, 0.9);
    assert_eq!(train(&world), a);
    run(&mut world, 1.0);
    assert!(train(&world) != b && height(&world, "door") == 0.0);
    run(&mut world, 0.3);
    assert_eq!((train(&world), height(&world, "door")), (b, 2.0));
    run(&mut world, 1.0);
    let between = train(&world);
    assert!(between.x > 0.0 && between.x < 3.0, "{between}");
    // Told to stay, it still goes on to the next stop.
    activate(&mut world, "train");
    run(&mut world, 30.0);
    assert_eq!(train(&world), Vec3::ZERO);
    // And from there to the one after that.
    activate(&mut world, "train");
    run(&mut world, 0.8);
    assert_eq!(train(&world), a);
    // Told so before it leaves, it does not even leave.
    activate(&mut world, "train");
    run(&mut world, 30.0);
    assert_eq!(train(&world), a);
}

#[test]
fn a_train_reports_what_is_not_a_stop() {
    let map = "isotope-map 1
        spawn at 0 0 0
        box min 0 0 0 max 1 1 1 texture a entity train
        entity train name train first door
        entity stop name a next train
        entity stop name b next a
        box min 5 0 0 max 6 1 1 texture a entity door
        entity door name door";
    let map = map_text::parse(map.as_bytes()).unwrap();
    let mut registry = modules::assemble(&[&MechanismsModule]).unwrap();
    let mut world = World::new(registry.take().unwrap(), Duration::from_millis(16));
    let warnings = game_server::create_entities(&mut world, &map);
    let messages: Vec<_> = warnings.first.iter().map(|w| w.error.to_string()).collect();
    assert_eq!(
        messages,
        [
            r#""first" refers to "door", which is not a "stop""#,
            r#""next" refers to "train", which is not a "stop""#,
        ]
    );
    // It stays where it is.
    activate(&mut world, "train");
    run(&mut world, 1.0);
    assert_eq!(
        world.body(find(&world, "train")).unwrap().motion,
        Motion::default()
    );
}

#[test]
fn a_train_can_run_by_itself_and_ends_at_a_stop_without_a_next_one() {
    let map = TRAIN
        .replace("speed 6", "speed 6 runs true")
        .replace("next c", "");
    let mut world = world(&map);
    run(&mut world, 30.0);
    assert_eq!(train(&world), Vec3::new(3.0, 0.0, 6.0));
    // From the last stop it goes to the first again.
    activate(&mut world, "train");
    run(&mut world, 1.3);
    assert_eq!(train(&world), Vec3::new(3.0, 0.0, 0.0));
}

#[test]
fn a_blocked_train_tries_again() {
    let mut world = world(&TRAIN.replace("wait 1", "wait -1"));
    activate(&mut world, "train");
    run(&mut world, 0.5);
    activate(&mut world, "train");
    for _ in 0..3 {
        block(&mut world, "train");
        let there = train(&world);
        assert!(there.x > 0.0 && there.x < 3.0, "{there}");
        run(&mut world, 0.2);
        assert_eq!(train(&world), there);
        run(&mut world, 0.1);
        assert!(train(&world).x > there.x);
    }
    run(&mut world, 30.0);
    assert_eq!(train(&world), Vec3::new(3.0, 0.0, 0.0));
}

#[test]
fn a_breakable_thing_breaks_once_and_starts_others() {
    let mut world = world(&format!(
        "box min 5 0 0 max 6 1 1 texture a entity glass
        entity breakable name glass target door touch true
        box min 5 3 0 max 6 4 1 texture a entity crate
        entity breakable name crate\n{DOOR}"
    ));
    let (glass, crate_) = (find(&world, "glass"), find(&world, "crate"));
    run(&mut world, 1.0);
    stand(&mut world, [5.5, 3.5, 1.0]);
    run(&mut world, 1.0);
    assert!(world.contains(glass) && world.contains(crate_));
    stand(&mut world, [5.5, 0.5, 1.0]);
    run(&mut world, 1.1);
    assert!(!world.contains(glass));
    assert_eq!(height(&world, "door"), 2.0);
    activate(&mut world, "crate");
    world.step();
    assert!(!world.contains(crate_));
}

#[test]
fn a_blow_breaks_a_thing_unless_the_map_says_otherwise() {
    let mut world = world(&format!(
        "box min 5 0 0 max 6 1 1 texture a entity glass
        entity breakable name glass target door
        box min 5 3 0 max 6 4 1 texture a entity steel
        entity breakable name steel struck false\n{DOOR}"
    ));
    let (glass, steel) = (find(&world, "glass"), find(&world, "steel"));
    stand(&mut world, [0.0, -5.0, 0.0]);
    let player = world.players()[0].id;
    world.strike(glass, 0.0, Vec3::X, Some(player));
    world.strike(steel, 9.0, Vec3::X, Some(player));
    world.step();
    assert!(world.contains(glass) && world.contains(steel));
    world.strike(glass, 0.5, Vec3::ZERO, Some(player));
    world.step();
    assert!(!world.contains(glass));
    // Whoever struck it is behind everything that follows.
    assert_eq!(world.user(find(&world, "door")), Ok(Some(player)));
}

#[test]
fn numbers_of_a_hostile_map_do_no_harm() {
    let mut world = world(
        "box min 0 0 0 max 1 1 1 texture a entity door
        entity door name door move \"1e38 -1e38 0\" speed -5 wait 1e300
        entity relay name a target \"a b door\" wait 1e300 delay 1e300
        entity relay name b target \"a b door\" wait -1e300 delay -1e300
        box min 0 0 0 max 1 1 1 texture a entity train
        entity train name train first s runs true speed 1e300
        entity stop name s next s target train wait -0
        entity trigger min \"9 9 9\" max \"-9 -9 -9\" target a",
    );
    stand(&mut world, [0.0; 3]);
    for name in ["a", "b", "door"] {
        activate(&mut world, name);
    }
    run(&mut world, 5.0);
    let door = world.body(find(&world, "door")).unwrap();
    for tick in [0, world.tick(), u32::MAX] {
        let place = door.motion.at(tick, world.paths()).place();
        assert!(place.abs().max_element() <= 2000.0);
    }
}

#[test]
fn a_train_waits_at_a_stop_even_if_the_next_is_in_the_same_place() {
    let mut world = world(
        "box min 0 0 0 max 2 1 0.2 texture a entity train
        entity train name train first a runs true speed 6
        entity stop name a wait 2 next b
        entity stop name b next c
        entity stop name c move \"3 0 0\"",
    );
    run(&mut world, 1.9);
    assert_eq!(train(&world), Vec3::ZERO);
    run(&mut world, 2.0);
    assert_eq!(train(&world), Vec3::new(3.0, 0.0, 0.0));
}

#[test]
fn a_door_that_starts_away_closes_and_opens_again() {
    let mut world = world(
        "entity door name door starts_away true speed 5 wait 1
        box min 5 0 0 max 6 1 2 texture a entity door
        entity door name gate starts_away true speed 5 wait -1
        box min 5 5 0 max 6 6 2 texture a entity gate",
    );
    world.step();
    assert_eq!(
        world.body(find(&world, "door")).unwrap().motion.time(),
        None
    );
    for _ in 0..2 {
        run(&mut world, 3.0);
        assert_eq!([height(&world, "door"), height(&world, "gate")], [2.5; 2]);
        activate(&mut world, "door");
        activate(&mut world, "gate");
        run(&mut world, 1.0);
        assert_eq!([height(&world, "door"), height(&world, "gate")], [0.0; 2]);
        run(&mut world, 3.0);
        assert_eq!([height(&world, "door"), height(&world, "gate")], [2.5, 0.0]);
        activate(&mut world, "gate");
    }
}

#[test]
fn nobody_touches_what_is_hidden() {
    let mut world = world(
        "entity breakable name pane touch true
        box min 0.5 -1 0 max 1 1 2 texture a entity pane",
    );
    let pane = find(&world, "pane");
    world.body_mut(pane).unwrap().hidden = true;
    stand(&mut world, [0.1, 0.0, 0.0]);
    world.step();
    assert!(world.contains(pane));
    // It still waits to appear.
    world.body_mut(pane).unwrap().hidden = false;
    world.body_mut(pane).unwrap().is_there = false;
    world.step();
    assert!(world.contains(pane));
    world.body_mut(pane).unwrap().is_there = true;
    world.step();
    assert!(!world.contains(pane));
}

#[test]
fn music_goes_on_until_nothing_plays_it_any_more() {
    let mut world = world(
        "entity music name one track calm
        entity music name two track calm on false
        entity music name three track wild on false",
    );
    let playing = |world: &World| world.music().map(|track| track.name().to_owned());
    let mut turn = |name: &str| {
        activate(&mut world, name);
        world.step();
        playing(&world)
    };
    let (calm, wild) = (Some("calm".to_owned()), Some("wild".to_owned()));
    // The same track from two of them.
    assert_eq!(turn("two"), calm);
    assert_eq!(turn("one"), calm);
    assert_eq!(turn("two"), None);
    // The latest is heard, and then the one before it.
    assert_eq!(turn("one"), calm);
    assert_eq!(turn("three"), wild);
    assert_eq!(turn("one"), wild);
    assert_eq!(turn("one"), calm);
    for (name, left) in [("one", wild), ("three", None)] {
        world.remove(find(&world, name)).unwrap();
        assert_eq!(playing(&world), left);
    }
}
