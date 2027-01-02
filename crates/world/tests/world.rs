// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Uses only the public interface, as a module or a program would.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use world::{
    EntityId, EntityType, EntityTypes, Error, MAX_ENTITIES, MAX_LINKED, MAX_WARNINGS, MapEntity,
    Meaning, PlayerId, Value, Vec3, World,
};

fn world(types: impl IntoIterator<Item = EntityType>) -> World {
    let mut list = EntityTypes::default();
    for entity_type in types {
        list.register(entity_type).unwrap();
    }
    World::new(list, Duration::from_millis(10))
}

fn door() -> EntityType {
    EntityType::new("door", "Slides open")
        .property("locked", false, "Needs a key")
        .property("speed", 2.0, "Metres per second")
        .property("sound", "creak", "Played when it moves")
        .property("origin", Vec3::ZERO, "Position in metres")
        .property("partner", None, "Opens at the same time")
}

fn map_entity<'a>(type_name: &'a str, properties: &[(&'a str, &'a str)]) -> MapEntity<'a> {
    MapEntity {
        body: None,
        type_name,
        properties: properties.to_vec(),
    }
}

#[test]
fn an_id_never_refers_to_a_later_entity() {
    let mut world = world([door()]);
    let old = world.create("door").unwrap();
    world.set_name(old, "gate").unwrap();
    world.remove(old).unwrap();
    let new = world.create("door").unwrap();

    assert_ne!(old, new);
    assert!(world.contains(new));
    assert!(!world.contains(old));
    assert_eq!(world.set(old, "speed", 1.0), Err(Error::Removed(old)));
    assert_eq!(world.remove(old), Err(Error::Removed(old)));
    assert_eq!(world.find("gate").count(), 0);
    assert_eq!(world.name(new), Ok(""));
}

#[test]
fn properties_start_at_their_default_and_keep_their_kind() {
    let mut world = world([door()]);
    let a = world.create("door").unwrap();
    let b = world.create("door").unwrap();
    world.set(a, "speed", 5.0).unwrap();
    world.set(a, "partner", b).unwrap();

    assert_eq!(world.get(a, "speed"), Ok(5.0));
    assert_eq!(world.get(b, "speed"), Ok(2.0));
    assert_eq!(world.get(a, "sound"), Ok("creak"));
    assert_eq!(world.get(a, "partner"), Ok(Some(b)));

    let wrong_kind = Error::WrongKind {
        property: "speed".into(),
        holds: "number",
    };
    assert_eq!(world.set(a, "speed", "fast"), Err(wrong_kind.clone()));
    assert_eq!(world.get::<bool>(a, "speed"), Err(wrong_kind));
    let not_finite = |property: &str| {
        Err(Error::NotFinite {
            property: property.into(),
        })
    };
    assert_eq!(world.set(a, "speed", f64::NAN), not_finite("speed"));
    let far = Vec3::splat(f32::INFINITY);
    assert_eq!(world.set(a, "origin", far), not_finite("origin"));
    assert!(matches!(
        world.set(a, "colour", 1.0),
        Err(Error::UnknownProperty { .. })
    ));
    assert_eq!(world.get(a, "speed"), Ok(5.0));
}

#[test]
fn mistakes_in_a_type_are_refused() {
    let mut types = EntityTypes::default();
    types.register(door()).unwrap();
    let new = |name: &str| EntityType::new(name, "");
    for (bad, reason) in [
        (door(), "already taken"),
        (new(""), "has no name"),
        (new("a").property("", 1.0, ""), "property has no name"),
        (new("a").property("name", "x", ""), "already has"),
        (
            new("a").property("x", 1.0, "").property("x", 2.0, ""),
            "two properties",
        ),
        (new("a").property("x", f64::INFINITY, ""), "not finite"),
        (
            new("a").shares("x").property("x", 1.0, ""),
            "no such property",
        ),
        (new("a").state("x", None, "").shares("x"), "reference"),
        (
            new("a").property("x", "c", "").choices(&[("b", "")]),
            "none of its choices",
        ),
        (
            new("a").property("x", 1.0, "").choices(&[("1", "")]),
            "only a text",
        ),
        (new("a").property("x", 1.0, "").range(2.0, None), "outside"),
        (new("a").property("x", 1.0, "").unit("m", 0.0), "step"),
        (new("a").property("x", "", "").range(0.0, 1.0), "no range"),
        (
            new("a").property("x", 1.0, "").means(Meaning::Color),
            "another kind",
        ),
    ] {
        let error = types.register(bad).unwrap_err().to_string();
        assert!(error.contains(reason), "{error}");
    }
    assert_eq!(types.iter().count(), 1);
}

#[test]
fn a_property_says_what_it_allows() {
    let entity_type = EntityType::new("crate", "Breaks")
        .property("pieces", "", "What it breaks into")
        .choices(&[("", "As it looks"), ("wood", "Boards")])
        .property("way", Vec3::ZERO, "Where it goes")
        .range(-10.0, 10.0)
        .unit("m", 0.25)
        .means(Meaning::Way)
        .with_icon("box")
        .with_script("scripts/crate.luau");
    let [pieces, _] = entity_type.properties() else {
        panic!("not two");
    };
    assert_eq!(pieces.value("wood"), Ok("wood".into()));
    assert_eq!(pieces.value(""), Ok("".into()));
    let error = pieces.value("Wood").unwrap_err().to_string();
    assert_eq!(error, r#""pieces" needs one of "", "wood", not "Wood""#);
    let json = serde_json::to_value(&entity_type).unwrap();
    assert_eq!(
        json["properties"][1]["allows"],
        serde_json::json!({
            "unit": "m", "min": -10.0, "max": 10.0, "step": 0.25, "meaning": "way",
        })
    );
    assert_eq!(json["script"], "scripts/crate.luau");
    let mut types = EntityTypes::default();
    types.register(entity_type).unwrap();
}

#[test]
fn programs_can_list_types_and_entity_state() {
    let mut world = world([
        EntityType::new("lamp", "Gives light")
            .property("on", true, "Shines at the start")
            .state("heat", 0.0, "In degrees")
            .shares("heat"),
        door(),
    ]);
    let types = serde_json::to_value(world.types()).unwrap();
    assert_eq!(types[0]["name"], "door");
    assert_eq!(types[0]["properties"].as_array().unwrap().len(), 5);
    assert_eq!(
        types[1],
        serde_json::json!({
            "name": "lamp",
            "description": "Gives light",
            "properties": [
                { "name": "on", "description": "Shines at the start", "default": { "bool": true } },
                {
                    "name": "heat",
                    "description": "In degrees",
                    "default": { "number": 0.0 },
                    "role": "state",
                    "shared": true,
                },
            ],
        })
    );

    let a = world.create("door").unwrap();
    world.set(a, "origin", Vec3::new(0.1, -2.0, 3.5)).unwrap();
    world.set(a, "partner", a).unwrap();
    // Changes in the last digit unless JSON numbers are read exactly.
    world.set(a, "speed", 632.0 / 7.0).unwrap();
    let state: Vec<(&str, &Value)> = world.values(a).unwrap().collect();
    let text = serde_json::to_string(&state).unwrap();
    let back: Vec<(String, Value)> = serde_json::from_str(&text).unwrap();
    assert_eq!(back.len(), 5);
    for (name, value) in back {
        assert_eq!(world.value(a, &name), Ok(&value));
    }
}

#[test]
fn only_marked_properties_of_named_entities_are_shared() {
    let mut world = world([
        EntityType::new("lamp", "")
            .property("heat", 1.0, "")
            .property("cost", 2.0, "")
            .shares("heat"),
        EntityType::new("bell", "")
            .property("heat", 3.0, "")
            .property("tone", 4.0, "")
            .shares("heat")
            .shares("tone"),
        door(),
    ]);
    for (type_name, name) in [
        ("door", "a"),
        ("lamp", ""),
        ("lamp", "b"),
        ("lamp", "a"),
        ("bell", "a"),
    ] {
        let id = world.create(type_name).unwrap();
        world.set_name(id, name).unwrap();
    }
    let shared = |world: &World| -> Vec<(String, String, Value)> {
        let all = world.shared().into_iter();
        all.map(|v| (v.entity.into(), v.property.into(), v.value.clone()))
            .collect()
    };
    let expected = |entity: &str, property: &str, value: f64| {
        (entity.to_string(), property.to_string(), value.into())
    };
    // Of two that share the same, the oldest counts.
    let [heat, tone] = [expected("a", "heat", 1.0), expected("a", "tone", 4.0)];
    let other = expected("b", "heat", 1.0);
    assert_eq!(shared(&world), [heat, tone, other]);
    let lamp = world.find("a").nth(1).unwrap();
    world.remove(lamp).unwrap();
    assert_eq!(shared(&world)[0], expected("a", "heat", 3.0));
}

#[test]
fn entities_run_oldest_first_and_new_ones_wait_for_the_next_step() {
    let ran = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&ran);
    let mut world = world([EntityType::new("spawner", "")
        .property("child", None, "")
        .logic(move |world, id| {
            log.lock().unwrap().push(id);
            if world.get::<Option<EntityId>>(id, "child")?.is_none() && world.ids().count() < 4 {
                let child = world.create("spawner")?;
                world.set(id, "child", child)?;
            }
            Ok(())
        })]);
    let ran_in_step = |world: &mut World| {
        world.step();
        std::mem::take(&mut *ran.lock().unwrap())
    };
    // `b` reuses the first slot, but is younger than `a`.
    let removed = world.create("spawner").unwrap();
    let a = world.create("spawner").unwrap();
    world.remove(removed).unwrap();
    let b = world.create("spawner").unwrap();

    assert_eq!(ran_in_step(&mut world), [a, b]);
    let all: Vec<EntityId> = world.ids().collect();
    assert_eq!(all.len(), 4);
    assert_eq!(ran_in_step(&mut world), all);
    assert_eq!(world.steps(), 2);
}

#[test]
fn entities_can_remove_themselves_and_others_during_a_step() {
    let mut world = world([
        EntityType::new("bomb", "")
            .property("target", None, "")
            .logic(|world, id| {
                if let Some(target) = world.get(id, "target")? {
                    world.remove(target)?;
                    // Takes over the slot, and must not run in its place.
                    world.create("counter")?;
                }
                world.remove(id)
            }),
        EntityType::new("counter", "")
            .property("count", 0.0, "")
            .logic(|world, id| {
                let count: f64 = world.get(id, "count")?;
                world.set(id, "count", count + 1.0)
            }),
    ]);
    let bomb = world.create("bomb").unwrap();
    let target = world.create("counter").unwrap();
    let bystander = world.create("counter").unwrap();
    world.set(bomb, "target", target).unwrap();
    world.step();

    assert!(!world.contains(bomb));
    assert!(!world.contains(target));
    let left: Vec<EntityId> = world.ids().collect();
    assert_eq!(left.len(), 2);
    assert_eq!(left[0], bystander);
    assert_eq!(world.get(bystander, "count"), Ok(1.0));
    assert_eq!(world.get(left[1], "count"), Ok(0.0));
}

#[test]
fn failing_logic_does_not_stop_the_others() {
    let mut world = world([
        EntityType::new("broken", "").logic(|world, id| world.set(id, "missing", 1.0)),
        EntityType::new("working", "")
            .property("ran", false, "")
            .logic(|world, id| world.set(id, "ran", true)),
    ]);
    world.create("broken").unwrap();
    let working = world.create("working").unwrap();
    world.step();
    assert_eq!(world.get(working, "ran"), Ok(true));
}

#[test]
fn names_are_shared_and_follow_changes() {
    let mut world = world([door()]);
    let [a, b, c] = [(); 3].map(|()| world.create("door").unwrap());
    for id in [c, a, b] {
        world.set_name(id, "gate").unwrap();
    }
    world.set_name(b, "exit").unwrap();
    assert_eq!(world.find("gate").collect::<Vec<_>>(), [a, c]);
    assert_eq!(world.find("exit").collect::<Vec<_>>(), [b]);
    world.set_name(b, "").unwrap();
    assert_eq!(world.find("exit").count(), 0);
    assert_eq!(world.find("").count(), 0);
}

#[test]
fn a_map_fills_the_world_and_reports_what_it_skips() {
    let mut world = world([door()]);
    // Left over from before the map, so the map must not refer to it.
    let old = world.create("door").unwrap();
    world.set_name(old, "right").unwrap();

    let warnings = world.create_from_map(&[
        map_entity(
            "door",
            &[
                ("name", "left"),
                ("partner", "right"),
                ("origin", "1 -2.5 3"),
                ("speed", "4"),
                ("locked", "true"),
                ("sound", "a b"),
            ],
        ),
        map_entity("dragon", &[("name", "smaug")]),
        map_entity(
            "door",
            &[
                ("name", "right"),
                ("partner", "smaug"),
                ("origin", "1 2"),
                ("speed", "inf"),
                ("locked", "maybe"),
                ("colour", "red"),
            ],
        ),
    ]);

    let left = world.find("left").next().unwrap();
    let right = world.find("right").nth(1).unwrap();
    assert_eq!(world.get(left, "partner"), Ok(Some(right)));
    assert_eq!(world.get(left, "origin"), Ok(Vec3::new(1.0, -2.5, 3.0)));
    assert_eq!(world.get(left, "speed"), Ok(4.0));
    assert_eq!(world.get(left, "locked"), Ok(true));
    assert_eq!(world.get(left, "sound"), Ok("a b"));

    for property in door().properties() {
        assert_eq!(world.value(right, &property.name), Ok(&property.default));
    }
    let messages: Vec<String> = warnings.first.iter().map(|w| w.to_string()).collect();
    assert_eq!(
        messages,
        [
            r#"map entity 1: there is no entity type "dragon""#,
            r#"map entity 2: "partner" refers to "smaug", which does not exist"#,
            r#"map entity 2: "origin" needs a vector, not "1 2""#,
            r#"map entity 2: "speed" must be a finite number"#,
            r#"map entity 2: "locked" needs a true or false value, not "maybe""#,
            r#"map entity 2: "door" has no property "colour""#,
        ]
    );
}

#[test]
fn messages_shorten_huge_text() {
    let mut world = world([door()]);
    let huge = "\u{e9}".repeat(1_000_000);
    let warnings = world.create_from_map(&[
        map_entity(&huge, &[]),
        map_entity(
            "door",
            &[("speed", &huge), ("partner", &huge), (&huge, "1")],
        ),
    ]);
    assert_eq!(warnings.total, 4);
    for warning in warnings.first {
        let message = warning.to_string();
        assert!(message.len() < 300 && message.contains("..."), "{message}");
    }
}

#[test]
fn vectors_in_a_map_need_three_finite_numbers() {
    let mut world = world([door()]);
    for text in ["", "1 2", "1 2 3 4", "1 2 x", "1 2 nan", "1 2 1e99"] {
        let warnings = world.create_from_map(&[map_entity("door", &[("origin", text)])]);
        assert_eq!(warnings.total, 1, "{text:?}");
    }
}

#[test]
fn an_oversized_map_fills_the_world_and_stops_with_one_warning() {
    let mut world = world([EntityType::new("item", "")]);
    let map = vec![map_entity("item", &[]); MAX_ENTITIES + 100];
    let warnings = world.create_from_map(&map);
    assert_eq!(warnings.total, 1);
    assert_eq!(warnings.first[0].entity, MAX_ENTITIES);
    assert_eq!(warnings.first[0].error, Error::TooManyEntities);
    assert_eq!(world.ids().count(), MAX_ENTITIES);
}

#[test]
fn only_the_first_warnings_are_kept() {
    let mut world = world([door()]);
    let mut map = vec![map_entity("dragon", &[]); MAX_WARNINGS + 5];
    map.push(map_entity("door", &[("wings", "2")]));
    let warnings = world.create_from_map(&map);
    assert_eq!(warnings.total, MAX_WARNINGS + 6);
    let entities: Vec<usize> = warnings.first.iter().map(|w| w.entity).collect();
    assert_eq!(entities, Vec::from_iter(0..MAX_WARNINGS));
    assert_eq!(world.ids().count(), 1);
}

/// Counts how often it was activated, and activates others.
fn switch() -> EntityType {
    EntityType::new("switch", "")
        .links("target", "What it activates")
        .state("count", 0.0, "")
        .activatable()
        .logic(|world, id| {
            if world.take_activation(id)? {
                let count: f64 = world.get(id, "count")?;
                world.set(id, "count", count + 1.0)?;
                world.activate_linked(id, "target")?;
            }
            Ok(())
        })
}

#[test]
fn links_activate_everything_with_one_of_their_names() {
    let mut world = world([switch()]);
    let named = |name, target| map_entity("switch", &[("name", name), ("target", target)]);
    let warnings = world.create_from_map(&[
        named("a", " b  c "),
        named("b", ""),
        named("b", ""),
        named("c", ""),
        named("d", ""),
    ]);
    assert_eq!(warnings.total, 0);
    let ids: Vec<_> = world.ids().collect();
    world.activate(ids[0]).unwrap();
    world.activate(ids[0]).unwrap();
    for _ in 0..5 {
        world.step();
    }
    let counts: Vec<f64> = ids
        .iter()
        .map(|id| world.get(*id, "count").unwrap())
        .collect();
    assert_eq!(counts, [1.0, 1.0, 1.0, 1.0, 0.0]);
}

#[test]
fn entities_that_start_each_other_run_once_a_step() {
    let mut world = world([switch()]);
    world.create_from_map(&[
        map_entity("switch", &[("name", "a"), ("target", "a b")]),
        map_entity("switch", &[("name", "b"), ("target", "a b")]),
    ]);
    let ids: Vec<_> = world.ids().collect();
    world.activate(ids[0]).unwrap();
    for _ in 0..100 {
        world.step();
    }
    for id in ids {
        assert_eq!(world.get(id, "count"), Ok(100.0));
    }
}

#[test]
fn broken_links_and_missing_shapes_are_reported() {
    let mut world = world([
        switch(),
        EntityType::new("lamp", ""),
        EntityType::new("wall", "").needs_shapes(),
    ]);
    let mut map = vec![
        map_entity("switch", &[("target", "lamp nobody lamp switch dragon")]),
        map_entity("lamp", &[("name", "lamp")]),
        map_entity("dragon", &[("name", "dragon")]),
        map_entity("wall", &[]),
        map_entity("switch", &[("target", "switch"), ("count", "3")]),
    ];
    map.extend(vec![
        map_entity("switch", &[("name", "switch")]);
        MAX_LINKED + 1
    ]);
    let warnings = world.create_from_map(&map);
    let messages: Vec<String> = warnings.first.iter().map(|w| w.to_string()).collect();
    assert_eq!(
        messages,
        [
            r#"map entity 2: there is no entity type "dragon""#,
            r#"map entity 0: "target" refers to "lamp", which can't be activated"#,
            r#"map entity 0: "target" refers to "nobody", which does not exist"#,
            r#"map entity 0: "target" refers to "lamp", which can't be activated"#,
            r#"map entity 0: "target" refers to "dragon", which does not exist"#,
            r#"map entity 0: "target" refers to more than 64 entities, so only the first are activated"#,
            r#"map entity 3: this "wall" has no shapes: give it a name, and add "entity" and that name to a box or wedge"#,
            r#"map entity 4: "target" refers to more than 64 entities, so only the first are activated"#,
            r#"map entity 4: "switch" has no property "count""#,
        ]
    );
}

#[test]
fn a_map_where_everything_starts_everything_stays_fast() {
    let mut world = world([switch()]);
    let names = "a ".repeat(500);
    let map = vec![map_entity("switch", &[("name", "a"), ("target", &names)]); 8192];
    world.create_from_map(&map);
    for id in world.ids().collect::<Vec<_>>() {
        world.activate(id).unwrap();
    }
    let start = std::time::Instant::now();
    for _ in 0..60 {
        world.step();
    }
    // A second of play. It takes about 0.1 seconds.
    assert!(
        start.elapsed() < Duration::from_secs(1),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn a_new_press_outlasts_an_older_release() {
    let mut world = world([door()]);
    let id = world.create("door").unwrap();
    let player = PlayerId::from_bits(1);
    let taken = |world: &mut World| {
        (
            world.take_press(id).unwrap(),
            world.take_release(id).unwrap(),
        )
    };
    world.press(id, player).unwrap();
    world.release(id).unwrap();
    assert_eq!(taken(&mut world), (true, true));
    assert_eq!(taken(&mut world), (false, false));
    // Let go and pressed again before the logic asked: still held.
    world.press(id, player).unwrap();
    world.release(id).unwrap();
    world.press(id, player).unwrap();
    assert_eq!(taken(&mut world), (true, false));
    world.release(id).unwrap();
    assert_eq!(taken(&mut world), (false, true));
    // What was removed can't be pressed, nor what takes its place by mistake.
    world.press(id, player).unwrap();
    world.remove(id).unwrap();
    let new = world.create("door").unwrap();
    assert!(world.press(id, player).is_err() && world.release(id).is_err());
    assert!(!world.take_press(new).unwrap() && !world.take_release(new).unwrap());
}

#[test]
fn a_changed_type_keeps_what_its_entities_have() {
    let lamp = EntityType::new("lamp", "")
        .property("power", 60.0, "")
        .property("color", "red", "")
        .property("old", 1.0, "")
        .property("place", 1.0, "")
        .state("count", 0.0, "");
    let mut world = world([door(), lamp, EntityType::new("wall", "")]);
    let [first, second] = [(); 2].map(|()| world.create("lamp").unwrap());
    let others = ["door", "wall"].map(|name| world.create(name).unwrap());
    world.set_name(first, "main").unwrap();
    world.set(first, "power", 5.0).unwrap();
    world.set(first, "count", 3.0).unwrap();

    let changed = EntityType::new("lamp", "Shines")
        .state("count", 7.0, "")
        .property("new", true, "")
        .property("place", Vec3::X, "")
        .property("power", 80.0, "")
        .property("color", "red", "")
        .logic(|world, id| {
            let count: f64 = world.get(id, "count")?;
            world.set(id, "count", count + 1.0)
        });
    world.change_type(changed).unwrap();
    // It comes before the others in the list.
    world.change_type(EntityType::new("alarm", "")).unwrap();
    world.step();

    assert_eq!(world.find("main").collect::<Vec<_>>(), [first]);
    assert_eq!(world.get(first, "power"), Ok(5.0));
    assert_eq!(world.get(second, "power"), Ok(80.0));
    assert_eq!(world.get(first, "count"), Ok(4.0));
    assert_eq!(world.get(second, "count"), Ok(1.0));
    assert_eq!(world.get(first, "color"), Ok("red"));
    assert_eq!(world.get(first, "new"), Ok(true));
    assert_eq!(world.get(first, "place"), Ok(Vec3::X));
    assert!(world.value(first, "old").is_err());
    let names = others.map(|id| world.type_of(id).unwrap().name());
    assert_eq!(names, ["door", "wall"]);
    let alarm = world.create("alarm").unwrap();
    assert_eq!(world.type_of(alarm).unwrap().name(), "alarm");
}

#[test]
fn nobody_can_be_put_outside_every_map_or_into_someone_else() {
    use physics_api::PlayerState;
    use world::{Arrival, Player, PlayerId};
    let mut world = World::new(EntityTypes::default(), Duration::from_millis(10));
    let [a, b] = [1, 2].map(PlayerId::from_bits);
    let player = |id, x| Player::new(id, PlayerState::at(Vec3::X * x), Vec3::X);
    world.set_players(vec![player(a, 0.0), player(b, 5.0)]);
    let to = |feet| Arrival {
        feet,
        yaw: None,
        keeps_speed: false,
    };
    for feet in [
        Vec3::X * f32::NAN,
        Vec3::Z * f32::INFINITY,
        Vec3::Y * 1e6,
        Vec3::X * 5.5,
    ] {
        assert!(!world.put_player(a, to(feet)), "{feet}");
    }
    let nowhere = Arrival {
        yaw: Some(f32::INFINITY),
        ..to(Vec3::ONE)
    };
    assert!(!world.put_player(a, nowhere));
    assert!(!world.put_player(PlayerId::from_bits(3), to(Vec3::ONE)));
    assert_eq!(*world.player(a).unwrap(), player(a, 0.0));
    // The place where someone is now counts, not the one before.
    assert!(world.put_player(b, to(Vec3::X * 9.0)));
    assert!(world.put_player(a, to(Vec3::X * 5.5)));
    assert!(!world.put_player(a, to(Vec3::X * 9.5)));
}

#[test]
fn a_view_from_elsewhere_stays_while_the_player_turns() {
    use physics_api::PlayerState;
    use std::f32::consts::FRAC_PI_2;
    use world::{Arrival, LookLimits, Player, View};
    let mut world = world([door()]);
    let camera = world.create("door").unwrap();
    let id = PlayerId::from_bits(1);
    let mut player = Player::new(id, PlayerState::at(Vec3::ZERO), Vec3::X);
    player.state.velocity = Vec3::X;
    world.set_players(vec![player]);
    let view = View {
        camera: Some(Vec3::Z),
        limits: LookLimits::new(Vec3::NEG_X, 0.5, 0.5),
    };
    assert!(world.control(id, camera, view).unwrap());
    let arrival = Arrival {
        feet: Vec3::ONE,
        yaw: Some(FRAC_PI_2),
        keeps_speed: true,
    };
    assert!(world.put_player(id, arrival));
    let looks = |world: &World, way: Vec3| {
        let direction = world.player(id).unwrap().direction;
        assert!(direction.distance(way) < 1e-5, "{direction}, not {way}");
    };
    looks(&world, Vec3::NEG_X);
    let velocity = world.player(id).unwrap().state.velocity;
    assert!(velocity.distance(Vec3::Y) < 1e-5, "{velocity}");

    // Without a place for the view, they get their own look back at once, and only once.
    let own = View::default();
    assert!(world.control(id, camera, own).unwrap());
    looks(&world, Vec3::Y);
    let arrival = Arrival {
        yaw: Some(0.0),
        ..arrival
    };
    assert!(world.put_player(id, arrival));
    world.end_control(id);
    looks(&world, Vec3::X);
}

#[test]
fn links_still_activate_after_shatter_or_remove_in_the_same_step() {
    use physics_api::PlayerState;
    use world::Player;
    let pane = EntityType::new("pane", "Breaks")
        .links("target", "What it starts")
        .property("count", 0.0, "Not a link")
        .activatable()
        .logic(|world, id| {
            if world.take_activation(id)? {
                world.shatter(id)?;
                world.activate_linked(id, "target")?;
            }
            Ok(())
        });
    let mut world = world([pane, switch()]);
    let player_id = PlayerId::from_bits(7);
    world.set_players(vec![Player::new(
        player_id,
        PlayerState::at(Vec3::ZERO),
        Vec3::X,
    )]);
    let warnings = world.create_from_map(&[
        map_entity("pane", &[("name", "glass"), ("target", "glass bell")]),
        map_entity("switch", &[("name", "bell")]),
    ]);
    assert_eq!(warnings.total, 0);
    let glass = world.find("glass").next().unwrap();
    let bell = world.find("bell").next().unwrap();
    world.activate_by(glass, Some(player_id)).unwrap();
    world.step();

    assert!(!world.contains(glass));
    assert!(world.broken().contains(&glass));
    // Activated with the same user, and the shattered pane did not activate itself.
    assert_eq!(world.get(bell, "count"), Ok(1.0));
    assert_eq!(world.user(bell), Ok(Some(player_id)));
    assert_eq!(
        world.activate_linked(glass, "count"),
        Err(Error::WrongKind {
            property: "count".into(),
            holds: "number",
        })
    );
    assert!(matches!(
        world.activate_linked(glass, "missing"),
        Err(Error::UnknownProperty { .. })
    ));

    // After the next step begins, the removed entity is forgotten.
    world.step();
    assert_eq!(
        world.activate_linked(glass, "target"),
        Err(Error::Removed(glass))
    );
}
