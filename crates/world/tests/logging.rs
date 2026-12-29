// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::{fs::File, time::Duration};
use world::{EntityType, EntityTypes, MAX_WARNINGS, World};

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
