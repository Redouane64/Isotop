// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use measurements::{Recorder, registering};
use std::thread::sleep;
use std::time::Duration;
use world::{EntityType, EntityTypes, World};

#[test]
fn logic_counts_for_the_module_that_registered_its_type() {
    let mut types = EntityTypes::default();
    let sleeper = |name: &str, milliseconds| {
        EntityType::new(name, "").logic(move |_, _| {
            sleep(Duration::from_millis(milliseconds));
            Ok(())
        })
    };
    registering("doors", || types.register(sleeper("door", 10))).unwrap();
    registering("trains", || types.register(sleeper("train", 40))).unwrap();
    types.register(sleeper("other", 5)).unwrap();
    let mut world = World::new(types, Duration::from_millis(15));
    for name in ["door", "train", "door", "other", "door"] {
        world.create(name).unwrap();
    }
    let mut recorder = Recorder::default();
    recorder.begin("game");
    world.step();
    recorder.pause();
    let times = &recorder.frames()[0].times;
    let of = |name| times.iter().find(|(known, _)| *known == name).unwrap().1;
    // Sleeping can only take longer.
    for (name, least) in [("doors", 30), ("trains", 40), ("world", 5)] {
        let time = of(name);
        assert!(time >= Duration::from_millis(least), "{times:?}");
    }
    assert!(of("game") < of("trains"), "{times:?}");
    assert_eq!(times.len(), 5, "{times:?}");
}
