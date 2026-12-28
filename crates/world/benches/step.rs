// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Times one step of 10,000 simple entities, and fails if it takes too long.
//! Run with `cargo bench -p world`.

use std::time::{Duration, Instant};
use world::{EntityType, EntityTypes, Vec3, World};

const ENTITIES: usize = 10_000;
const STEPS: usize = 1_000;
const TARGET: Duration = Duration::from_millis(2);

fn main() {
    let mut types = EntityTypes::default();
    types
        .register(
            EntityType::new("ball", "Bounces between two walls")
                .property("origin", Vec3::ZERO, "Position in metres")
                .property("velocity", Vec3::X, "Metres per second")
                .logic(|world, id| {
                    let origin: Vec3 = world.get(id, "origin")?;
                    let velocity: Vec3 = world.get(id, "velocity")?;
                    let next = origin + velocity * world.step_length().as_secs_f32();
                    if next.x.abs() > 1.0 {
                        world.set(id, "velocity", -velocity)
                    } else {
                        world.set(id, "origin", next)
                    }
                }),
        )
        .unwrap();
    let mut world = World::new(types, Duration::from_millis(10));
    for i in 0..ENTITIES {
        let id = world.create("ball").unwrap();
        let speed = 1.0 + (i % 100) as f32 / 10.0;
        world.set(id, "velocity", Vec3::X * speed).unwrap();
    }

    let mut times: Vec<Duration> = (0..STEPS)
        .map(|_| {
            let start = Instant::now();
            world.step();
            start.elapsed()
        })
        .collect();
    times.sort();

    // The median, because other programs on the machine disturb single steps.
    let median = times[STEPS / 2];
    println!(
        "{ENTITIES} entities, {STEPS} steps: median {median:?}, 99% within {:?}, slowest {:?} (target {TARGET:?})",
        times[STEPS * 99 / 100],
        times[STEPS - 1],
    );
    if median > TARGET {
        eprintln!("The median step missed the target.");
        std::process::exit(1);
    }
}
