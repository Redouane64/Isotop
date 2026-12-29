// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A program of its own: the real game, on another list of modules, so that it
//! needs no screen, no graphics card and no network.

use isotope_game::{Options, start};
use map_api::{Entity, Format};
use modules::{Info, Module, RegisterError, Registry, assemble};
use platform_api::{Platform, WindowOptions};
use platform_test::Scripted;
use std::collections::HashSet;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use world::{EntityType, EntityTypes};

const MODULES: &[&dyn Module] = &[
    &render_soft::SoftModule,
    &Scripted {
        frame_time: Duration::from_millis(16),
        frames: 20,
        events: Vec::new(),
    },
    &net_memory::MemoryModule,
    &physics_classic::ClassicModule,
    &map_text::TextModule,
];

fn window() -> WindowOptions {
    WindowOptions {
        title: String::new(),
        width: 160,
        height: 90,
    }
}

#[test]
fn the_game_runs_on_other_modules() {
    let mut registry = assemble(MODULES).unwrap();
    let mut client = start(&mut registry, Options::default(), |_| {}).unwrap();
    let platform: Box<dyn Platform> = registry.take().unwrap();
    platform.run(window(), &mut client).unwrap();
    assert!(client.session().player().is_some());
    let picture = client.capture().unwrap().unwrap();
    let colors: HashSet<_> = picture.rgba.as_chunks::<4>().0.iter().collect();
    assert!(
        colors.len() > 100,
        "the picture has {} colors",
        colors.len()
    );
}

static STEPS: AtomicU32 = AtomicU32::new(0);

/// Adds an entity type, and a map format that puts one such entity in every map.
struct Counter;

impl Module for Counter {
    fn info(&self) -> Info {
        Info {
            name: "counter",
            version: "1.0.0",
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.provide(Format {
            name: "counted",
            parse: |bytes| {
                let mut map = map_text::parse(bytes)?;
                map.entities.push(Entity {
                    line: None,
                    type_name: "counter".into(),
                    properties: Vec::new(),
                });
                Ok(map)
            },
        })?;
        let counter = EntityType::new("counter", "Counts steps").logic(|_, _| {
            STEPS.fetch_add(1, Ordering::Relaxed);
            Ok(())
        });
        Ok(registry.slot::<EntityTypes>().register(counter)?)
    }
}

#[test]
fn entity_types_of_a_module_run_in_the_game() {
    let mut modules = MODULES.to_vec();
    modules[4] = &Counter;
    let mut registry = assemble(&modules).unwrap();
    let mut client = start(&mut registry, Options::default(), |_| {}).unwrap();
    let platform: Box<dyn Platform> = registry.take().unwrap();
    platform.run(window(), &mut client).unwrap();
    // The last of the 20 frames is at 304 ms, and the first step at 0.
    assert_eq!(STEPS.load(Ordering::Relaxed), 19);
}

#[test]
fn a_module_that_is_left_out_is_named_at_startup() {
    let error = |modules: &[&dyn Module], options| {
        let mut registry = assemble(modules).unwrap();
        start(&mut registry, options, |_| {})
            .err()
            .unwrap()
            .to_string()
    };
    for (left_out, needed) in [
        (0, "render_api::Renderers"),
        (2, "net_api::LocalNetwork"),
        (3, "physics_api::Backend"),
        (4, "map_api::Format"),
    ] {
        let mut modules = MODULES.to_vec();
        modules.remove(left_out);
        assert_eq!(
            error(&modules, Options::default()),
            format!("no module in the list registered a `{needed}`")
        );
    }
    let online = Options {
        connect: Some("127.0.0.1".into()),
        ..Options::default()
    };
    assert_eq!(
        error(MODULES, online),
        "no module in the list registered a `net_api::OnlineNetwork`"
    );
}

#[test]
fn the_modules_of_the_real_game_fit_together() {
    let mut registry = assemble(isotope_game::MODULES).unwrap();
    assert!(registry.take::<Box<dyn Platform>>().is_ok());
    start(&mut registry, Options::default(), |_| {}).unwrap();
}
