// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the parts of a map do, a step at a time, without a server.

use mechanisms::MechanismsModule;
use physics_api::{Motion, PlayerState};
use std::collections::BTreeSet;
use std::time::Duration;
use world::{
    Carrier, EntityId, Light, OngoingSound, Owner, Player, PlayerId, Shine, SoundArea, Vec3, World,
};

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

/// Players with these numbers, who all stand in the area of `HOLDER`. Whoever is not among
/// them walked away or left the game.
fn inside(world: &mut World, players: &[u64]) {
    let player = |&id: &u64| {
        let state = PlayerState::at(Vec3::new(5.0, id as f32, 0.0));
        Player::new(PlayerId::from_bits(id), state, Vec3::X)
    };
    world.set_players(players.iter().map(player).collect());
}

const HOLDER: &str = "box min 0 0 0 max 1 0.2 2 texture a entity door
    entity door name door move \"0 0 2\" speed 2 wait 1
    entity trigger min \"4 0 0\" max \"6 3 1\" target \"door lamp\" holds true left bell
    entity lamp name lamp on false
    entity lamp name bell on false";

fn shines(world: &World, name: &str) -> bool {
    world.shine(find(world, name)) != Shine::dark()
}

#[test]
fn a_trigger_holds_a_door_open_until_the_last_player_is_gone() {
    // The one that comes first in the map runs first.
    let (shape, rest) = HOLDER.split_once('\n').unwrap();
    let (door, rest) = rest.split_once('\n').unwrap();
    for map in [HOLDER, &format!("{shape}\n{rest}\n{door}")] {
        let mut world = world(map);
        inside(&mut world, &[1]);
        run(&mut world, 1.1);
        for players in [&[1, 2][..], &[2]] {
            inside(&mut world, players);
            for _ in 0..10 * STEPS {
                world.step();
                assert_eq!(height(&world, "door"), 2.0);
            }
            // What can't be held is activated once.
            assert!(shines(&world, "lamp") && !shines(&world, "bell"));
        }
        inside(&mut world, &[]);
        run(&mut world, 0.9);
        assert!(shines(&world, "bell"));
        assert_eq!(height(&world, "door"), 2.0);
        // Someone is back just before it closes.
        inside(&mut world, &[1]);
        run(&mut world, 5.0);
        assert_eq!(height(&world, "door"), 2.0);
        inside(&mut world, &[]);
        run(&mut world, 1.5);
        let closing = height(&world, "door");
        assert!((0.5..1.5).contains(&closing), "{closing}");
        // And now while it does.
        inside(&mut world, &[2]);
        run(&mut world, 5.0);
        assert_eq!(height(&world, "door"), 2.0);
        inside(&mut world, &[]);
        run(&mut world, 2.2);
        assert_eq!(height(&world, "door"), 0.0);
    }
}

#[test]
fn a_held_door_follows_its_own_properties_afterwards() {
    // It is at the other place, and stays there.
    let mut stays = world(&HOLDER.replace("wait 1", "wait -1"));
    inside(&mut stays, &[1]);
    run(&mut stays, 5.0);
    assert_eq!(height(&stays, "door"), 2.0);
    inside(&mut stays, &[]);
    run(&mut stays, 30.0);
    assert_eq!(height(&stays, "door"), 2.0);

    // Without `holds`, it closes on whoever is inside, but still says when they have left.
    let mut world = world(&HOLDER.replace("holds true", ""));
    inside(&mut world, &[1]);
    run(&mut world, 5.0);
    assert_eq!(height(&world, "door"), 0.0);
    assert!(!shines(&world, "bell"));
    inside(&mut world, &[]);
    run(&mut world, 0.1);
    assert!(shines(&world, "bell"));
}

#[test]
fn a_held_lift_and_a_held_swinging_door_wait_too() {
    let map = HOLDER.replace("entity door name door", "entity lift name door");
    let map = map.replace("door lamp", "door leaf")
        + "\nbox min 0 2 0 max 1 2.1 2 texture a entity leaf
           entity swinging_door name leaf angle 90 speed 90 wait 1";
    let mut world = world(&map);
    inside(&mut world, &[1]);
    run(&mut world, 1.5);
    for _ in 0..10 * STEPS {
        world.step();
        assert_eq!(height(&world, "door"), 2.0);
        assert_angle(&world, "leaf", 90.0);
    }
    inside(&mut world, &[]);
    run(&mut world, 2.5);
    assert_eq!(height(&world, "door"), 0.0);
    assert_angle(&world, "leaf", 0.0);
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

#[test]
fn a_button_switches_a_lamp_off_and_on() {
    let mut world = world(
        "box min 0 0 0 max 1 1 1 texture a entity switch
        entity button name switch target lamp wait 0
        entity lamp name lamp
        light at 0 0 3 radius 5 entity lamp",
    );
    let (switch, lamp) = (find(&world, "switch"), find(&world, "lamp"));
    world.step();
    assert_eq!(world.shine(lamp), Shine::default());
    for letters in ["a", "z", "a"] {
        stand(&mut world, [0.5, 0.5, 1.0]);
        run(&mut world, 0.5);
        assert_eq!(world.shine(lamp).letters(), letters);
        stand(&mut world, [5.0, 5.0, 0.0]);
        run(&mut world, 0.5);
    }
    // The lights of anything else stay on.
    assert_eq!(world.shine(switch), Shine::default());
}

#[test]
fn a_lamp_follows_its_properties() {
    let mut world = world("entity lamp name lamp on false pattern zza");
    let lamp = find(&world, "lamp");
    let letters = |world: &mut World| {
        world.step();
        world.shine(lamp).letters().to_owned()
    };
    assert_eq!(letters(&mut world), "a");
    activate(&mut world, "lamp");
    assert_eq!(letters(&mut world), "zza");
    world.set(lamp, "on", false).unwrap();
    assert_eq!(letters(&mut world), "a");
    world.set(lamp, "on", true).unwrap();
    world.set(lamp, "pattern", "mz").unwrap();
    assert_eq!(letters(&mut world), "mz");
    // It stays as it is until the pattern is right again.
    world.set(lamp, "pattern", "Flicker!").unwrap();
    assert_eq!(letters(&mut world), "mz");
    assert_eq!(world.happened().failed.len(), 1);
    world.set(lamp, "pattern", "az").unwrap();
    assert_eq!(letters(&mut world), "az");
    world.remove(lamp).unwrap();
    assert_eq!(letters(&mut world), "a");
}

/// In degrees, seen from above.
fn angle(world: &World, name: &str) -> f32 {
    let pose = world.pose(find(world, name)).unwrap();
    pose.yaw().to_degrees()
}

#[track_caller]
fn assert_angle(world: &World, name: &str, expected: f32) {
    let angle = angle(world, name);
    assert!((angle - expected).abs() < 0.1, "{angle} is not {expected}");
}

/// Uses it with the key for so long.
fn hold(world: &mut World, name: &str, seconds: f32) {
    let id = find(world, name);
    world.press(id, PLAYER).unwrap();
    run(world, seconds);
    world.release(id).unwrap();
}

/// The left end of the door is its hinge.
const SWINGING: &str = "box min 0 0 0 max 1 0.2 2 texture a entity door
    entity swinging_door name door speed 90 wait 1";

#[test]
fn a_swinging_door_opens_away_from_who_uses_it() {
    for (y, expected) in [(-1.0, 90.0), (1.0, -90.0)] {
        for more in ["", " angle -90"] {
            let mut world = world(&format!("{SWINGING}{more}"));
            stand(&mut world, [0.5, y, 0.0]);
            hold(&mut world, "door", 1.1);
            assert_angle(&world, "door", expected);
            // Its edge stays where it is.
            let pose = world.pose(find(&world, "door")).unwrap();
            let hinge = Vec3::new(0.0, 0.1, 1.0);
            assert!(pose.apply(hinge).distance(hinge) < 1e-5);
            run(&mut world, 2.0);
            assert_eq!(angle(&world, "door"), 0.0);
        }
        let one_way = format!("{SWINGING} both_ways false angle 60");
        let mut world = world(&one_way);
        stand(&mut world, [0.5, y, 0.0]);
        hold(&mut world, "door", 1.1);
        assert_angle(&world, "door", 60.0);
    }
}

#[test]
fn two_leaves_open_together_with_or_without_a_player() {
    let leaves = "box min 0 0 0 max 1 0.2 2 texture a entity left
        entity swinging_door name left speed 90 angle -90
        box min 1 0 0 max 2 0.2 2 texture a entity right
        entity swinging_door name right speed 90 hinge \"2 0.1 0\"
        entity relay name both target \"left right\"";
    // Nobody started it, then someone on each side.
    for (y, left) in [(None, -90.0), (Some(1.0), -90.0), (Some(-1.0), 90.0)] {
        let mut world = world(leaves);
        if let Some(y) = y {
            stand(&mut world, [1.0, y, 0.0]);
        }
        let both = find(&world, "both");
        world.activate_by(both, y.map(|_| PLAYER)).unwrap();
        run(&mut world, 1.1);
        assert_angle(&world, "left", left);
        assert_angle(&world, "right", -left);
    }
}

#[test]
fn a_blocked_swinging_door_turns_back() {
    let mut world = world(SWINGING);
    activate(&mut world, "door");
    run(&mut world, 2.5);
    let closing = angle(&world, "door");
    assert!((20.0..70.0).contains(&closing), "{closing}");
    block(&mut world, "door");
    assert!(angle(&world, "door") > closing);
    run(&mut world, 0.9);
    assert_angle(&world, "door", 90.0);
    run(&mut world, 2.1);
    assert_eq!(angle(&world, "door"), 0.0);
}

/// Whether something that stays away has been activated an odd number of times.
fn switched(world: &World, name: &str) -> bool {
    height(world, name) > 0.0
}

#[test]
fn a_lever_tells_others_at_its_ends() {
    let map = |tells: &str| {
        format!(
            "box min 0 0 0 max 0.1 0.1 1 texture a entity lever
            entity lever name lever axis \"0 1 0\" speed 120 target gate {tells}
            box min 5 0 0 max 6 1 1 texture a entity gate
            entity door name gate move \"0 0 1\" speed 36 wait -1"
        )
    };
    // Whether the gate is open after each use of the lever.
    for (tells, expected) in [
        ("", [true, false, true]),
        ("tells_at away", [true, true, false]),
        ("tells_at home", [false, true, true]),
    ] {
        let mut world = world(&map(tells));
        for (i, expected) in expected.into_iter().enumerate() {
            let before = switched(&world, "gate");
            hold(&mut world, "lever", 0.3);
            assert_eq!(switched(&world, "gate"), before, "it is not there yet");
            run(&mut world, 0.5);
            assert_eq!(switched(&world, "gate"), expected, "{tells} {i}");
        }
        // It lies on its side now, and its foot is where it was.
        let pose = world.pose(find(&world, "lever")).unwrap();
        let top = pose.apply(Vec3::new(0.05, 0.05, 1.0));
        let way = Vec3::new(60f32.to_radians().sin(), 0.0, 0.5);
        assert!(
            top.distance(Vec3::new(0.05, 0.05, 0.0) + way) < 1e-3,
            "{top}"
        );
    }
    // One that is stopped on its way tells nobody.
    let mut world = world(&map(""));
    activate(&mut world, "lever");
    run(&mut world, 0.3);
    block(&mut world, "lever");
    run(&mut world, 2.0);
    assert!(!switched(&world, "gate"));
}

const WHEEL: &str = "box min 0 0 0 max 2 2 0.1 texture a entity wheel
    entity wheel name wheel speed 90 angle 450 target gate
    box min 5 0 0 max 6 1 1 texture a entity gate
    entity door name gate move \"0 0 1\" speed 36 wait -1";

#[test]
fn a_wheel_turns_while_someone_holds_it() {
    let mut world = world(WHEEL);
    hold(&mut world, "wheel", 1.0);
    run(&mut world, 1.0);
    assert!((88.0..93.0).contains(&angle(&world, "wheel")));
    // Something in its way does not make it forget that it was turned once around.
    hold(&mut world, "wheel", 3.5);
    let id = find(&world, "wheel");
    world.press(id, PLAYER).unwrap();
    run(&mut world, 0.1);
    block(&mut world, "wheel");
    assert!(!switched(&world, "gate"));
    run(&mut world, 1.0);
    world.release(id).unwrap();
    assert_angle(&world, "wheel", 90.0);
    assert!(switched(&world, "gate"));
    let middle = Vec3::new(1.0, 1.0, 0.0);
    assert!(world.pose(id).unwrap().apply(middle).distance(middle) < 1e-5);
    // Once it is full, the next one who holds it turns it back.
    hold(&mut world, "wheel", 1.0);
    run(&mut world, 1.0);
    assert!(angle(&world, "wheel").abs() < 3.0);
    hold(&mut world, "wheel", 4.1);
    assert_eq!(angle(&world, "wheel"), 0.0);
    assert!(switched(&world, "gate"), "only the far end tells");
}

#[test]
fn a_wheel_that_returns_waits_first() {
    let mut world = world(&WHEEL.replace("angle 450", "wait 1 angle -90"));
    hold(&mut world, "wheel", 0.5);
    let left = angle(&world, "wheel");
    assert!((-50.0..-40.0).contains(&left), "{left}");
    run(&mut world, 0.9);
    assert!((angle(&world, "wheel") - left).abs() < 2.0);
    // Used again in time, it goes on from there.
    hold(&mut world, "wheel", 0.3);
    assert!(angle(&world, "wheel") < left - 20.0);
    run(&mut world, 2.5);
    assert_eq!(angle(&world, "wheel"), 0.0);
    assert!(!switched(&world, "gate"));
}

#[test]
fn a_rotor_turns_on_and_on_until_it_is_switched_off() {
    let map = "box min 0 0 0 max 1 1 0.1 texture a entity fan
        entity rotor name fan speed 90";
    let mut world = world(map);
    run(&mut world, 0.2);
    assert_eq!(angle(&world, "fan"), 0.0);
    run(&mut world, 9.05);
    assert_angle(&world, "fan", 90.0);
    block(&mut world, "fan");
    run(&mut world, 1.25);
    let on = angle(&world, "fan");
    assert!((170.0..180.1).contains(&on), "{on}");
    activate(&mut world, "fan");
    run(&mut world, 1.0);
    assert_angle(&world, "fan", on);
    activate(&mut world, "fan");
    run(&mut world, 1.0);
    assert!(angle(&world, "fan") < -100.0);
    let off = map.replace("speed 90", "on false");
    let mut off = self::world(&off);
    run(&mut off, 1.0);
    assert_eq!(angle(&off, "fan"), 0.0);
}

#[test]
fn nothing_that_turns_is_faster_than_players_can_be_pushed() {
    for (center, axis) in [("0 0 0", "0 0 1"), ("-40 3 1", "0 0 1"), ("1 2 3", "1 1 0")] {
        let map = format!(
            "box min 0 0 0 max 9 1 1 texture a entity fan
            entity rotor name fan speed 680 center \"{center}\" axis \"{axis}\""
        );
        let mut world = world(&map);
        run(&mut world, 1.0);
        let id = find(&world, "fan");
        let mut fastest = 0.0f32;
        for _ in 0..STEPS {
            let before = world.pose(id).unwrap();
            world.step();
            let after = world.pose(id).unwrap();
            for corner in [Vec3::ZERO, Vec3::X * 9.0, Vec3::new(9.0, 1.0, 1.0)] {
                fastest = fastest.max(before.apply(corner).distance(after.apply(corner)));
            }
        }
        assert!((0.4..0.601).contains(&fastest), "{fastest}");
    }
}

const PORTAL: &str = "entity teleporter name portal min \"0 -2 0\" max \"1 2 1\" \
    exit \"9 0 0\" facing 90 keep_speed true target next
    entity relay name next wait 9";

#[test]
fn a_teleporter_sends_one_at_a_time_and_says_who_it_was() {
    let mut world = world(PORTAL);
    let other = PlayerId::from_bits(2);
    let someone = |id, y: f32| {
        let mut player = Player::new(id, PlayerState::at(Vec3::Y * y), Vec3::X);
        player.state.velocity = Vec3::X * 5.0;
        player
    };
    world.set_players(vec![someone(PLAYER, 1.0), someone(other, -1.0)]);
    world.step();
    let sent = *world.player(PLAYER).unwrap();
    assert!(sent.was_put && !world.player(other).unwrap().was_put);
    assert_eq!(sent.state.position, Vec3::X * 9.0);
    // The speed turns with the look.
    assert!(sent.state.velocity.distance(Vec3::Y * 5.0) < 1e-5);
    assert!(sent.direction.distance(Vec3::Y) < 1e-6);
    assert_eq!(world.user(find(&world, "next")), Ok(Some(PLAYER)));
}

#[test]
fn a_teleporter_can_be_turned_off_and_on() {
    let mut world = world(PORTAL);
    let mut is_sent = || {
        activate(&mut world, "portal");
        stand(&mut world, [0.5, 0.0, 0.0]);
        world.step();
        world.players()[0].was_put
    };
    assert_eq!([is_sent(), is_sent(), is_sent()], [false, true, false]);
}

/// What is wrong with the entities of this map.
fn warnings(entities: &str) -> Vec<String> {
    let map = format!("isotope-map 1\nspawn at 0 0 0\n{entities}");
    let map = map_text::parse(map.as_bytes()).unwrap();
    let mut registry = modules::assemble(&[&MechanismsModule]).unwrap();
    let mut world = World::new(registry.take().unwrap(), Duration::from_secs(1) / STEPS);
    let warnings = game_server::create_entities(&mut world, &map).first;
    warnings.iter().map(|w| w.error.to_string()).collect()
}

#[test]
fn a_teleporter_must_lead_out_of_all_others() {
    let warnings = |exits: [&str; 2]| {
        let [a, b] = exits;
        warnings(&format!(
            "entity teleporter name a min \"0 0 0\" max \"1 1 1\" exit \"{a}\"
            entity teleporter name b min \"5 0 0\" max \"6 1 1\" exit \"{b}\""
        ))
    };
    assert!(warnings(["6.5 0 0", "-0.5 0 0"]).is_empty());
    let found = warnings(["4.7 0 0", "5 0.5 -1"]);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].contains("teleporter \"b\""), "{found:?}");
    assert!(found[1].contains("its own area"), "{found:?}");
}

const CAR_LIGHTS: &str = "box min 0 0 0 max 2 2 2 texture a entity car
    entity door name car move \"0 0 2\"
    entity moving_light name front origin \"2 1 1.5\" carrier car radius 6 cone 40 toward \"9 1 1.5\"
    entity moving_light name back origin \"0 1 1\" carrier car color \"255 0 0\" brightness 2 on false";

fn light_of(world: &World, name: &str) -> Option<(Carrier, Light)> {
    let owner = Owner::Entity(find(world, name));
    let shining = world.light_of(owner)?;
    Some((shining.carrier, shining.light))
}

#[test]
fn something_that_moves_has_several_lights() {
    let mut world = world(CAR_LIGHTS);
    world.step();
    let car = Carrier::Entity(find(&world, "car"));
    let front = Light::new([255; 3], 1.0, 6.0).unwrap();
    let front = front.spot(40.0, Vec3::X).unwrap();
    let front = front.at(Vec3::new(1.0, 0.0, 0.5)).unwrap();
    assert_eq!(light_of(&world, "front"), Some((car, front)));
    assert_eq!(light_of(&world, "back"), None);

    activate(&mut world, "back");
    activate(&mut world, "front");
    world.step();
    let back = Light::new([255, 0, 0], 2.0, 8.0).unwrap();
    let back = back.at(Vec3::new(-1.0, 0.0, 0.0)).unwrap();
    assert_eq!(light_of(&world, "back"), Some((car, back)));
    assert_eq!(light_of(&world, "front"), None);

    // It follows its properties, and goes out with what carries it.
    let id = find(&world, "back");
    world.set(id, "radius", 3.0).unwrap();
    world.step();
    assert_eq!(light_of(&world, "back").unwrap().1.radius(), 3.0);
    world.remove(find(&world, "car")).unwrap();
    world.step();
    world.step();
    assert_eq!(world.lights().count(), 0);
    assert!(world.happened().failed.is_empty());
}

#[test]
fn an_editor_knows_the_lights_of_a_map_before_it_runs() {
    let mut world = world(&format!(
        "{CAR_LIGHTS}
        entity moving_light name here origin \"1 2 3\"
        entity moving_light name dark brightness 0"
    ));
    let names = ["front", "back", "here", "dark", "car"];
    let at_rest = names.map(|name| world.light_at_rest(find(&world, name)).unwrap());
    world.step();
    assert_eq!(at_rest, names.map(|name| light_of(&world, name)));
    assert_eq!(
        at_rest.map(|light| light.is_some()),
        [true, false, true, false, false]
    );

    let id = find(&world, "here");
    world.set(id, "cone", 999.0).unwrap();
    assert!(world.light_at_rest(id).is_err());
}

#[test]
fn a_light_can_be_dimmed_until_it_is_dark() {
    let mut world = world("entity moving_light name light");
    world.step();
    assert!(light_of(&world, "light").is_some());
    let id = find(&world, "light");
    for (brightness, is_lit) in [(0.0, false), (0.5, true)] {
        world.set(id, "brightness", brightness).unwrap();
        world.step();
        assert_eq!(light_of(&world, "light").is_some(), is_lit);
        assert!(world.happened().failed.is_empty());
    }
}

#[test]
fn a_light_without_a_carrier_stays_where_it_is() {
    let mut world = world("entity moving_light name light origin \"1 2 3\"");
    world.step();
    let light = Light::new([255; 3], 1.0, 8.0).unwrap();
    let here = Carrier::Place(Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(light_of(&world, "light"), Some((here, light)));
}

#[test]
fn mistakes_in_moving_lights_are_found_in_the_map() {
    for (more, why) in [
        ("carrier relay", "no shapes"),
        ("cone 40 toward \"1 2 3\"", "points nowhere"),
        ("cone 171", "degrees"),
        ("cone -1", "degrees"),
        ("brightness 101", "brightness"),
        ("brightness 0", ""),
        ("radius 51", "radius"),
        ("color \"0 0 256\"", "from 0 to 255"),
        ("toward \"1 2 3\"", ""),
    ] {
        let found = warnings(&format!(
            "entity relay name relay\nentity moving_light origin \"1 2 3\" {more}"
        ));
        match why {
            "" => assert!(found.is_empty(), "{found:?}"),
            _ => assert!(
                found.len() == 1 && found[0].contains(why),
                "{more}: {found:?}"
            ),
        }
    }
}

fn ongoing_of(world: &World, name: &str) -> Option<(Carrier, OngoingSound)> {
    let sounding = world.ongoing_of(Owner::Entity(find(world, name)))?;
    Some((sounding.carrier, sounding.sound.clone()))
}

#[test]
fn a_sound_source_goes_on_in_its_place_or_with_its_carrier() {
    let mut world = world(
        "box min 0 0 0 max 2 2 2 texture a entity car
        entity door name car move \"0 0 2\"
        entity sound_source name engine carrier car sound engine distance 30 volume 0.5 fade 2
        entity sound_source name fan origin \"1 2 3\" sound hum on false",
    );
    world.step();
    let car = Carrier::Entity(find(&world, "car"));
    let engine = OngoingSound::new("engine", 30.0, 0.5, 2.0).unwrap();
    assert_eq!(ongoing_of(&world, "engine"), Some((car, engine)));
    assert_eq!(ongoing_of(&world, "fan"), None);

    activate(&mut world, "fan");
    world.step();
    let here = Carrier::Place(Vec3::new(1.0, 2.0, 3.0));
    let hum = OngoingSound::new("hum", 22.0, 1.0, 0.5).unwrap();
    assert_eq!(ongoing_of(&world, "fan"), Some((here, hum)));

    // It follows its properties as the same sound, and ends with what carries it.
    let engine = find(&world, "engine");
    let number = |world: &World| world.ongoing_of(Owner::Entity(engine)).unwrap().number;
    let before = number(&world);
    world.set(engine, "volume", 0.25).unwrap();
    world.step();
    assert_eq!(number(&world), before);
    assert_eq!(ongoing_of(&world, "engine").unwrap().1.volume(), 0.25);
    world.remove(find(&world, "car")).unwrap();
    activate(&mut world, "fan");
    world.step();
    assert_eq!(world.ongoing().count(), 0);
    assert!(world.happened().failed.is_empty());
}

#[test]
fn a_sound_area_can_be_switched_and_needs_no_sound() {
    let mut world = world(
        "entity sound_area name rain min \"0 0 0\" max \"9 9 9\" sound rain volume 0.5 fade 3
        entity sound_area name hall min \"1 1 1\" max \"4 4 4\" echo 0.75",
    );
    world.step();
    let area = |world: &World, name| world.sound_area(find(world, name)).cloned();
    let corners = [Vec3::ZERO, Vec3::splat(9.0)];
    let rain = SoundArea::new(corners, Some("rain"), 0.5, 0.0, 3.0).unwrap();
    assert_eq!(area(&world, "rain"), Some(rain));
    let corners = [Vec3::ONE, Vec3::splat(4.0)];
    let hall = SoundArea::new(corners, None, 1.0, 0.75, 1.0).unwrap();
    assert_eq!(area(&world, "hall"), Some(hall));
    for is_there in [false, true] {
        activate(&mut world, "rain");
        world.step();
        assert_eq!(area(&world, "rain").is_some(), is_there);
    }
}

#[test]
fn random_sounds_come_after_pauses_at_places_in_their_area() {
    let mut world = world(
        "entity random_sound name drips min \"1 2 3\" max \"4 2 3\" sound \"drip-1 drip-2\" \
         distance 9 least 0.5 most 1.5",
    );
    world.seed_random(7);
    let mut heard = Vec::new();
    let mut listen = |world: &mut World, seconds: u32| {
        for _ in 0..seconds * STEPS {
            world.step();
            assert!(world.sounds().len() <= 1);
            heard.extend(world.sounds().iter().map(|s| (world.tick(), s.clone())));
        }
        std::mem::take(&mut heard)
    };
    let heard = listen(&mut world, 200);
    let ticks = heard.iter().map(|(tick, _)| *tick);
    let pauses = ticks.clone().zip(ticks.skip(1)).map(|(a, b)| b - a);
    let pauses: BTreeSet<u32> = pauses.collect();
    let (least, most) = (STEPS / 2, STEPS * 3 / 2);
    assert!(pauses.iter().all(|pause| (least..=most).contains(pause)));
    assert!(*pauses.first().unwrap() < least + 10 && *pauses.last().unwrap() > most - 10);
    let names: BTreeSet<_> = heard.iter().map(|(_, sound)| sound.name()).collect();
    assert!(names.into_iter().eq(["drip-1", "drip-2"]));
    for (_, sound) in &heard {
        let place = sound.place();
        assert!((1.0..=4.0).contains(&place.x) && (place.y, place.z) == (2.0, 3.0));
        assert_eq!(sound.range(), 9.0);
    }
    let low = heard.iter().filter(|(_, sound)| sound.place().x < 2.5);
    assert!((heard.len() / 4..heard.len() * 3 / 4).contains(&low.count()));

    // A saved game goes on with the same ones.
    let map = "entity random_sound name drips sound a";
    let mut copy = self::world(map);
    copy.restore(&world.save()).unwrap();
    let rest = listen(&mut copy, 10);
    assert!(!rest.is_empty() && rest == listen(&mut world, 10));

    activate(&mut world, "drips");
    assert_eq!(listen(&mut world, 10), []);
}

#[test]
fn mistakes_in_sounds_are_found_in_the_map() {
    let area = "min \"0 0 0\" max \"1 1 1\"";
    for (entity, why) in [
        ("sound_source sound hum".into(), ""),
        ("sound_source".into(), "has to name a file"),
        ("sound_source sound ../hum".into(), "small letters"),
        ("sound_source sound hum carrier relay".into(), "no shapes"),
        ("sound_source sound hum volume 2".into(), "from 0 to 1"),
        ("sound_source sound hum distance 0".into(), "metres"),
        ("sound_source sound hum fade -1".into(), "seconds"),
        (
            "sound_source sound hum origin \"1e9 0 0\"".into(),
            "too far",
        ),
        (format!("sound_area {area}"), ""),
        ("sound_area".into(), "`min`"),
        (format!("sound_area {area} sound A"), "small letters"),
        (format!("sound_area {area} echo 1.5"), "echo"),
        ("random_sound sound drip".into(), ""),
        ("random_sound sound \" \"".into(), "has to name a file"),
        ("random_sound sound \"drip ../a\"".into(), "small letters"),
        ("random_sound sound drip min \"1 0 0\"".into(), "\"min\""),
        ("random_sound sound drip max \"1 0 1e9\"".into(), "too far"),
        ("random_sound sound drip least 0".into(), "\"least\""),
        ("random_sound sound drip least 9 most 8".into(), "\"least\""),
    ] {
        let found = warnings(&format!("entity relay name relay\nentity {entity}"));
        match why {
            "" => assert!(found.is_empty(), "{entity}: {found:?}"),
            _ => assert!(
                found.len() == 1 && found[0].contains(why),
                "{entity}: {found:?}"
            ),
        }
    }
}
