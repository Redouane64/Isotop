// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::{fs::File, time::Duration};
use world::{EntityType, EntityTypes, World};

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
