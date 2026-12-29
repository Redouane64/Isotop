// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Entities from the text of a map to a running server, with a type that a
//! module adds.

use game_server::{Config, Server};
use modules::*;
use net_api::Network as _;
use std::fs::File;
use std::time::Duration;
use world::{EntityType, EntityTypes, MAX_WARNINGS, Vec3};

struct Lifts;

impl Module for Lifts {
    fn info(&self) -> Info {
        Info {
            name: "lifts",
            version: "1.0.0",
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let lift = EntityType::new("lift", "A platform that rises")
            .property("origin", Vec3::ZERO, "Position in metres")
            .property("speed", 1.0, "Metres per second")
            .logic(|world, id| {
                let origin: Vec3 = world.get(id, "origin")?;
                let speed: f64 = world.get(id, "speed")?;
                let rise = speed * world.step_length().as_secs_f64();
                world.set(id, "origin", origin + Vec3::Z * rise as f32)
            });
        Ok(registry.slot::<EntityTypes>().register(lift)?)
    }
}

/// Starts a server on this map and returns it with what it logged.
fn start(entities: &str) -> (Server, String) {
    let text = format!("isotope-map 1\nspawn at 0 0 0\n{entities}");
    let map = map_text::parse(text.as_bytes()).unwrap();
    let mut registry = assemble(&[&Lifts]).unwrap();
    let config = Config {
        map: &map,
        map_name: "test".into(),
        map_checksum: 0,
        max_players: 1,
        entity_types: registry.take().unwrap(),
    };
    let network = net_memory::Network::default();
    let transport = network.open(([127, 0, 0, 1], 0).into()).unwrap();

    // The names of threads differ between tests.
    let thread = std::thread::current().name().unwrap().replace(':', "-");
    let path = std::env::temp_dir().join(format!("isotope-{}-{thread}.log", std::process::id()));
    let log = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(File::create(&path).unwrap())
        .finish();
    let server = tracing::subscriber::with_default(log, || {
        Server::new(transport, physics_classic::BACKEND, config).unwrap()
    });
    let log = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    (server, log)
}

#[test]
fn an_entity_in_a_map_runs_at_the_fixed_rate() {
    let (mut server, _) = start("entity lift name cargo origin \"1 2 3\" speed 0.5");
    let origin = |server: &Server| -> Vec3 {
        let world = server.world();
        world
            .get(world.find("cargo").next().unwrap(), "origin")
            .unwrap()
    };
    assert_eq!(origin(&server), Vec3::new(1.0, 2.0, 3.0));
    // Uneven updates, as on a busy computer.
    for millis in [0, 50, 51, 200, 340, 480, 481, 600, 750, 900, 1000] {
        server.update(Duration::from_millis(millis));
    }
    // The first step is at 0 seconds and the last at 1.
    assert_eq!(server.world().steps(), 61);
    let expected = Vec3::new(1.0, 2.0, 3.0 + 0.5 * 61.0 / 60.0);
    assert!(origin(&server).distance(expected) < 1e-4);
}

#[test]
fn a_mistake_in_an_entity_is_logged_with_its_line() {
    let (server, log) = start("entity dragon\n\nentity lift speed fast weight 3\nentity lift");
    assert_eq!(server.world().ids().count(), 2);
    for (line, error) in [
        (3, r#"there is no entity type "dragon""#),
        (5, r#""speed" needs a number, not "fast""#),
        (5, r#""lift" has no property "weight""#),
    ] {
        let expected = format!("skipped a part of the map line={line} error={error}");
        assert!(log.contains(&expected), "{expected} is not in\n{log}");
    }
    let summary = "map entities created entities=2 warnings=3";
    assert!(log.contains(summary), "{log}");
}

#[test]
fn a_hostile_map_cannot_flood_the_log() {
    let (server, log) = start(&"entity dragon\n".repeat(map_api::MAX_ENTITIES));
    assert_eq!(server.world().ids().count(), 0);
    assert_eq!(log.matches("skipped a part").count(), MAX_WARNINGS);
    let summary = format!("entities=0 warnings={}", map_api::MAX_ENTITIES);
    assert!(log.contains(&summary), "{log}");
}
