// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Saved games that go on in a later version of their map.

use paths::{Path, Paths, Point};
use physics_api::{Bounds, Faces, Follow, Motion, PlayerState, Way};
use save_format::{FORMAT, State, encode, read_state};
use std::time::Duration;
use world::{
    Body, Carrier, Detail, EntityId, EntityType, EntityTypes, Follows, Item, Light, MapEntity,
    Message, OngoingSound, Owner, Player, PlayerId, Projectile, Restored, Shine, Track, Vec3, View,
    World,
};

const PLAYER: PlayerId = PlayerId::from_bits(1);

fn player() -> Player {
    Player::new(PLAYER, PlayerState::at(Vec3::ZERO), Vec3::X)
}

fn thing() -> EntityType {
    EntityType::new("thing", "")
        .property("open", false, "")
        .property("text", "", "")
        .property("friend", None, "")
        .links("starts", "")
        .activatable()
        .logic(|_, _| Ok(()))
}

fn lamp() -> EntityType {
    EntityType::new("lamp", "").property("text", "", "")
}

/// A `thing` whose box begins at this place, without a name if that is empty.
fn at(x: f32, name: &'static str) -> MapEntity<'static> {
    let min = Vec3::X * x;
    let max = min + Vec3::ONE;
    MapEntity {
        type_name: "thing",
        properties: vec![("name", name)],
        body: Some(Body::new(0, Bounds { min, max })),
    }
}

/// The same with one more property.
fn says(
    mut entity: MapEntity<'static>,
    key: &'static str,
    value: &'static str,
) -> MapEntity<'static> {
    entity.properties.push((key, value));
    entity
}

/// A new world of a map in which these are all entities and paths.
fn world_with(types: Vec<EntityType>, entities: &[MapEntity], paths: &[&str]) -> World {
    let mut known = EntityTypes::default();
    for entity_type in types {
        known.register(entity_type).unwrap();
    }
    let mut world = World::new(known, Duration::from_millis(10));
    world.set_paths(
        paths
            .iter()
            .map(|name| ((*name).into(), path()))
            .collect::<Paths>(),
    );
    let mut entities = entities.to_vec();
    for (mover, body) in entities
        .iter_mut()
        .flat_map(|one| &mut one.body)
        .enumerate()
    {
        body.mover = mover;
    }
    world.create_from_map(&entities);
    world
}

fn world(entities: &[MapEntity]) -> World {
    world_with(vec![thing()], entities, &[])
}

/// 100 metres to the east.
fn path() -> Path {
    let points = [0.0, 100.0].map(|x| Point {
        place: Vec3::X * x,
        radius: None,
    });
    Path::new(&points, false).unwrap()
}

fn find(world: &World, name: &str) -> EntityId {
    world.find(name).next().unwrap()
}

/// What its file has.
fn save(world: &World) -> State {
    let saved = world.save();
    let read = read_state(&encode(&saved).unwrap(), FORMAT).unwrap();
    assert_eq!(read, saved);
    read
}

/// Lets a new world go on from a saved one, whose map has changed.
fn go_on(mut new: World, saved: &State) -> World {
    let restored = new.restore_with(saved, &[], false).unwrap();
    assert!(restored.has_changed);
    // From now on, nothing differs any more, except for what the map no longer has.
    let again = save(&new);
    assert_eq!(again.entities.len(), new.count());
    new
}

fn text(world: &World, id: EntityId) -> &str {
    world.get(id, "text").unwrap()
}

/// The texts of all entities in the order in which the map now has them.
fn texts(world: &World) -> Vec<&str> {
    let ids = world.ids_from_map();
    let there = ids.filter(|(_, id)| world.contains(*id));
    there.map(|(_, id)| text(world, id)).collect()
}

fn friend(world: &World, name: &str) -> Option<EntityId> {
    world.get(find(world, name), "friend").unwrap()
}

#[test]
fn a_new_door_before_all_others_changes_none_of_them() {
    let map = [at(1.0, "a"), at(2.0, "b"), at(3.0, "c")];
    let mut before = world(&map);
    let [a, b, c] = ["a", "b", "c"].map(|name| find(&before, name));
    for id in [a, b, c] {
        assert_eq!(before.take_start(id), Ok(true));
    }
    before.set(a, "open", true).unwrap();
    before.set(a, "friend", c).unwrap();
    let up = Motion::new(Vec3::ZERO, Vec3::Z, 1, 50).unwrap();
    before.body_mut(b).unwrap().motion = up;
    before.tell(Message::new("rung", vec![]).unwrap());
    for _ in 0..20 {
        before.step();
    }

    let map = [&[at(9.0, "new")], &map[..]].concat();
    let mut after = go_on(world(&map), &save(&before));
    assert_eq!((after.count(), after.steps()), (4, 20));
    let ids = ["new", "a", "b", "c"].map(|name| find(&after, name));
    for (mover, id) in ids.into_iter().enumerate() {
        assert_eq!(after.entity_of(mover), Some(id));
        assert_eq!(after.body(id).unwrap().mover, mover);
    }
    assert!(after.ids_from_map().eq((0..).zip(ids)));
    let [new, a, b, c] = ids;
    assert_eq!(after.get(a, "open"), Ok(true));
    assert_eq!(after.get(new, "open"), Ok(false));
    assert_eq!(friend(&after, "a"), Some(c));
    assert_eq!(after.body(b).unwrap().motion, up);
    assert_eq!(after.pose(b), before.pose(find(&before, "b")));
    // Only the new one has not run yet.
    assert_eq!(after.take_start(new), Ok(true));
    assert_eq!(after.take_start(a), Ok(false));
    // What was told before it was there is not for it.
    assert_eq!(after.messages_waiting(new), Ok(0));
    assert_eq!(after.messages_waiting(a), Ok(1));
}

#[test]
fn a_door_that_the_map_no_longer_has_counts_as_removed() {
    let map = [at(1.0, "a"), at(2.0, "b"), at(3.0, "c"), at(4.0, "d")];
    let mut before = world(&map);
    before.set_players(vec![player()]);
    let [a, b, c, d] = ["a", "b", "c", "d"].map(|name| find(&before, name));
    before.set(a, "friend", b).unwrap();
    before.set(c, "friend", d).unwrap();
    before.set(c, "open", true).unwrap();
    before.remove(d).unwrap();
    before
        .set_music(b, Some(Track::new("calm").unwrap()))
        .unwrap();
    before.press(b, PLAYER).unwrap();

    let saved = before.save_with(&[(PLAYER, Some(b))]);
    let mut after = world(&[at(1.0, "a"), at(3.0, "c")]);
    let restored = after.restore_with(&saved, &[PLAYER], false);
    let expected = Restored {
        using: vec![None],
        has_changed: true,
    };
    assert_eq!(restored, Ok(expected));
    assert_eq!(after.count(), 2);
    assert_eq!(after.music(), None);
    assert_eq!(after.get(find(&after, "c"), "open"), Ok(true));
    assert_eq!(after.entity_of(1), Some(find(&after, "c")));
    let gone = ["a", "c"].map(|name| friend(&after, name).unwrap());
    assert_ne!(gone[0], gone[1]);
    for _ in 0..3 {
        after.create("thing").unwrap();
    }
    assert!(gone.iter().all(|id| !after.contains(*id)));
}

#[test]
fn a_path_is_recognized_by_its_name() {
    let map = [at(1.0, "a"), at(2.0, "b"), at(3.0, "c"), at(4.0, "wagon")];
    let ride = |path, home_path| {
        let follow = Follow {
            path,
            home: 2.0,
            home_path,
            from: 3.0,
            to: 50.0,
            start: 0,
            enter: 0.0,
            speed: 0.1,
            gain: 0.01,
            axles: 0.0,
            faces: Faces::Nowhere,
        };
        Motion::from(follow)
    };
    let mut before = world_with(vec![thing()], &map, &["red", "blue"]);
    let [a, b, c, wagon] = ["a", "b", "c", "wagon"].map(|name| find(&before, name));
    // `c` has changed from one to the other.
    for (id, path, home_path) in [(a, 0, 0), (b, 1, 1), (c, 0, 1)] {
        before.body_mut(id).unwrap().motion = ride(path, home_path);
        before.set(id, "open", true).unwrap();
    }
    let mut follows = Follows::new(b);
    follows.distance = 2.5;
    before.follow(wagon, follows).unwrap();
    before.tell(Message::new("rung", vec![]).unwrap());
    assert!(before.take_message(b).unwrap().is_some());
    for _ in 0..30 {
        before.step();
    }
    let saved = save(&before);

    let way = |world: &World, name| match world.body(find(world, name)).unwrap().motion.way() {
        Way::Follow(way) => Some((way.path, way.home_path)),
        _ => None,
    };
    let names = ["a", "b", "c", "wagon"];
    let mut after = world_with(vec![thing()], &map, &["green", "red", "blue"]);
    let restored = after.restore_with(&saved, &[], false);
    // There are only more paths.
    assert_eq!(restored, Ok(Restored::default()));
    let ways = names.map(|name| way(&after, name));
    assert_eq!(ways, [(1, 1), (2, 2), (1, 2), (2, 2)].map(Some), "{ways:?}");
    for _ in 0..30 {
        before.step();
        after.step();
        for name in names {
            let places = [&before, &after].map(|world| world.pose(find(world, name)));
            assert_eq!(places[0], places[1]);
        }
    }

    // Without the blue one, only `a` goes on. The others start as the map says.
    let mut after = go_on(world_with(vec![thing()], &map, &["red"]), &saved);
    let new = world_with(vec![thing()], &map, &["red"]);
    assert_eq!(way(&after, "a"), Some((0, 0)));
    assert_eq!(after.get(find(&after, "a"), "open"), Ok(true));
    for name in ["b", "c", "wagon"] {
        let id = find(&after, name);
        assert_eq!(after.body(id), new.body(find(&new, name)));
        assert_eq!(after.get(id, "open"), Ok(false));
        assert_eq!(after.take_start(id), Ok(true));
        let waiting = usize::from(name != "b");
        assert_eq!(after.messages_waiting(id), Ok(waiting));
    }
    after.step();
}

#[test]
fn entities_without_a_name_are_recognized_by_what_the_map_says() {
    let map = [at(1.0, ""), at(2.0, ""), says(at(1.0, ""), "open", "true")];
    let mut before = world(&map);
    let ids: Vec<_> = before.ids().collect();
    for (id, text) in ids.iter().zip(["first", "second", "third"]) {
        before.set(*id, "text", text).unwrap();
    }
    let map = [&[at(7.0, ""), at(8.0, "")], &map[..]].concat();
    let after = go_on(world(&map), &save(&before));
    assert_eq!(texts(&after), ["", "", "first", "second", "third"]);
}

#[test]
fn several_that_are_alike_count_in_their_order() {
    let map = [at(1.0, ""), at(1.0, ""), at(1.0, "")];
    let mut before = world(&map);
    let ids: Vec<_> = before.ids().collect();
    before.set(ids[0], "text", "first").unwrap();
    before.set(ids[2], "text", "third").unwrap();
    before.remove(ids[1]).unwrap();

    let map = [&[at(5.0, "")], &map[..], &[at(1.0, "")]].concat();
    let after = go_on(world(&map), &save(&before));
    assert_eq!(texts(&after), ["", "first", "third", ""]);
    let is_there = after.ids_from_map().map(|(_, id)| after.contains(id));
    let is_there: Vec<_> = is_there.collect();
    assert_eq!(is_there, [true, true, false, true, true]);
}

#[test]
fn one_without_a_name_that_was_changed_in_the_map_is_a_new_one() {
    let mut before = world(&[at(1.0, ""), at(2.0, ""), at(3.0, "a")]);
    let ids: Vec<_> = before.ids().collect();
    for id in &ids {
        before.set(*id, "text", "old").unwrap();
    }
    before.set(ids[2], "friend", ids[1]).unwrap();

    let map = [at(1.0, ""), at(2.5, ""), at(3.5, "a")];
    let after = go_on(world(&map), &save(&before));
    assert_eq!(texts(&after), ["old", "", "old"]);
    assert_eq!(after.count(), 3);
    assert!(!after.contains(friend(&after, "a").unwrap()));
}

#[test]
fn a_broken_crate_stays_broken() {
    let map = [at(1.0, "crate"), at(2.0, "crate"), at(3.0, "other")];
    let mut before = world(&map);
    let [first, second] = [0, 1].map(|n| before.find("crate").nth(n).unwrap());
    before.set(second, "text", "whole").unwrap();
    before.shatter(first).unwrap();
    before.step();
    before.shatter(find(&before, "other")).unwrap();
    let saved = save(&before);

    let changed = [&[at(9.0, "new")], &map[..]].concat();
    for (map, has_changed, mover) in [(&map[..], false, 1), (&changed, true, 2)] {
        for is_same in [false, true] {
            let mut after = world(map);
            let restored = after.restore_with(&saved, &[], is_same).unwrap();
            assert_eq!(restored.has_changed, has_changed);
            let crates: Vec<_> = after.find("crate").collect();
            let [whole] = crates[..] else {
                panic!("{crates:?}");
            };
            assert_eq!(text(&after, whole), "whole");
            assert_eq!(after.entity_of(mover), Some(whole));
            assert_eq!(after.entity_of(mover - 1), None);
            assert_eq!(after.find("other").count(), 0);
            // They are not news again.
            assert!(after.broken().is_empty());

            // Also after it was saved once more.
            let mut again = world(map);
            let restored = again.restore_with(&save(&after), &[], false);
            assert_eq!(restored, Ok(Restored::default()));
            assert_eq!(again.find("crate").count(), 1);
            assert_eq!(again.entity_of(mover - 1), None);
        }
    }
}

#[test]
fn what_a_script_made_goes_on() {
    let map = [at(1.0, "a"), at(2.0, "b")];
    let mut before = world(&map);
    let made = before.create("thing").unwrap();
    before.set_name(made, "b").unwrap();
    before.set(made, "text", "made").unwrap();
    before.set(made, "friend", find(&before, "a")).unwrap();
    before.set(find(&before, "a"), "friend", made).unwrap();

    // It is not taken for the one that the map has now.
    let map = [at(7.0, "new"), at(1.0, "a")];
    let after = go_on(world(&map), &save(&before));
    assert_eq!(after.count(), 3);
    let made = find(&after, "b");
    assert_eq!(text(&after, made), "made");
    assert!(after.body(made).is_err());
    assert_eq!(friend(&after, "b"), Some(find(&after, "a")));
    assert_eq!(friend(&after, "a"), Some(made));
}

#[test]
fn a_new_entity_finds_the_old_ones() {
    let map = [at(1.0, "a"), at(2.0, "b"), at(3.0, "c")];
    let mut before = world(&map);
    before.remove(find(&before, "b")).unwrap();
    let late = before.create("thing").unwrap();
    before.set_name(late, "late").unwrap();

    let new = [
        says(at(4.0, "to a"), "friend", "a"),
        says(at(5.0, "to b"), "friend", "b"),
        says(at(6.0, "to new"), "friend", "to a"),
        says(at(7.0, "button"), "starts", "c to-nobody"),
    ];
    let mut after = go_on(world(&[&new, &map[..]].concat()), &save(&before));
    assert_eq!(friend(&after, "to a"), Some(find(&after, "a")));
    assert_eq!(friend(&after, "to new"), Some(find(&after, "to a")));
    let gone = friend(&after, "to b").unwrap();
    assert!(!after.contains(gone));
    let button = find(&after, "button");
    after.activate_linked(button, "starts").unwrap();
    for (name, is_activated) in [("a", false), ("c", true), ("late", false)] {
        let id = find(&after, name);
        assert_eq!(after.take_activation(id), Ok(is_activated), "{name}");
    }
}

#[test]
fn a_new_name_while_playing_hides_nobody_from_the_map() {
    let map = [at(1.0, "a"), at(2.0, "b"), at(3.0, "")];
    let mut before = world(&map);
    let ids: Vec<_> = before.ids().collect();
    // They exchange their names, and the last one gets one.
    for (id, name) in ids.iter().zip(["b", "a", "c"]) {
        before.set_name(*id, name).unwrap();
        before.set(*id, "text", name).unwrap();
    }
    let map = [&[at(9.0, "new")], &map[..]].concat();
    let after = go_on(world(&map), &save(&before));
    assert_eq!(texts(&after), ["", "b", "a", "c"]);
    for name in ["a", "b", "c"] {
        assert_eq!(text(&after, find(&after, name)), name);
    }
    assert_eq!(after.entity_of(1), Some(find(&after, "b")));
}

#[test]
fn the_same_map_can_have_other_entities_if_the_types_change() {
    let light = |text| MapEntity {
        type_name: "lamp",
        properties: vec![("text", text)],
        body: None,
    };
    let map = [light("x"), at(1.0, ""), light("y"), at(2.0, "b")];
    let mut before = world_with(vec![lamp(), thing()], &map, &[]);
    let ids: Vec<_> = before.ids().collect();
    for (id, text) in ids.iter().zip(["1", "2", "3", "4"]) {
        before.set(*id, "text", text).unwrap();
    }
    let saved = save(&before);

    // The same types in another order.
    let mut after = world_with(vec![thing(), lamp()], &map, &[]);
    let restored = after.restore_with(&saved, &[], true);
    assert_eq!(restored, Ok(Restored::default()));
    assert_eq!(texts(&after), ["1", "2", "3", "4"]);

    // A type is gone, and is there again in the next version.
    let mut after = world_with(vec![thing()], &map, &[]);
    let restored = after.restore_with(&saved, &[], true).unwrap();
    assert!(restored.has_changed);
    assert_eq!(texts(&after), ["2", "4"]);
    let mut again = world_with(vec![lamp(), thing()], &map, &[]);
    let restored = again.restore_with(&save(&after), &[], true).unwrap();
    assert!(restored.has_changed);
    assert_eq!(texts(&again), ["x", "2", "y", "4"]);

    // As many as before, but of other types.
    let map = [light("x"), at(1.0, "")];
    let mut before = world_with(vec![lamp()], &map, &[]);
    let old = before.ids().next().unwrap();
    before.set(old, "text", "1").unwrap();
    let mut after = world_with(vec![thing()], &map, &[]);
    after.restore_with(&save(&before), &[], true).unwrap();
    assert_eq!(texts(&after), [""]);
}

#[test]
fn entities_of_the_same_map_are_recognized_by_their_order() {
    let map = [at(1.0, ""), at(2.0, "")];
    let mut before = world(&map);
    let ids: Vec<_> = before.ids().collect();
    for id in ids {
        before.set(id, "text", "old").unwrap();
    }
    // As if another version had calculated other checksums.
    let mut saved = save(&before);
    for one in &mut saved.map.entities {
        one.checksum ^= 1;
    }
    for (is_same, expected) in [(true, ["old", "old"]), (false, ["", ""])] {
        let mut after = world(&map);
        let restored = after.restore_with(&saved, &[], is_same).unwrap();
        assert_eq!(restored.has_changed, !is_same);
        assert_eq!(texts(&after), expected);
    }
}

#[test]
fn a_new_property_is_as_the_map_says_now() {
    let mut before = world(&[says(at(1.0, "a"), "text", "map"), at(2.0, "b")]);
    before.set(find(&before, "a"), "text", "played").unwrap();
    before.create("thing").unwrap();
    let saved = save(&before);

    let with_speed = EntityType::new("thing", "")
        .property("speed", 2.0, "")
        .property("text", "", "");
    let map = [
        says(says(at(1.0, "a"), "text", "other"), "speed", "5"),
        at(2.0, "b"),
    ];
    let mut after = world_with(vec![with_speed], &map, &[]);
    after.restore(&saved).unwrap();
    let speeds: Vec<f64> = (after.ids())
        .map(|id| after.get(id, "speed").unwrap())
        .collect();
    assert_eq!(speeds, [5.0, 2.0, 2.0]);
    // What was there already is as it was in the game.
    assert_eq!(text(&after, find(&after, "a")), "played");
}

/// A train with wagons that has changed to another path, and something of everything that
/// has to do with other entities.
fn busy_world(map: &[MapEntity], paths: &[&str]) -> World {
    let mut world = world_with(vec![thing(), lamp()], map, paths);
    world.set_players(vec![player()]);
    let [train, first, last] = ["a", "b", "c"].map(|name| find(&world, name));
    let way = Follow {
        path: 0,
        home: 2.0,
        home_path: 0,
        from: 30.0,
        to: 90.0,
        start: 0,
        enter: 0.0,
        speed: 0.1,
        gain: 0.01,
        axles: 0.5,
        faces: Faces::Sides,
    };
    world.body_mut(train).unwrap().motion = way.into();
    world.follow(first, Follows::new(train)).unwrap();
    world.follow(last, Follows::new(first)).unwrap();
    for _ in 0..5 {
        world.step();
    }
    assert_eq!(world.switch_path(train, 1), Ok(true));
    world.step();
    let gone = world.create("thing").unwrap();
    let made = world.create("lamp").unwrap();
    world.set(last, "friend", gone).unwrap();
    world.remove(gone).unwrap();
    for id in [train, made] {
        world
            .set_music(id, Some(Track::new("calm").unwrap()))
            .unwrap();
        world.set_shine(id, Shine::dark()).unwrap();
    }
    let hum = OngoingSound::new("hum", 20.0, 0.5, 1.0).unwrap();
    let light = Light::new([1, 2, 3], 1.0, 5.0).unwrap();
    for (owner, carrier) in [
        (Owner::Player(PLAYER), Carrier::Entity(last)),
        (Owner::Entity(made), Carrier::Player(PLAYER)),
    ] {
        world.set_ongoing(owner, carrier, hum.clone()).unwrap();
        world.set_light(owner, carrier, light).unwrap();
    }
    let ball = |owner, ticks| Projectile {
        model: Item::new("ball").unwrap(),
        position: Vec3::ONE,
        velocity: Vec3::X,
        by: Some(PLAYER),
        owner: Some(owner),
        falls: true,
        bounces: false,
        after_ticks: Some(ticks),
    };
    world.launch(ball(first, 1)).unwrap();
    world.launch(ball(train, 1000)).unwrap();
    world.step();
    let about = vec![Detail::Player(PLAYER), Detail::Value(made.into())];
    world.tell(Message::new("rung", about).unwrap());
    world.strike(last, 2.0, Vec3::Y, Some(PLAYER));
    world.press(first, PLAYER).unwrap();
    let is_controlled = world.control(PLAYER, train, View::default());
    assert_eq!(is_controlled, Ok(true));
    world
}

#[test]
fn no_damaged_save_breaks_a_changed_map() {
    let map = [at(30.0, "a"), at(28.0, "b"), at(26.0, "c"), at(1.0, "")];
    let changed = [
        at(9.0, "new"),
        at(28.0, "b"),
        says(at(26.0, "c"), "friend", "new"),
        at(30.0, "a"),
    ];
    let before = busy_world(&map, &["red", "blue"]);
    let wagon = find(&before, "b");
    let saved = before.save_with(&[(PLAYER, Some(wagon))]);
    let bytes = encode(&saved).unwrap();
    let worlds: [&dyn Fn() -> World; 2] = [
        &|| world_with(vec![thing(), lamp()], &map, &["red", "blue"]),
        &|| world_with(vec![thing()], &changed, &["green", "blue", "red"]),
    ];
    let back = |world: &World, using: Option<EntityId>| {
        let saved = world.save_with(&[(PLAYER, using)]);
        (saved.clone(), encode(&saved).unwrap())
    };
    // Undamaged, it comes back as it was.
    let mut same = worlds[0]();
    let restored = same.restore_with(&saved, &[PLAYER], true).unwrap();
    assert!(!restored.has_changed);
    assert_eq!(back(&same, restored.using[0]).0, saved);

    let news = worlds.map(|new| new().save());
    let (mut refused, mut accepted) = (0, 0);
    for at in 0..bytes.len() {
        for change in [1, 2, 3, 8, 0x80, 0xff] {
            let mut bad = bytes.clone();
            bad[at] ^= change;
            let Ok(bad) = read_state(&bad, FORMAT) else {
                continue;
            };
            for (new, empty) in worlds.iter().zip(&news) {
                let mut world = new();
                let Ok(restored) = world.restore_with(&bad, &[PLAYER], false) else {
                    assert_eq!(world.save(), *empty, "byte {at}");
                    refused += 1;
                    continue;
                };
                accepted += 1;
                let (again, bytes) = back(&world, restored.using.first().copied().flatten());
                assert_eq!(read_state(&bytes, FORMAT).as_ref(), Ok(&again));
                let mut same = new();
                let restored = same.restore_with(&again, &[PLAYER], false).unwrap();
                let using = restored.using.first().copied().flatten();
                assert_eq!(back(&same, using).0, again, "byte {at}");
                world.set_players(vec![player()]);
                for _ in 0..3 {
                    world.step();
                }
            }
        }
    }
    assert!(refused > 500 && accepted > 1000, "{refused}, {accepted}");
}
