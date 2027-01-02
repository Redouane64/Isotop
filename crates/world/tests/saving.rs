// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a saved world keeps, and what `World::restore` refuses.

use glam::Quat;
use paths::{Path, Paths, Point};
use physics_api::{Bounds, Faces, Follow, Motion, PlayerState, Pose, Turn, Way};
use std::collections::HashSet;
use std::time::Duration;
use world::{
    Ask, Body, Carrier, Detail, EntityId, EntityType, EntityTypes, Error, Free, Item, Light,
    MAX_KEPT, MapEntity, Message, OngoingSound, Owner, Player, PlayerId, Projectile, ScreenPlace,
    ScreenText, Shine, SoundArea, Strength, Track, Value, Vec3, World,
};

const PLAYER: PlayerId = PlayerId::from_bits(1);

fn thing() -> EntityType {
    EntityType::new("thing", "")
        .property("open", false, "")
        .property("speed", 2.0, "")
        .property("text", "", "")
        .property("place", Vec3::ZERO, "")
        .property("friend", None, "")
        // Whoever has logic could hear messages.
        .logic(|_, _| Ok(()))
}

/// A new world of one map: a `thing` for each of these names, all with shapes.
fn world_of(entity_type: EntityType, names: &[&str]) -> World {
    let mut types = EntityTypes::default();
    types.register(entity_type).unwrap();
    let mut world = World::new(types, Duration::from_millis(10));
    let entities = names.iter().enumerate().map(|(i, name)| MapEntity {
        type_name: "thing",
        properties: vec![("name", *name)],
        body: Some(body(i)),
    });
    let warnings = world.create_from_map(&entities.collect::<Vec<_>>());
    assert_eq!(warnings.total, 0);
    world
}

fn new_world() -> World {
    world_of(thing(), &["a", "b", "c"])
}

fn body(mover: usize) -> Body {
    let min = Vec3::X * mover as f32;
    let max = min + Vec3::ONE;
    Body::new(mover, Bounds { min, max })
}

fn find(world: &World, name: &str) -> EntityId {
    world.find(name).next().unwrap()
}

fn restored(saved: &[u8]) -> World {
    let mut world = new_world();
    world.restore(saved).unwrap();
    world
}

fn ball() -> Projectile {
    Projectile {
        model: Item::new("ball").unwrap(),
        position: Vec3::ONE,
        velocity: Vec3::new(5.5, 0.0, 1.0),
        by: Some(PLAYER),
        owner: None,
        falls: true,
        bounces: true,
        after_ticks: Some(90),
    }
}

/// A world where something of everything has happened, and `b` was removed.
fn used_world() -> World {
    let mut world = new_world();
    world.seed_random(7);
    world.random();
    let [a, b, c] = ["a", "b", "c"].map(|name| find(&world, name));
    world.set(a, "open", true).unwrap();
    world.set(a, "speed", -0.5).unwrap();
    world.set(a, "text", "é\0").unwrap();
    world.set(a, "place", Vec3::new(1.0, 2.0, 3.0)).unwrap();
    world.set(a, "friend", c).unwrap();
    world.set(c, "friend", b).unwrap();
    world.remove(b).unwrap();
    world.create("thing").unwrap();
    let late = world.create("thing").unwrap();
    world.set_name(late, "a").unwrap();
    world.strike(a, 3.0, Vec3::Y, None);
    // This one ends before the save, and `a` has not heard of it.
    let ended = Projectile {
        owner: Some(a),
        after_ticks: Some(1),
        ..ball()
    };
    world.launch(ended).unwrap();
    world.launch(ball()).unwrap();
    let motion = Motion::new(Vec3::ZERO, Vec3::Z, 1, 100).unwrap();
    let body = world.body_mut(a).unwrap();
    body.motion = motion;
    body.hidden = true;
    body.loose = true;
    body.free = Some(Free {
        velocity: Vec3::new(3.0, -2.0, 1.0),
        spin: Vec3::Y * 7.5,
        floats: true,
        rests: false,
    });
    body.is_there = false;
    body.pressed = Some(3);
    for (id, track) in [(c, "wild"), (a, "calm")] {
        let track = Track::new(track).unwrap();
        world.set_music(id, Some(track)).unwrap();
    }
    world.set_shine(c, Shine::new("mz").unwrap()).unwrap();
    let strength = Strength::new(0.5, -1.0, 7, 90).unwrap();
    world.set_strength(c, strength).unwrap();
    let text = ScreenText::new("2 : 1").unwrap();
    world.write(ScreenPlace::Top, Some(text), None);
    let values = [Detail::Player(PLAYER), Detail::Value(c.into())];
    world.tell(message("rung", values.into()));
    world.step();
    world.step();
    world
}

#[test]
fn a_world_comes_back_as_it_was() {
    let mut before = used_world();
    let gone: EntityId = before
        .get(find(&before, "c"), "friend")
        .map(Option::unwrap)
        .unwrap();
    let mut after = restored(&before.save());
    assert_eq!(after.save(), before.save());

    assert_eq!(after.steps(), 2);
    assert_eq!(after.count(), 4);
    assert!(after.ids().eq(before.ids()));
    assert!(after.find("a").eq(before.find("a")));
    assert_eq!(after.find("a").count(), 2);
    assert_eq!(after.find("b").count(), 0);
    for id in before.ids() {
        assert_eq!(after.name(id), before.name(id));
        assert!(after.values(id).unwrap().eq(before.values(id).unwrap()));
        assert_eq!(after.body(id), before.body(id));
    }
    let (a, c) = (find(&after, "a"), find(&after, "c"));
    assert_eq!(after.get(a, "friend"), Ok(Some(c)));
    assert_eq!((after.entity_of(0), after.entity_of(1)), (Some(a), None));
    assert_eq!(after.music(), before.music());
    assert_eq!(after.shine(a), Shine::default());
    assert_eq!(after.shine(c).letters(), "mz");
    assert_eq!(after.shine(gone), Shine::dark());
    assert_eq!(after.strength(a), Strength::default());
    assert_eq!(after.strength(c), before.strength(c));
    assert_eq!(after.strength(c).at(u32::MAX), -1.0);
    assert_eq!(after.written(PLAYER), before.written(PLAYER));
    assert_eq!(after.written(PLAYER).len(), 1);

    assert_eq!(after.music().unwrap().name(), "calm");
    for world in [&mut before, &mut after] {
        world.set_music(a, None).unwrap();
        assert_eq!(world.music().unwrap().name(), "wild");
    }

    // It still flies in the same way, but whoever launched it has left.
    let [flying] = after.flying() else {
        panic!("{:?}", after.flying());
    };
    let by = flying.projectile().by;
    assert!(by.is_some() && by != Some(PLAYER));
    assert_eq!(*flying.projectile(), Projectile { by, ..ball() });
    assert_eq!(flying.path(), before.flying()[0].path());
    let end = after.take_flight_end(a).unwrap();
    assert!(end.is_some());
    assert_eq!(before.take_flight_end(a), Ok(end));
    assert_eq!(after.take_flight_end(a), Ok(None));
    let blow = after.take_blow(a).unwrap();
    assert_eq!(blow.unwrap().strength, 3.0);
    assert_eq!(before.take_blow(a), Ok(blow));

    // What comes later is the same too, and nobody gets the id of what was removed.
    assert_eq!(after.random(), before.random());
    after.remove(c).unwrap();
    before.remove(c).unwrap();
    for _ in 0..2 {
        let new = after.create("thing").unwrap();
        assert_eq!(Ok(new), before.create("thing"));
        assert_ne!(new, gone);
    }
    assert!(!after.contains(gone));
}

#[test]
fn what_waits_for_logic_still_waits() {
    let mut before = new_world();
    let a = find(&before, "a");
    let arrived = Motion::new(Vec3::ZERO, Vec3::Z, 0, 1).unwrap();
    before.body_mut(a).unwrap().motion = arrived;
    before.body_mut(a).unwrap().blocked = true;
    before.step();
    before.activate(a).unwrap();
    before.press(a, PLAYER).unwrap();
    before.release(a).unwrap();
    before.mark_changed(a).unwrap();
    before.strike(a, 3.0, Vec3::ZERO, None);

    let mut after = restored(&before.save());
    // Everything is told once, before or after it was saved.
    for is_new in [true, false] {
        assert_eq!(after.take_start(a), Ok(is_new));
        assert_eq!(after.take_arrival(a), Ok(is_new));
        assert_eq!(after.take_activation(a), Ok(is_new));
        assert_eq!(after.take_press(a), Ok(is_new));
        assert_eq!(after.take_release(a), Ok(is_new));
        assert_eq!(after.take_blocked(a), Ok(is_new));
        assert_eq!(after.take_change(a), Ok(is_new));
        let blow = is_new.then_some((None, 3.0));
        assert_eq!(after.take_strike(a), Ok(blow));
        after.body_mut(a).unwrap().blocked = false;
        after = restored(&after.save());
    }
}

#[test]
fn what_flies_keeps_its_owner_unless_they_are_gone() {
    let mut before = new_world();
    let [c, b] = ["c", "b"].map(|name| find(&before, name));
    for owner in [c, b] {
        let owner = Some(owner);
        before.launch(Projectile { owner, ..ball() }).unwrap();
    }
    before.remove(b).unwrap();
    let saved = before.save();
    let after = restored(&saved);
    let owners = after.flying().iter().map(|f| f.projectile().owner);
    assert_eq!(owners.collect::<Vec<_>>(), [Some(c), None]);

    let owner = |bits: u64| [&[1], &bits.to_le_bytes()[..]].concat();
    let bad = replace(&saved, &owner(c.to_bits()), &owner(c.to_bits() + 1));
    let never = Error::BadSave("it refers to an entity that never existed");
    assert_eq!(new_world().restore(&bad), Err(never));
}

#[test]
fn players_have_left_a_restored_world() {
    let mut before = new_world();
    let state = PlayerState::at(Vec3::ZERO);
    let players = || vec![Player::new(PLAYER, state, Vec3::X)];
    before.set_players(players());
    let a = find(&before, "a");
    before.press(a, PLAYER).unwrap();
    assert_eq!(before.take_press(a), Ok(true));
    before.body_mut(a).unwrap().carried_by = Some(PLAYER);
    before.hold(PLAYER, Some(Item::new("lamp").unwrap()));
    let text = ScreenText::new("You win").unwrap();
    before.write(ScreenPlace::Top, Some(text), Some(PLAYER));

    let mut after = restored(&before.save());
    // Someone else with the same number.
    after.set_players(players());
    assert_eq!(after.take_press(a), Ok(false));
    assert_eq!(after.take_release(a), Ok(true));
    assert_eq!(after.user(a), Ok(None));
    assert_eq!(after.held(PLAYER), None);
    assert_eq!(after.written(PLAYER), []);
    // Its logic puts it down when it sees that they have left.
    let carrier = after.body(a).unwrap().carried_by.unwrap();
    assert_eq!(after.player(carrier), None);
}

#[test]
fn a_player_can_come_back_with_another_number() {
    const OTHER: PlayerId = PlayerId::from_bits(2);
    const BACK: PlayerId = PlayerId::from_bits(9);
    let player = |id| Player::new(id, PlayerState::at(Vec3::ZERO), Vec3::X);
    let mut before = new_world();
    before.set_players(vec![player(PLAYER), player(OTHER)]);
    let [a, b, c] = ["a", "b", "c"].map(|name| find(&before, name));
    before.press(a, PLAYER).unwrap();
    before.press(b, OTHER).unwrap();
    for id in [a, b] {
        assert_eq!(before.take_press(id), Ok(true));
    }
    before.body_mut(c).unwrap().carried_by = Some(PLAYER);
    before.hold(PLAYER, Some(Item::new("lamp").unwrap()));
    let text = ScreenText::new("You win").unwrap();
    before.write(ScreenPlace::Top, Some(text), Some(PLAYER));
    before.launch(ball()).unwrap();
    assert_eq!(before.take_touch(a), Ok(Some(PLAYER)));
    before.strike(c, 3.0, Vec3::Y, Some(PLAYER));
    before.strike(c, 4.0, Vec3::Y, Some(OTHER));
    before.strike(c, 5.0, Vec3::Y, None);

    let saved = before.save_with(&[(PLAYER, Some(a))]);
    let mut after = new_world();
    assert_eq!(after.restore_with(&saved, &[BACK]), Ok(vec![Some(a)]));
    assert_eq!(after.save_with(&[(BACK, Some(a))]), saved);
    after.set_players(vec![player(BACK)]);
    assert_eq!(after.user(a), Ok(Some(BACK)));
    assert_eq!(after.user(b), Ok(None));
    assert_eq!(after.body(c).unwrap().carried_by, Some(BACK));
    assert_eq!(after.held(BACK).unwrap().name(), "lamp");
    assert_eq!(after.written(BACK).len(), 1);
    assert_eq!(after.flying()[0].projectile().by, Some(BACK));
    assert_eq!(after.take_touch(a), Ok(None));
    // The other one has let go.
    assert_eq!(after.take_release(b), Ok(true));
    assert_eq!(after.take_release(a), Ok(false));
    after.release(a).unwrap();
    assert_eq!(after.take_release(a), Ok(true));
    assert_eq!(after.take_strike(c), Ok(Some((Some(BACK), 3.0))));
    let (other, strength) = after.take_strike(c).unwrap().unwrap();
    assert!(strength == 4.0 && after.player(other.unwrap()).is_none());
    assert_eq!(after.take_strike(c), Ok(Some((None, 5.0))));
}

fn message(name: &str, values: Vec<Detail>) -> Message {
    Message::new(name, values).unwrap()
}

#[test]
fn messages_wait_for_those_who_have_not_heard_them() {
    const OTHER: PlayerId = PlayerId::from_bits(2);
    const BACK: PlayerId = PlayerId::from_bits(9);
    let mut before = new_world();
    let [a, b, c] = ["a", "b", "c"].map(|name| find(&before, name));
    before.tell(message("heard by all", vec![]));
    for id in [a, b, c] {
        assert!(before.take_message(id).unwrap().is_some());
    }
    let values: [Value; 6] = [
        true.into(),
        1.5.into(),
        "é".into(),
        Vec3::Y.into(),
        c.into(),
        // Nobody ever had this one.
        EntityId::from_bits(u64::MAX).into(),
    ];
    let values = values.map(Detail::Value);
    let players = [PLAYER, OTHER].map(Detail::Player);
    before.tell(message("first", [&players[..], &values].concat()));
    before.tell(message("second", vec![]));
    assert!(before.take_message(b).unwrap().is_some());
    for _ in 0..2 {
        assert!(before.take_message(c).unwrap().is_some());
    }
    // It is gone, but it had its id.
    before.remove(c).unwrap();

    let saved = before.save_with(&[(PLAYER, None)]);
    let is_saved = |name: &str| saved.windows(name.len()).any(|w| w == name.as_bytes());
    assert!(is_saved("first") && !is_saved("heard by all"));
    let mut after = new_world();
    after.restore_with(&saved, &[BACK]).unwrap();
    assert_eq!(after.save_with(&[(BACK, None)]), saved);

    let late = after.create("thing").unwrap();
    let waiting = |world: &World| [a, b, late].map(|id| world.messages_waiting(id).unwrap());
    assert_eq!(waiting(&after), [2, 1, 0]);
    let first = after.take_message(a).unwrap().unwrap();
    assert_eq!(first.name(), "first");
    let [Detail::Player(back), Detail::Player(other), rest @ ..] = first.values() else {
        panic!("{first:?}");
    };
    assert_eq!(*back, BACK);
    assert!(![PLAYER, OTHER, BACK].contains(other));
    assert_eq!(rest[..5], values[..5]);
    assert_eq!(rest[5..], [Detail::Value(Value::Entity(None))]);
    for id in [a, b] {
        assert_eq!(after.take_message(id), Ok(Some(message("second", vec![]))));
        assert_eq!(after.take_message(id), Ok(None));
    }
    // New ones come as before.
    after.tell(message("third", vec![]));
    assert_eq!(waiting(&after), [1, 1, 1]);
}

#[test]
fn messages_that_no_logic_can_hear_are_not_saved() {
    let mut world = world_of(EntityType::new("thing", ""), &["a"]);
    let saved = world.save();
    world.tell(message("unheard", vec![]));
    assert_eq!(world.save(), saved);
}

#[test]
fn messages_that_nobody_could_tell_are_refused() {
    let mut world = new_world();
    let a = find(&world, "a");
    let values = [1234.5.into(), "x".repeat(256).as_str().into(), a.into()];
    let values = values.map(Detail::Value).to_vec();
    world.tell(message("rung", values));
    let saved = world.save();
    new_world().restore(&saved).unwrap();

    let text = |text: &str| [&(text.len() as u32).to_le_bytes(), text.as_bytes()].concat();
    let entity = |bits: u64| [&[0, 4, 1][..], &bits.to_le_bytes()].concat();
    let number = |number: f64| number.to_le_bytes().to_vec();
    let count = |count: u32| [text("rung"), count.to_le_bytes().to_vec()].concat();
    // Seven more than there were.
    let more = [count(10), [0, 0, 1].repeat(7)].concat();
    let wrong = "a message is wrong";
    let never = "it refers to an entity that never existed";
    for (old, new, error) in [
        (text("rung"), text(""), wrong),
        (text("rung"), text(&"x".repeat(65)), wrong),
        (text(&"x".repeat(256)), text(&"x".repeat(257)), wrong),
        (number(1234.5), number(f64::NAN), wrong),
        (count(3), more, wrong),
        // Nobody as a player.
        (count(3), [count(4), vec![1, 0, 0, 0, 0]].concat(), wrong),
        (entity(a.to_bits()), entity(a.to_bits() + 1), never),
    ] {
        let result = new_world().restore(&replace(&saved, &old, &new));
        assert_eq!(result, Err(Error::BadSave(error)));
    }
}

#[test]
fn a_save_has_only_so_many_messages() {
    let mut world = new_world();
    for _ in 0..1025 {
        world.tell(message("rung", vec![]));
    }
    let saved = world.save();
    let mut after = new_world();
    after.restore(&saved).unwrap();
    assert_eq!(after.messages_waiting(find(&after, "a")), Ok(1024));
    assert_eq!(after.save(), saved);

    let one = [&4u32.to_le_bytes()[..], b"rung", &[0; 4]].concat();
    let list = |count: u32| [&count.to_le_bytes()[..], &one.repeat(count as usize)].concat();
    let bad = replace(&saved, &list(1024), &list(1025));
    let error = Error::BadSave("it has too many messages");
    assert_eq!(new_world().restore(&bad), Err(error.clone()));
    // It is refused before any of them is read: this one has a name that is wrong.
    let list = |name: &[u8]| [&1025u32.to_le_bytes()[..], &4u32.to_le_bytes(), name].concat();
    let bad = replace(&bad, &list(b"rung"), &list(&[0xff; 4]));
    assert_eq!(new_world().restore(&bad), Err(error));
}

#[test]
fn an_entity_waits_only_for_messages_that_are_there() {
    let mut world = new_world();
    for _ in 0..77 {
        world.tell(message("rung", vec![]));
    }
    for name in ["b", "c"] {
        let id = find(&world, name);
        while world.take_message(id).unwrap().is_some() {}
    }
    let saved = world.save();
    // After the strikes and before the blow, none of which happened.
    let waiting = |count: u32| [&[0; 4], &count.to_le_bytes()[..], &[0; 16]].concat();
    let bad = replace(&saved, &waiting(77), &waiting(78));
    let error = Error::BadSave("an entity waits for too many messages");
    assert_eq!(new_world().restore(&bad), Err(error));
}

#[test]
fn a_game_keeps_a_few_small_values() {
    let mut world = new_world();
    world.keep("coins", Some(2.0.into())).unwrap();
    world.keep("coins", Some(3.0.into())).unwrap();
    assert_eq!(world.kept()["coins"], 3.0.into());
    world.keep("coins", None).unwrap();
    assert!(world.kept().is_empty());
    let entity = find(&world, "a");
    for (name, value) in [
        ("A", 1.0.into()),
        ("a", f64::NAN.into()),
        ("a", "é".repeat(129).as_str().into()),
        ("a", entity.into()),
    ] {
        let kept = world.keep(name, Some(value));
        assert!(matches!(kept, Err(Error::CantKeep(_))), "{name}");
    }
    for i in 0..MAX_KEPT {
        world.keep(&format!("v{i}"), Some(true.into())).unwrap();
    }
    assert!(world.keep("more", Some(true.into())).is_err());
    world.keep("v0", Some(false.into())).unwrap();
}

#[test]
fn rules_belong_to_the_server_and_not_to_a_saved_world() {
    let mut world = new_world();
    let without = world.save();
    world.set_rule("minutes", Some(5.0.into())).unwrap();
    assert!(world.save() == without && world.kept().is_empty());
    world.restore(&without).unwrap();
    assert_eq!(world.rule("minutes"), Some(&5.0.into()));
    assert_eq!(world.rules().len(), 1);
    let entity = find(&world, "a");
    for (name, value) in [("A", 1.0.into()), ("a", entity.into())] {
        let set = world.set_rule(name, Some(value));
        assert!(matches!(set, Err(Error::BadRule(_))), "{name}");
    }
    world.set_rule("minutes", None).unwrap();
    assert_eq!(world.rule("minutes"), None);
}

#[test]
fn logic_can_only_ask_for_a_few_things_at_once() {
    let mut world = new_world();
    for _ in 0..3 {
        world.ask(Ask::Load(None));
    }
    assert_eq!(world.take_asks(), [Ask::Load(None)]);
    for i in 0..1000 {
        world.ask(Ask::Save(i.to_string()));
    }
    assert!(world.asks().len() < 20);
}

#[test]
fn a_type_can_change_a_little() {
    let saved = used_world().save();
    let changed = EntityType::new("thing", "")
        .property("place", Vec3::ZERO, "")
        .state("count", 5.0, "New")
        .property("speed", 2.0, "");
    let names = ["a", "b", "c"];
    let mut world = world_of(changed, &names);
    world.restore(&saved).unwrap();
    let a = find(&world, "a");
    let values: Vec<_> = world.values(a).unwrap().map(|(_, v)| v.clone()).collect();
    assert_eq!(
        values,
        [
            Vec3::new(1.0, 2.0, 3.0).into(),
            5.0.into(),
            Value::Number(-0.5)
        ]
    );

    let other_kind = EntityType::new("thing", "").property("speed", "fast", "");
    let wrong = Error::WrongKind {
        property: "speed".into(),
        holds: "text",
    };
    assert_eq!(world_of(other_kind, &names).restore(&saved), Err(wrong));

    let mut types = EntityTypes::default();
    types.register(EntityType::new("other", "")).unwrap();
    let mut world = World::new(types, Duration::from_millis(10));
    let unknown = Error::UnknownType("thing".into());
    assert_eq!(world.restore(&saved), Err(unknown));
}

#[test]
fn shapes_that_the_map_lacks_are_refused() {
    let saved = used_world().save();
    let mut world = world_of(thing(), &["a", "b"]);
    let lacks = Error::BadSave("the map lacks the shapes of an entity");
    assert_eq!(world.restore(&saved), Err(lacks));
}

/// The save with the only place that has these bytes changed.
fn replace(saved: &[u8], old: &[u8], new: &[u8]) -> Vec<u8> {
    let places: Vec<_> = (0..=saved.len() - old.len())
        .filter(|at| saved[*at..].starts_with(old))
        .collect();
    let [at] = places[..] else {
        panic!("{places:?}");
    };
    [&saved[..at], new, &saved[at + old.len()..]].concat()
}

#[test]
fn ids_that_nobody_had_are_neither_saved_nor_restored() {
    let mut world = new_world();
    let [a, b] = ["a", "b"].map(|name| find(&world, name));
    world.set(a, "friend", b).unwrap();
    let saved = world.save();
    let never = Error::BadSave("it refers to an entity that never existed");
    for (index, generation) in [(3u64, 0u64), (1, 1), (u32::MAX.into(), 0)] {
        let bits = index << 32 | generation;
        // A value begins with its kind, and an optional one with a 1.
        let value = |bits: u64| [&[4, 1][..], &bits.to_le_bytes()].concat();
        let bad = replace(&saved, &value(b.to_bits()), &value(bits));
        assert_eq!(new_world().restore(&bad), Err(never.clone()));

        world.set(a, "friend", EntityId::from_bits(bits)).unwrap();
        assert_eq!(
            restored(&world.save()).get(a, "friend"),
            Ok(None::<EntityId>)
        );
    }
}

#[test]
fn music_needs_an_entity_that_plays_it() {
    let mut world = new_world();
    let [a, b] = ["a", "b"].map(|name| find(&world, name));
    for id in [a, b] {
        let track = Track::new("wild").unwrap();
        world.set_music(id, Some(track)).unwrap();
    }
    let saved = world.save();
    let entry = |bits: u64| [&bits.to_le_bytes(), &4u32.to_le_bytes()[..], b"wild"].concat();
    let wrong = Error::BadSave("the entity that plays its music is wrong");
    for bits in [a.to_bits(), a.to_bits() + 1, u64::MAX] {
        let bad = replace(&saved, &entry(b.to_bits()), &entry(bits));
        assert_eq!(new_world().restore(&bad), Err(wrong.clone()));
    }
    world.remove(a).unwrap();
    world.remove(b).unwrap();
    assert_eq!(world.music(), None);
    assert_eq!(restored(&world.save()).music(), None);
    let track = Track::new("wild").unwrap();
    assert_eq!(world.set_music(a, Some(track)), Err(Error::Removed(a)));
}

#[test]
fn lights_need_an_entity_that_they_belong_to() {
    let mut world = new_world();
    let [a, b] = ["a", "b"].map(|name| find(&world, name));
    for id in [a, b] {
        world.set_shine(id, Shine::new("azaz").unwrap()).unwrap();
    }
    let saved = world.save();
    let entry = |bits: u64, letters: &[u8; 4]| {
        [&bits.to_le_bytes(), &4u32.to_le_bytes()[..], letters].concat()
    };
    let good = entry(b.to_bits(), b"azaz");
    let wrong = Error::BadSave("the entity of its lights is wrong");
    for bits in [a.to_bits(), b.to_bits() + 1, u64::MAX] {
        let bad = replace(&saved, &good, &entry(bits, b"azaz"));
        assert_eq!(new_world().restore(&bad), Err(wrong.clone()));
    }
    let bad = replace(&saved, &good, &entry(b.to_bits(), b"azAz"));
    let wrong = Error::BadSave("how its lights shine is wrong");
    assert_eq!(new_world().restore(&bad), Err(wrong));

    world.remove(b).unwrap();
    let mut after = restored(&world.save());
    for world in [&mut world, &mut after] {
        assert_eq!(world.shine(a).letters(), "azaz");
        assert_eq!(world.shine(b), Shine::dark());
        // Another one in its place has lights of its own.
        let new = world.create("thing").unwrap();
        assert_eq!(world.shine(new), Shine::default());
    }
}

#[test]
fn a_strength_needs_an_entity_and_numbers_that_one_can_have() {
    let mut world = new_world();
    let a = find(&world, "a");
    let strength = Strength::new(1.0, 0.25, 7, 90).unwrap();
    world.set_strength(a, strength).unwrap();
    let saved = world.save();
    let entry = |bits: u64, to: f32, ticks: u32| {
        let numbers = [1f32.to_le_bytes(), to.to_le_bytes(), 7u32.to_le_bytes()];
        [
            &bits.to_le_bytes(),
            numbers.as_flattened(),
            &ticks.to_le_bytes(),
        ]
        .concat()
    };
    let good = entry(a.to_bits(), 0.25, 90);
    let (place, number) = (
        "the entity of its forces is wrong",
        "how strong its forces are is wrong",
    );
    for (bad, why) in [
        (entry(u64::MAX, 0.25, 90), place),
        (entry(a.to_bits(), 1.5, 90), number),
        (entry(a.to_bits(), f32::NAN, 90), number),
        (entry(a.to_bits(), 0.25, 65_536), number),
    ] {
        let bad = replace(&saved, &good, &bad);
        assert_eq!(new_world().restore(&bad), Err(Error::BadSave(why)));
    }
}

fn lamp() -> Light {
    let light = Light::new([1, 2, 3], 41.5, 12.25).unwrap();
    let light = light.spot(77.5, Vec3::new(1.0, 2.0, 3.0)).unwrap();
    light.at(Vec3::new(0.0, 33.5, 0.0)).unwrap()
}

#[test]
fn lights_that_move_go_on_shining() {
    const OTHER: PlayerId = PlayerId::from_bits(2);
    const BACK: PlayerId = PlayerId::from_bits(9);
    let player = |id| Player::new(id, PlayerState::at(Vec3::ZERO), Vec3::X);
    let mut before = new_world();
    before.set_players(vec![player(PLAYER), player(OTHER)]);
    before.step();
    let [a, b, c] = ["a", "b", "c"].map(|name| find(&before, name));
    let flying = before.launch(ball()).unwrap();
    let place = Carrier::Place(Vec3::Y);
    for (owner, carrier) in [
        (Owner::Player(PLAYER), Carrier::Player(PLAYER)),
        (Owner::Player(OTHER), place),
        (Owner::Entity(a), Carrier::Entity(c)),
        (Owner::Entity(b), Carrier::Player(OTHER)),
        (Owner::Entity(c), Carrier::Flight(flying)),
        (Owner::Flight(flying), place),
    ] {
        before.set_light(owner, carrier, lamp()).unwrap();
    }
    before.flash_light(place, lamp(), 9.0).unwrap();
    assert_eq!(before.lights().count(), 7);

    let saved = before.save_with(&[(PLAYER, None)]);
    let mut after = new_world();
    after.restore_with(&saved, &[BACK]).unwrap();
    assert_eq!(after.save_with(&[(BACK, None)]), saved);
    after.set_players(vec![player(BACK)]);
    after.step();
    assert_eq!(after.lights().count(), 2);
    let own = after.light_of(Owner::Player(BACK)).unwrap();
    assert_eq!((own.light, own.carrier), (lamp(), Carrier::Player(BACK)));
    let old = before.light_of(Owner::Entity(a));
    assert_eq!(old.unwrap().since, 1);
    assert_eq!(after.light_of(Owner::Entity(a)), old);

    // Whoever doesn't come back takes their light along.
    let mut without = restored(&saved);
    without.step();
    assert_eq!(without.lights().count(), 1);
}

#[test]
fn moving_lights_that_no_world_has_are_refused() {
    let mut world = new_world();
    let [a, b] = ["a", "b"].map(|name| find(&world, name));
    let place = Carrier::Place(Vec3::X * 88.5);
    for (id, carrier) in [(a, Carrier::Entity(b)), (b, place)] {
        world.set_light(Owner::Entity(id), carrier, lamp()).unwrap();
    }
    let saved = world.save();
    let refused = |old: &[u8], new: &[u8], why| {
        let bad = replace(&saved, old, new);
        assert_eq!(new_world().restore(&bad), Err(Error::BadSave(why)));
    };
    let wrong = "a moving light is wrong";
    let far = [f32::NAN, 1e9].map(f32::to_le_bytes);
    for far in far {
        refused(&88.5f32.to_le_bytes(), &far, wrong);
    }
    // No player, and then an entity.
    let who = |id: u64| [&[0, 0, 0, 0, 1], &id.to_le_bytes()[..]].concat();
    let both = |owner, carrier| [who(owner), who(carrier)].concat();
    let (good, no_one) = (
        both(a.to_bits(), b.to_bits()),
        "what has a moving light is wrong",
    );
    for bad in [b.to_bits() + 1, u64::MAX] {
        refused(&good, &both(a.to_bits(), bad), no_one);
        refused(&good, &both(bad, b.to_bits()), no_one);
    }
    // Each has one light at most.
    refused(&good, &both(b.to_bits(), b.to_bits()), no_one);

    // Only one light, so that its numbers are there once.
    world.take_light(Owner::Entity(a));
    let saved = world.save();
    for (number, limit) in [
        (41.5f32, 100.5),
        (12.25, 50.5),
        (33.5, 100.5),
        (77.5, 170.5),
    ] {
        for bad in [f32::NAN, limit] {
            let bad = replace(&saved, &number.to_le_bytes(), &bad.to_le_bytes());
            assert_eq!(new_world().restore(&bad), Err(Error::BadSave(wrong)));
        }
    }
    let place = 88.5f32.to_le_bytes();
    let since = |tick: u32| [&place[..], &[0; 8], &tick.to_le_bytes()].concat();
    let bad = replace(&saved, &since(0), &since(1));
    assert_eq!(new_world().restore(&bad), Err(Error::BadSave(wrong)));
}

fn hum() -> OngoingSound {
    OngoingSound::new("hum", 41.5, 0.625, 12.25).unwrap()
}

fn hall() -> SoundArea {
    let corners = [Vec3::splat(-33.5), Vec3::new(45.25, 1.0, 1.0)];
    SoundArea::new(corners, Some("rain"), 0.5625, 0.375, 6.75).unwrap()
}

#[test]
fn sounds_go_on_in_a_restored_world() {
    const OTHER: PlayerId = PlayerId::from_bits(2);
    const BACK: PlayerId = PlayerId::from_bits(9);
    let player = |id| Player::new(id, PlayerState::at(Vec3::ZERO), Vec3::X);
    let mut before = new_world();
    before.set_players(vec![player(PLAYER), player(OTHER)]);
    before.step();
    let [a, b, c] = ["a", "b", "c"].map(|name| find(&before, name));
    let flying = before.launch(ball()).unwrap();
    let place = Carrier::Place(Vec3::Y);
    for (owner, carrier) in [
        (Owner::Player(PLAYER), Carrier::Player(PLAYER)),
        (Owner::Player(OTHER), place),
        (Owner::Entity(a), Carrier::Entity(c)),
        (Owner::Entity(b), Carrier::Player(OTHER)),
        (Owner::Entity(c), Carrier::Flight(flying)),
        (Owner::Flight(flying), place),
    ] {
        before.set_ongoing(owner, carrier, hum()).unwrap();
    }
    before.set_sound_area(b, Some(hall())).unwrap();

    let saved = before.save_with(&[(PLAYER, None)]);
    let mut after = new_world();
    after.restore_with(&saved, &[BACK]).unwrap();
    assert_eq!(after.save_with(&[(BACK, None)]), saved);
    after.set_players(vec![player(BACK)]);
    after.step();
    let of = |world: &World, owner| {
        let sounding = world.ongoing_of(owner)?;
        Some((sounding.carrier, sounding.sound.clone()))
    };
    let own = of(&after, Owner::Player(BACK));
    assert_eq!(own, Some((Carrier::Player(BACK), hum())));
    let carried = of(&after, Owner::Entity(a));
    assert_eq!(carried, Some((Carrier::Entity(c), hum())));
    assert_eq!(after.ongoing().count(), 2);
    assert_eq!(after.sound_area(b), Some(&hall()));

    // No number is used twice, also not by what comes later.
    after.set_sound_area(a, Some(hall())).unwrap();
    after.set_ongoing(Owner::Entity(c), place, hum()).unwrap();
    let areas = after.sound_areas().map(|(number, _)| number);
    let numbers = after.ongoing().map(|sounding| sounding.number).chain(areas);
    assert_eq!(numbers.collect::<HashSet<_>>().len(), 5);

    // Whoever doesn't come back takes their sound along.
    let mut without = restored(&saved);
    without.step();
    assert_eq!(without.ongoing().count(), 1);
}

#[test]
fn sounds_that_no_world_has_are_refused() {
    let mut world = new_world();
    let [a, b] = ["a", "b"].map(|name| find(&world, name));
    let place = Carrier::Place(Vec3::X * 88.5);
    for (id, carrier) in [(a, Carrier::Entity(b)), (b, place)] {
        let owner = Owner::Entity(id);
        world.set_ongoing(owner, carrier, hum()).unwrap();
    }
    let refused = |saved: &[u8], old: &[u8], new: &[u8], why| {
        let bad = replace(saved, old, new);
        assert_eq!(new_world().restore(&bad), Err(Error::BadSave(why)));
    };
    let saved = world.save();
    let who = |id: u64| [&[0, 0, 0, 0, 1], &id.to_le_bytes()[..]].concat();
    let both = |owner, carrier| [who(owner), who(carrier)].concat();
    let (good, no_one) = (
        both(a.to_bits(), b.to_bits()),
        "what has a sound that goes on is wrong",
    );
    for bad in [
        both(a.to_bits(), u64::MAX),
        both(u64::MAX, b.to_bits()),
        // Each has one at most.
        both(b.to_bits(), b.to_bits()),
    ] {
        refused(&saved, &good, &bad, no_one);
    }
    let number = |old: f32, new: f32| (old.to_le_bytes(), new.to_le_bytes());
    let (old, new) = number(88.5, f32::NAN);
    refused(&saved, &old, &new, "a sound that goes on is wrong");

    // Only one sound, so that its numbers are there once.
    world.take_ongoing(Owner::Entity(a));
    let saved = world.save();
    for (old, new) in [
        number(41.5, 0.0),
        number(0.625, 1.5),
        number(12.25, f32::NAN),
    ] {
        refused(&saved, &old, &new, "a sound that goes on is wrong");
    }
    refused(&saved, b"hum", b"../", "a sound that goes on is wrong");

    world.take_ongoing(Owner::Entity(b));
    world.set_sound_area(b, Some(hall())).unwrap();
    let saved = world.save();
    for (old, new) in [
        number(45.25, -40.0),
        number(0.5625, 1.5),
        number(0.375, -1.0),
        number(6.75, 61.0),
    ] {
        refused(&saved, &old, &new, "an area with a sound is wrong");
    }
    let entry = |id: u64| {
        [
            id.to_le_bytes(),
            [(-33.5f32).to_le_bytes(); 2].concat().try_into().unwrap(),
        ]
        .concat()
    };
    let why = "the entity of an area with a sound is wrong";
    refused(&saved, &entry(b.to_bits()), &entry(u64::MAX), why);

    world.set_sound_area(a, Some(hall())).unwrap();
    let saved = world.save();
    refused(&saved, &entry(b.to_bits()), &entry(a.to_bits()), why);
}

#[test]
fn values_that_no_world_holds_are_refused() {
    let mut world = new_world();
    let a = find(&world, "a");
    world.set(a, "speed", 1234.5).unwrap();
    let body = world.body_mut(a).unwrap();
    body.motion = Motion::still(Vec3::X * 77.25);
    body.free = Some(Free {
        spin: Vec3::Z * 7.125,
        ..Free::default()
    });
    let saved = world.save();
    let not_finite = Error::NotFinite {
        property: "speed".into(),
    };
    let number = 1234.5f64.to_le_bytes();
    let bad = replace(&saved, &number, &f64::NAN.to_le_bytes());
    assert_eq!(new_world().restore(&bad), Err(not_finite));
    for far in [f32::NAN, 1e30] {
        let too_far = Error::BadSave("a motion leads too far away");
        for number in [77.25f32, 7.125] {
            let bad = replace(&saved, &number.to_le_bytes(), &far.to_le_bytes());
            assert_eq!(new_world().restore(&bad), Err(too_far.clone()));
        }
    }
}

/// Every kind of way.
fn motions() -> Vec<Motion> {
    let turn = Quat::from_rotation_y(0.7);
    let pose = Pose::new(Vec3::X, turn, Vec3::new(1.0, 2.0, 3.0)).unwrap();
    let turns = |to| Turn {
        base: pose,
        axis: Vec3::ONE,
        from: 0.5,
        to,
        start: 3,
        speed: 0.01,
    };
    let follow = Follow {
        path: 1,
        home: 2.0,
        home_path: 0,
        from: 1.0 / 3.0,
        to: 9.0,
        start: 4,
        enter: 0.05,
        speed: 0.1,
        gain: 0.001,
        axles: 1.5,
        faces: Faces::Everywhere,
    };
    let endless = Follow {
        to: f64::INFINITY,
        faces: Faces::Sides,
        ..follow
    };
    vec![
        Motion::still(pose),
        Motion::line(pose, Vec3::Z, 2, 0.1),
        Motion::tumbling(Pose::HOME.around(pose.pivot()), pose, 3, 40).unwrap(),
        Motion::turning(turns(-4.0)).unwrap(),
        Motion::turning(turns(f32::INFINITY)).unwrap(),
        follow.into(),
        endless.into(),
        Motion::broken(pose, 5),
    ]
}

fn paths(count: usize) -> Paths {
    let points = [0.0, 20.0].map(|x| Point {
        place: Vec3::new(x, 0.0, 0.0),
        radius: None,
    });
    let path = Path::new(&points, false).unwrap();
    vec![path; count].into_iter().collect()
}

#[test]
fn every_way_to_move_goes_on_in_a_restored_world() {
    for motion in motions() {
        let mut before = new_world();
        before.set_paths(paths(2));
        let a = find(&before, "a");
        before.body_mut(a).unwrap().motion = motion;
        for _ in 0..20 {
            before.step();
        }
        let saved = before.save();
        let mut after = new_world();
        after.set_paths(paths(2));
        after.restore(&saved).unwrap();
        assert_eq!(after.body(a).unwrap().motion, motion);
        assert_eq!(after.pose(a), before.pose(a));

        // Whatever is damaged leads nowhere that no motion can.
        for at in 0..saved.len() {
            let mut bad = saved.clone();
            bad[at] ^= 0xff;
            if after.restore(&bad).is_ok() {
                for id in after.ids() {
                    let place = after.pose(id).unwrap().place();
                    assert!(place.is_finite(), "{motion:?}, byte {at}");
                }
            }
        }
        // In a map with fewer paths.
        let mut other = new_world();
        other.set_paths(paths(1));
        let lacks = Error::BadSave("the map lacks a path that something follows");
        let result = match motion.way() {
            Way::Follow(_) => Err(lacks),
            _ => Ok(()),
        };
        assert_eq!(other.restore(&saved), result);
    }
}

#[test]
fn damaged_bytes_change_nothing() {
    let saved = used_world().save();
    let new = new_world().save();
    let mut world = new_world();
    for length in 0..saved.len() {
        assert!(world.restore(&saved[..length]).is_err(), "{length}");
    }
    let longer = [&saved[..], &[0]].concat();
    assert!(world.restore(&longer).is_err());
    assert_eq!(world.save(), new);

    let mut refused = 0;
    for at in 0..saved.len() {
        for change in [1, 0x80, 0xff] {
            let mut bad = saved.clone();
            bad[at] ^= change;
            let mut world = new_world();
            match world.restore(&bad) {
                Ok(()) => assert_eq!(restored(&world.save()).save(), world.save()),
                Err(_) => {
                    refused += 1;
                    assert_eq!(world.save(), new, "byte {at}");
                }
            }
        }
    }
    assert!(refused > saved.len());
}

/// Millions of players would fit in a file, and each entity looks through all of them.
#[test]
fn a_save_has_only_so_many_players() {
    let saved = new_world().save();
    let with_players = |count: u32| {
        // None uses, holds or controls anything or has a text.
        let players = vec![0; count as usize * (3 + ScreenPlace::ALL.len())];
        [&saved[..4], &count.to_le_bytes(), &players, &saved[8..]].concat()
    };
    new_world().restore(&with_players(256)).unwrap();
    let error = new_world().restore(&with_players(257)).unwrap_err();
    assert_eq!(error, Error::BadSave("it has too many players"));
}
