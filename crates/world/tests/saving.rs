// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a saved world keeps, and what `World::restore` refuses.

use glam::Quat;
use paths::{Path, Paths, Point};
use physics_api::{Bounds, Faces, Follow, Motion, PlayerState, Pose, Turn, Way};
use save_format::{self as file, FORMAT, Ref, State, Who, encode, read_state};
use std::collections::HashSet;
use std::time::Duration;
use world::{
    Ask, Body, Carrier, Detail, EntityId, EntityType, EntityTypes, Error, Free, Item, Light,
    LookLimits, MAX_ENTITIES, MAX_KEPT, MapEntity, Message, OngoingSound, Owner, Player, PlayerId,
    Projectile, Restored, ScreenPlace, ScreenText, Shine, SoundArea, Strength, Track, Value, Vec3,
    View, World,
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

fn restored(saved: &State) -> World {
    let mut world = new_world();
    world.restore(saved).unwrap();
    world
}

/// The save with something changed.
fn with(saved: &State, change: impl FnOnce(&mut State)) -> State {
    let mut saved = saved.clone();
    change(&mut saved);
    saved
}

#[track_caller]
fn refused(saved: &State, error: Error) {
    let mut world = new_world();
    let new = world.save();
    assert_eq!(world.restore(saved), Err(error));
    assert_eq!(world.save(), new);
}

#[track_caller]
fn bad_save(saved: &State, why: &'static str) {
    refused(saved, Error::BadSave(why));
}

/// Restores a save of which something is left out. Returns whether that is a change.
fn without_something(saved: &State) -> (World, bool) {
    let mut world = new_world();
    let restored = world.restore_with(saved, &[], true).unwrap();
    (world, restored.has_changed)
}

/// That both have the same entities in the same order, whatever their ids are.
fn assert_same_entities(before: &World, after: &World) {
    let [old, new]: [Vec<_>; 2] = [before, after].map(|world| world.ids().collect());
    assert_eq!(old.len(), new.len());
    for (a, b) in old.iter().zip(&new) {
        assert_eq!(after.name(*b), before.name(*a));
        assert_eq!(after.body(*b).ok(), before.body(*a).ok());
        for (then, now) in before.values(*a).unwrap().zip(after.values(*b).unwrap()) {
            let (Value::Entity(Some(then)), Value::Entity(Some(now))) = (then.1, now.1) else {
                assert_eq!(then, now);
                continue;
            };
            let place = |ids: &[EntityId], id| ids.iter().position(|other| other == id);
            assert_eq!(place(&old, then), place(&new, now));
        }
    }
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
    let saved = before.save();
    let mut after = new_world();
    let result = after.restore_with(&saved, &[], false);
    assert_eq!(result, Ok(Restored::default()));
    assert_eq!(after.save(), saved);

    assert_eq!(after.steps(), 2);
    assert_eq!(after.count(), 4);
    assert_same_entities(&before, &after);
    assert_eq!(after.find("a").count(), 2);
    assert_eq!(after.find("b").count(), 0);
    let (a, c) = (find(&after, "a"), find(&after, "c"));
    let old_c = find(&before, "c");
    let gone: EntityId = after.get(c, "friend").map(Option::unwrap).unwrap();
    assert!(!after.contains(gone));
    assert_eq!(after.get(a, "friend"), Ok(Some(c)));
    assert_eq!((after.entity_of(0), after.entity_of(1)), (Some(a), None));
    assert_eq!(after.music(), before.music());
    assert_eq!(after.shine(a), Shine::default());
    assert_eq!(after.shine(c).letters(), "mz");
    assert_eq!(after.shine(gone), Shine::dark());
    assert_eq!(after.strength(a), Strength::default());
    assert_eq!(after.strength(c), before.strength(old_c));
    assert_eq!(after.strength(c).at(u32::MAX), -1.0);
    assert_eq!(after.written(PLAYER), before.written(PLAYER));
    assert_eq!(after.written(PLAYER).len(), 1);

    assert_eq!(after.music().unwrap().name(), "calm");
    for world in [&mut before, &mut after] {
        world.set_music(find(world, "a"), None).unwrap();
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
    let old_a = find(&before, "a");
    let end = after.take_flight_end(a).unwrap();
    assert!(end.is_some());
    assert_eq!(before.take_flight_end(old_a), Ok(end));
    assert_eq!(after.take_flight_end(a), Ok(None));
    let blow = after.take_blow(a).unwrap();
    assert_eq!(blow.unwrap().strength, 3.0);
    assert_eq!(before.take_blow(old_a), Ok(blow));

    assert_eq!(after.random(), before.random());
}

#[test]
fn nobody_gets_the_id_of_what_was_removed() {
    let mut before = new_world();
    let [a, b, c] = ["a", "b", "c"].map(|name| find(&before, name));
    let late = before.create("thing").unwrap();
    for id in [a, late] {
        before.remove(id).unwrap();
    }
    before.set(b, "friend", a).unwrap();
    before.set(c, "friend", late).unwrap();
    before.tell(message("fell", vec![Detail::Value(late.into())]));

    let mut after = restored(&before.save());
    // The place of what was removed is free, so places don't become ever more.
    let new = after.create("thing").unwrap();
    assert_eq!(new.to_bits() >> 32, 2);
    for listener in ["b", "c"] {
        let [gone, other] = ["b", "c"].map(|name| {
            let gone: Option<EntityId> = after.get(find(&after, name), "friend").unwrap();
            gone.unwrap()
        });
        assert_ne!(gone, other);
        let told = after.take_message(find(&after, listener)).unwrap().unwrap();
        assert_eq!(told.values(), [Detail::Value(other.into())]);
        for _ in 0..5 {
            let new = after.create("thing").unwrap();
            assert!(![gone, other].contains(&new));
            after.remove(new).unwrap();
            after.create("thing").unwrap();
        }
        assert!(!after.contains(gone) && !after.contains(other));
        after = restored(&after.save());
    }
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
    let a = find(&after, "a");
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
    assert_eq!(owners.collect::<Vec<_>>(), [Some(find(&after, "c")), None]);

    // One that never existed is as good as removed.
    let bad = with(&saved, |saved| {
        saved.world.flights[0].owner = Some(Ref(u32::MAX))
    });
    assert_eq!(restored(&bad).flying()[0].projectile().owner, None);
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
    let back = Restored {
        using: vec![Some(a)],
        has_changed: false,
    };
    assert_eq!(after.restore_with(&saved, &[BACK], true), Ok(back));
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

    // If they don't come back, they let go as well.
    assert_eq!(restored(&saved).take_release(a), Ok(true));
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
    let names = saved.world.messages.iter().map(|message| &message.name);
    assert!(names.eq(["first", "second"]));
    let mut after = new_world();
    after.restore_with(&saved, &[BACK], true).unwrap();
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
    assert_eq!(rest[..4], values[..4]);
    let [Detail::Value(Value::Entity(Some(gone))), never] = &rest[4..] else {
        panic!("{rest:?}");
    };
    assert!(!after.contains(*gone));
    assert_eq!(*never, Detail::Value(Value::Entity(None)));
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

    let wrong = "a message is wrong";
    let bad = |change: fn(&mut file::Message), why| {
        let bad = with(&saved, |saved| change(&mut saved.world.messages[0]));
        bad_save(&bad, why);
    };
    bad(|message| message.name.clear(), wrong);
    bad(|message| message.name = "x".repeat(65), wrong);
    let text = |length| file::Detail::Value(file::Value::Text("x".repeat(length)));
    assert_eq!(saved.world.messages[0].values[1], text(256));
    let long = with(&saved, |saved| {
        saved.world.messages[0].values[1] = text(257);
    });
    bad_save(&long, wrong);
    let not_finite = |message: &mut file::Message| {
        message.values[0] = file::Detail::Value(file::Value::Number(f64::NAN));
    };
    bad(not_finite, wrong);
    let yes = || file::Detail::Value(file::Value::Bool(true));
    let many = |count| {
        with(&saved, |saved| {
            saved.world.messages[0].values.resize_with(count, yes)
        })
    };
    new_world().restore(&many(9)).unwrap();
    bad_save(&many(10), wrong);
    let nobody = |message: &mut file::Message| {
        message.values[0] = file::Detail::Player(Who::Player(0));
    };
    bad(nobody, "it refers to an unknown player");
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

    let why = "it has too many messages";
    let mut bad = with(&saved, |saved| {
        let one = saved.world.messages[0].clone();
        saved.world.messages.push(one);
    });
    bad_save(&bad, why);
    // It is refused before any of them is read: this one has a name that is wrong.
    bad.world.messages[0].name.clear();
    bad_save(&bad, why);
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
    assert_eq!(saved.entities[0].unheard, 77);
    let bad = with(&saved, |saved| saved.entities[0].unheard = 78);
    bad_save(&bad, "an entity waits for too many messages");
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

    // It keeps what the map or the type says.
    let other_kind = EntityType::new("thing", "")
        .property("speed", "fast", "")
        .property("open", false, "");
    let mut world = world_of(other_kind, &names);
    let result = world.restore_with(&saved, &[], true).unwrap();
    assert!(result.has_changed);
    let a = find(&world, "a");
    assert_eq!(world.get(a, "speed"), Ok("fast"));
    assert_eq!(world.get(a, "open"), Ok(true));

    let mut types = EntityTypes::default();
    types.register(EntityType::new("other", "")).unwrap();
    let mut world = World::new(types, Duration::from_millis(10));
    let result = world.restore_with(&saved, &[], true).unwrap();
    assert!(result.has_changed);
    assert_eq!((world.count(), world.steps()), (0, 2));
    assert_eq!(world.music(), None);
    let new = world.create("other").unwrap();
    assert!(world.contains(new));
}

#[test]
fn shapes_come_only_from_the_map() {
    let mut before = new_world();
    let b = find(&before, "b");
    before.set(b, "open", true).unwrap();
    before.create("thing").unwrap();
    let saved = before.save();
    let mut types = EntityTypes::default();
    types.register(thing()).unwrap();
    let mut world = World::new(types, Duration::from_millis(10));
    let entities = ["a", "b", "c"].map(|name| MapEntity {
        type_name: "thing",
        properties: vec![("name", name)],
        body: (name != "b").then(|| body(usize::from(name == "c"))),
    });
    world.create_from_map(&entities);
    let result = world.restore_with(&saved, &[], true).unwrap();
    assert!(result.has_changed);
    let [b, c] = ["b", "c"].map(|name| find(&world, name));
    assert_eq!(world.get(b, "open"), Ok(true));
    assert_eq!(world.body(b), Err(Error::NoBody(b)));
    assert_eq!(world.entity_of(1), Some(c));

    // What the game made itself can't have any.
    let bad = with(&saved, |saved| {
        saved.entities[3].shapes = saved.entities[0].shapes.clone();
    });
    bad_save(&bad, "something has shapes that no map gave it");
}

#[test]
fn ids_that_nobody_had_are_neither_saved_nor_given_later() {
    let mut world = new_world();
    let [a, b] = ["a", "b"].map(|name| find(&world, name));
    for (index, generation) in [(3u64, 0u64), (1, 1), (u32::MAX.into(), 0)] {
        let bits = index << 32 | generation;
        world.set(a, "friend", EntityId::from_bits(bits)).unwrap();
        assert_eq!(
            restored(&world.save()).get(a, "friend"),
            Ok(None::<EntityId>)
        );
    }

    // Numbers that mean nothing are entities that were removed.
    for thing in [a, b] {
        world.set(thing, "friend", thing).unwrap();
    }
    let bad = with(&world.save(), |saved| {
        let friend = |number| file::Value::Entity(Some(Ref(number)));
        let place = saved.types[0].properties.iter();
        let place = { place }.position(|name| name == "friend").unwrap();
        saved.entities[0].values[place] = friend(u32::MAX);
        saved.entities[1].values[place] = friend(3);
        saved.entities[2].values[place] = friend(u32::MAX);
    });
    let mut world = restored(&bad);
    let friends = ["a", "b", "c"].map(|name| {
        let friend: Option<EntityId> = world.get(find(&world, name), "friend").unwrap();
        friend.unwrap()
    });
    assert_eq!(friends[0], friends[2]);
    assert_ne!(friends[0], friends[1]);
    for _ in 0..4 {
        world.create("thing").unwrap();
    }
    assert!(friends.iter().all(|friend| !world.contains(*friend)));
}

#[test]
fn a_save_that_contradicts_itself_is_refused() {
    let mut world = new_world();
    world.remove(find(&world, "c")).unwrap();
    world.create("thing").unwrap();
    let saved = world.save();
    let bad = |change: fn(&mut State), why| bad_save(&with(&saved, change), why);
    let twice = "two entities of its map are the same";
    bad(|saved| saved.map.entities[0].entity = Ref(1), twice);
    bad(|saved| saved.map.entities[0].entity = Ref(3), twice);
    let missing = "the type of an entity is missing";
    bad(|saved| saved.entities[2].kind = 1, missing);
    bad(|saved| saved.map.entities[2].kind = 1, missing);
    let other = |saved: &mut State| {
        saved.types.push(saved.types[0].clone());
        saved.entities[0].kind = 1;
    };
    bad(other, "an entity has another type than in its map");
    let values = "an entity has too few or too many values";
    bad(|saved| saved.entities[0].values.truncate(4), values);
    bad(
        |saved| saved.entities[1].values.push(file::Value::Bool(true)),
        values,
    );
    bad(|saved| saved.entities[0].values.clear(), values);
    let unknown = "it refers to an unknown player";
    bad(
        |saved| saved.entities[0].user = Some(Who::Player(0)),
        unknown,
    );
    let touches = |saved: &mut State| saved.entities[0].touching.push(Who::Player(0));
    bad(touches, unknown);
    let steps = "it has too many steps";
    bad(|saved| saved.world.ticks = (1 << 31) + 1, steps);
    bad(|saved| saved.world.ticks = u64::MAX, steps);
    let blow = "what struck an entity is wrong";
    bad(|saved| saved.entities[0].blow_strength = -1.0, blow);
    bad(|saved| saved.entities[0].blow_push = [f32::NAN; 3], blow);
    let strike = |saved: &mut State| {
        let strength = f32::INFINITY;
        saved.entities[0].strikes = vec![file::Strike { by: None, strength }];
    };
    bad(strike, "the strength of a blow is wrong");
}

#[test]
fn a_save_has_only_so_many_entities() {
    let saved = new_world().save();
    let many = |count| {
        with(&saved, |saved| {
            let one = file::Entity {
                shapes: None,
                name: String::new(),
                ..saved.entities[0].clone()
            };
            saved.map.entities.clear();
            saved.entities = vec![one; count];
        })
    };
    // The map has three more.
    let mut world = restored(&many(MAX_ENTITIES - 3));
    assert_eq!(world.count(), MAX_ENTITIES);
    assert_eq!(world.create("thing"), Err(Error::TooManyEntities));
    for count in [MAX_ENTITIES - 2, MAX_ENTITIES + 1] {
        refused(&many(count), Error::TooManyEntities);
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
    let twice = with(&saved, |saved| {
        saved.world.music[1].entity = saved.world.music[0].entity;
    });
    bad_save(&twice, "an entity plays its music twice");
    let named = with(&saved, |saved| saved.world.music[1].track = "../".into());
    bad_save(&named, "the name of its music is wrong");
    let gone = with(&saved, |saved| {
        saved.world.music[1].entity = Ref(99);
        saved.world.music[0].track = "calm".into();
    });
    assert_eq!(restored(&gone).music().unwrap().name(), "calm");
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
    let bad = with(&saved, |saved| {
        saved.world.shines[1].letters = "azAz".into()
    });
    bad_save(&bad, "how its lights shine is wrong");
    let gone = with(&saved, |saved| saved.world.shines[1].entity = Ref(99));
    let after = restored(&gone);
    assert_eq!(after.shine(find(&after, "b")), Shine::default());

    world.remove(b).unwrap();
    let mut after = restored(&world.save());
    for world in [&mut world, &mut after] {
        assert_eq!(world.shine(find(world, "a")).letters(), "azaz");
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
    for to in [1.5, f32::NAN] {
        let bad = with(&saved, |saved| saved.world.strengths[0].to = to);
        bad_save(&bad, "how strong its forces are is wrong");
    }
    let gone = with(&saved, |saved| saved.world.strengths[0].entity = Ref(99));
    assert_eq!(restored(&gone).strength(a), Strength::default());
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
    after.restore_with(&saved, &[BACK], true).unwrap();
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
fn moving_lights_that_no_world_has_are_left_out() {
    let mut world = new_world();
    let [a, b] = ["a", "b"].map(|name| find(&world, name));
    let place = Carrier::Place(Vec3::X * 88.5);
    for (id, carrier) in [(a, Carrier::Entity(b)), (b, place)] {
        world.set_light(Owner::Entity(id), carrier, lamp()).unwrap();
    }
    world.set(a, "open", true).unwrap();
    let saved = world.save();
    // Only the second one is left.
    let left_out = |change: &dyn Fn(&mut file::Light), is_wrong: bool| {
        let bad = with(&saved, |saved| change(&mut saved.world.lights.0[0]));
        let (world, has_changed) = without_something(&bad);
        assert_eq!(world.lights().count(), 1);
        assert!(world.light_of(Owner::Entity(b)).is_some());
        assert_eq!(world.get(a, "open"), Ok(true));
        assert_eq!(has_changed, is_wrong);
    };
    for bad in [f32::NAN, 1e9, 100.5] {
        left_out(&|light| light.brightness = bad, true);
        left_out(&|light| light.radius = bad, true);
        left_out(&|light| light.offset[1] = bad, true);
        left_out(
            &|light| light.beam.as_mut().unwrap().angle = 1e3 + bad,
            true,
        );
    }
    for far in [f32::NAN, 1e9] {
        left_out(
            &|light| light.carrier = file::Carrier::Place([far; 3]),
            true,
        );
    }
    left_out(&|light| light.since = 1, true);
    left_out(
        &|light| light.owner = file::Owner::Player(Who::Player(0)),
        true,
    );
    // What it belongs to is gone.
    left_out(&|light| light.owner = file::Owner::Entity(Ref(99)), false);
    left_out(
        &|light| light.carrier = file::Carrier::Entity(Ref(99)),
        false,
    );

    // Each has one light at most.
    let twice = with(&saved, |saved| {
        let lights = &mut saved.world.lights.0;
        lights[1].owner = lights[0].owner.clone();
    });
    let (world, has_changed) = without_something(&twice);
    assert!(has_changed && world.lights().count() == 1);
    let light = world.light_of(Owner::Entity(a)).unwrap();
    assert_eq!(light.carrier, Carrier::Entity(b));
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
    after.restore_with(&saved, &[BACK], true).unwrap();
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
fn sounds_that_no_world_has_are_left_out() {
    let mut world = new_world();
    let [a, b] = ["a", "b"].map(|name| find(&world, name));
    let place = Carrier::Place(Vec3::X * 88.5);
    for (id, carrier) in [(a, Carrier::Entity(b)), (b, place)] {
        let owner = Owner::Entity(id);
        world.set_ongoing(owner, carrier, hum()).unwrap();
        world.set_sound_area(id, Some(hall())).unwrap();
    }
    let saved = world.save();
    let left_out = |change: &dyn Fn(&mut file::Sound), is_wrong: bool| {
        let bad = with(&saved, |saved| change(&mut saved.world.sounds.0[0]));
        let (world, has_changed) = without_something(&bad);
        assert_eq!(world.ongoing().count(), 1);
        assert!(world.ongoing_of(Owner::Entity(b)).is_some());
        assert_eq!(world.sound_areas().count(), 2);
        assert_eq!(has_changed, is_wrong);
    };
    left_out(&|sound| sound.range = 0.0, true);
    left_out(&|sound| sound.volume = 1.5, true);
    left_out(&|sound| sound.fade = f32::NAN, true);
    left_out(&|sound| sound.name = "../".into(), true);
    let nowhere = file::Carrier::Place([f32::NAN; 3]);
    left_out(&|sound| sound.carrier = nowhere.clone(), true);
    left_out(&|sound| sound.owner = file::Owner::Entity(Ref(99)), false);
    left_out(
        &|sound| sound.carrier = file::Carrier::Entity(Ref(99)),
        false,
    );

    let left_out = |change: &dyn Fn(&mut file::Area), is_wrong: bool| {
        let bad = with(&saved, |saved| change(&mut saved.world.areas.0[0]));
        let (world, has_changed) = without_something(&bad);
        assert_eq!(world.ongoing().count(), 2);
        assert!(world.sound_area(a).is_none() && world.sound_area(b).is_some());
        assert_eq!(has_changed, is_wrong);
    };
    left_out(&|area| area.corners[1][0] = f32::NAN, true);
    left_out(&|area| area.volume = 1.5, true);
    left_out(&|area| area.echo = -1.0, true);
    left_out(&|area| area.fade = 61.0, true);
    left_out(&|area| area.entity = Ref(99), false);

    // Each has one at most.
    let twice = with(&saved, |saved| {
        let sounds = &mut saved.world.sounds.0;
        sounds[1].owner = sounds[0].owner.clone();
        let areas = &mut saved.world.areas.0;
        areas[1].entity = areas[0].entity;
    });
    let (world, has_changed) = without_something(&twice);
    assert!(has_changed);
    let sound = world.ongoing_of(Owner::Entity(a)).unwrap();
    assert_eq!(sound.carrier, Carrier::Entity(b));
    assert_eq!(world.ongoing().count(), 1);
    assert_eq!(world.sound_areas().count(), 1);
}

#[test]
fn texts_that_nobody_could_write_are_left_out() {
    let mut world = new_world();
    world.set_players(vec![Player::new(
        PLAYER,
        PlayerState::at(Vec3::ZERO),
        Vec3::X,
    )]);
    for to in [None, Some(PLAYER)] {
        for place in [ScreenPlace::Top, ScreenPlace::Bottom] {
            let text = ScreenText::new("1 : 0").unwrap();
            world.write(place, Some(text), to);
        }
    }
    let saved = world.save_with(&[(PLAYER, None)]);
    let long = "x".repeat(100_000);
    assert!(ScreenText::new(&long).is_err());
    let bad = with(&saved, |saved| {
        saved.world.texts.0[0].text = long.clone();
        saved.players[0].texts.0[1].text = long;
    });
    let mut after = new_world();
    let result = after.restore_with(&bad, &[PLAYER], true).unwrap();
    assert!(result.has_changed);
    let left = after.save_with(&[(PLAYER, None)]);
    assert_eq!(left.world.texts.0, saved.world.texts.0[1..]);
    assert_eq!(left.players[0].texts.0, saved.players[0].texts.0[..1]);
}

#[test]
fn a_player_goes_on_controlling_something() {
    let player = || Player::new(PLAYER, PlayerState::at(Vec3::ZERO), Vec3::X);
    let mut before = new_world();
    before.set_players(vec![player()]);
    before.remove(find(&before, "a")).unwrap();
    let limits = LookLimits::new(Vec3::Y, 0.5, 0.25);
    let view = View {
        camera: Some(Vec3::ONE),
        limits,
    };
    assert_eq!(before.control(PLAYER, find(&before, "b"), view), Ok(true));

    let saved = before.save_with(&[(PLAYER, None)]);
    let mut after = new_world();
    after.restore_with(&saved, &[PLAYER], true).unwrap();
    assert_eq!(after.save_with(&[(PLAYER, None)]), saved);
    let control = after.controlled(PLAYER).unwrap();
    assert_eq!(control.entity, find(&after, "b"));
    assert!(control.camera.is_some() && control.limits == limits);

    let controls = |change: fn(&mut file::Control)| {
        with(&saved, |saved| {
            change(saved.players[0].controls.as_mut().unwrap());
        })
    };
    let why = "how a player controls something is wrong";
    bad_save(
        &controls(|control| control.camera = Some([f32::NAN; 3])),
        why,
    );
    bad_save(&controls(|control| control.before = Some([0.0, 2.0])), why);
    let twice = with(&saved, |saved| {
        saved.players.push(saved.players[0].clone());
    });
    bad_save(&twice, "two players control the same");
    let mut after = new_world();
    let gone = controls(|control| control.entity = Ref(99));
    after.restore_with(&gone, &[PLAYER], true).unwrap();
    assert_eq!(after.controlled(PLAYER), None);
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
    let bad = with(&saved, |saved| {
        let speed = &mut saved.entities[0].values[1];
        assert_eq!(*speed, file::Value::Number(1234.5));
        *speed = file::Value::Number(f64::NAN);
    });
    refused(&bad, not_finite);
    for far in [f32::NAN, 1e30] {
        let too_far = "a motion leads too far away";
        let shapes = |change: &dyn Fn(&mut file::Shapes)| {
            with(&saved, |saved| {
                change(saved.entities[0].shapes.as_mut().unwrap());
            })
        };
        let pose = file::Pose {
            place: [far; 3],
            turn: [0.0, 0.0, 0.0, 1.0],
            pivot: [0.0; 3],
        };
        let motion = file::Motion::Still(pose);
        let bad = shapes(&|shapes| shapes.motion = motion.clone());
        bad_save(&bad, too_far);
        let bad = shapes(&|shapes| shapes.free.as_mut().unwrap().spin[2] = far);
        bad_save(&bad, too_far);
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
    let names = ["first", "second"].into_iter().take(count);
    names.map(|name| (name.into(), path.clone())).collect()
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
        let bytes = encode(&saved).unwrap();
        let mut read = 0;
        for at in 0..bytes.len() {
            for change in [1, 0x80, 0xff] {
                let mut bad = bytes.clone();
                bad[at] ^= change;
                let Ok(bad) = read_state(&bad, FORMAT) else {
                    continue;
                };
                read += 1;
                let mut after = new_world();
                after.set_paths(paths(2));
                if after.restore(&bad).is_ok() {
                    for id in after.ids() {
                        let place = after.pose(id).map(Pose::place);
                        assert!(place.is_ok_and(Vec3::is_finite), "{motion:?}, byte {at}");
                    }
                }
            }
        }
        assert!(read > 100, "{read}");
        // In a map with fewer paths, it starts as the map says.
        let mut other = new_world();
        other.set_paths(paths(1));
        let result = other.restore_with(&saved, &[], false).unwrap();
        let (motion, lacks) = match motion.way() {
            Way::Follow(_) => (Motion::default(), true),
            _ => (motion, false),
        };
        assert_eq!(other.body(find(&other, "a")).unwrap().motion, motion);
        assert_eq!(result.has_changed, lacks);
    }
}

#[test]
fn damaged_bytes_change_nothing() {
    let saved = encode(&used_world().save()).unwrap();
    let new = new_world().save();
    let (mut refused, mut accepted) = (0, 0);
    for at in 0..saved.len() {
        for change in [1, 2, 4, 0x80, 0xff] {
            let mut bad = saved.clone();
            bad[at] ^= change;
            let Ok(bad) = read_state(&bad, FORMAT) else {
                continue;
            };
            let mut world = new_world();
            match world.restore(&bad) {
                Ok(()) => {
                    accepted += 1;
                    let again = world.save();
                    let mut same = new_world();
                    same.restore(&again).unwrap();
                    assert_eq!(same.save(), again, "byte {at}");
                    for _ in 0..3 {
                        world.step();
                    }
                }
                Err(_) => {
                    refused += 1;
                    assert_eq!(world.save(), new, "byte {at}");
                }
            }
        }
    }
    assert!(refused > 100 && accepted > 100, "{refused}, {accepted}");
}

/// Millions of players would fit in a file, and each entity looks through all of them.
#[test]
fn a_save_has_only_so_many_players() {
    let saved = new_world().save_with(&[(PLAYER, None)]);
    let many = |count| {
        with(&saved, |saved| {
            saved.players = vec![saved.players[0].clone(); count]
        })
    };
    new_world().restore(&many(256)).unwrap();
    bad_save(&many(257), "it has too many players");
}
