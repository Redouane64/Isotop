// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::{fs::File, time::Duration};
use world::{EntityType, EntityTypes, MAX_WARNINGS, MapEntity, World};

#[test]
fn a_repeated_failure_is_logged_once_until_the_logic_works_again() {
    let mut types = EntityTypes::default();
    types
        .register(
            EntityType::new("lamp", "")
                .property("broken", true, "")
                .logic(|world, id| match world.get(id, "broken")? {
                    true => world.set(id, "missing", 1.0),
                    false => Ok(()),
                }),
        )
        .unwrap();
    let mut world = World::new(types, Duration::from_millis(10));
    let lamp = world.create("lamp").unwrap();

    let path = std::env::temp_dir().join(format!("isotope-world-{}.log", std::process::id()));
    let log = tracing_subscriber::fmt()
        .with_writer(File::create(&path).unwrap())
        .finish();
    let failures = || {
        let text = std::fs::read_to_string(&path).unwrap();
        text.matches("entity logic failed").count()
    };
    tracing::subscriber::with_default(log, || {
        world.step();
        world.step();
        assert_eq!(failures(), 1);

        world.set(lamp, "broken", false).unwrap();
        world.step();
        world.set(lamp, "broken", true).unwrap();
        world.step();
        assert_eq!(failures(), 2);
    });
    std::fs::remove_file(path).unwrap();
}

#[test]
fn thousands_of_failing_entities_write_few_lines() {
    let mut types = EntityTypes::default();
    let lamp = EntityType::new("lamp", "").logic(|world, id| {
        // Works again and again in between.
        match world.steps() % 2 {
            0 => world.set(id, "missing", 1.0),
            _ => Ok(()),
        }
    });
    types.register(lamp).unwrap();
    let mut world = World::new(types, Duration::from_millis(10));
    for _ in 0..8192 {
        world.create("lamp").unwrap();
    }

    let path = std::env::temp_dir().join(format!("isotope-many-{}.log", std::process::id()));
    let log = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(File::create(&path).unwrap())
        .finish();
    let text = || std::fs::read_to_string(&path).unwrap();
    tracing::subscriber::with_default(log, || {
        world.step();
        let first = text();
        assert_eq!(
            first.matches("entity logic failed entity=").count(),
            MAX_WARNINGS
        );
        assert!(first.contains("has no property"), "{first}");
        let left_out = format!("left_out={}", 8192 - MAX_WARNINGS);
        assert!(first.contains(&left_out), "{first}");
        assert_eq!(first.lines().count(), MAX_WARNINGS + 1);
        for _ in 0..200 {
            world.step();
        }
        // The number doubles from one line to the next.
        assert!(text().lines().count() < MAX_WARNINGS + 10);
    });
    std::fs::remove_file(path).unwrap();
}

#[test]
fn what_differs_from_a_saved_game_is_logged() {
    let world = |names: &[&str]| {
        let mut types = EntityTypes::default();
        types.register(EntityType::new("door", "")).unwrap();
        let mut world = World::new(types, Duration::from_millis(10));
        let entities = names.iter().map(|name| MapEntity {
            type_name: "door",
            properties: vec![("name", *name)],
            body: None,
        });
        world.create_from_map(&entities.collect::<Vec<_>>());
        world
    };
    let many: Vec<String> = (0..50).map(|n| format!("many{n}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let saved = world(&["old", "both"]).save();

    let path = std::env::temp_dir().join(format!("isotope-differs-{}.log", std::process::id()));
    let logged = |change: &dyn Fn()| {
        let log = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(File::create(&path).unwrap())
            .finish();
        tracing::subscriber::with_default(log, change);
        std::fs::read_to_string(&path).unwrap()
    };
    let text = logged(&|| world(&["both", "new"]).restore(&saved).unwrap());
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    assert!(lines[0].contains("has a new entity") && lines[0].contains("new\\\""));
    assert!(lines[1].contains("no longer has") && lines[1].contains("old\\\""));

    let same = logged(&|| world(&["old", "both"]).restore(&saved).unwrap());
    assert_eq!(same, "");
    let text = logged(&|| world(&many).restore(&saved).unwrap());
    assert_eq!(text.lines().count(), MAX_WARNINGS + 1);
    assert!(text.contains(&format!("left_out={}", 52 - MAX_WARNINGS)));
    // One that fails reports only its error.
    let mut bad = saved.clone();
    bad.entities[1].kind = 7;
    let text = logged(&|| assert!(world(&["new"]).restore(&bad).is_err()));
    assert_eq!(text, "");
    std::fs::remove_file(&path).unwrap();
}
