// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::time::Duration;
use world::{EntityTypes, World};

fn numbers(seed: u64) -> Vec<f64> {
    let mut world = World::new(EntityTypes::default(), Duration::from_millis(10));
    world.seed_random(seed);
    (0..10_000).map(|_| world.random()).collect()
}

#[test]
fn random_numbers_are_even_and_depend_on_the_seed() {
    let some = numbers(1);
    assert_eq!(some, numbers(1));
    assert_ne!(some, numbers(2));
    assert!(some.iter().all(|n| (0.0..1.0).contains(n)));
    for tenth in 0..10 {
        let within = some.iter().filter(|n| (**n * 10.0) as usize == tenth);
        let count = within.count();
        assert!((850..1150).contains(&count), "{count} in tenth {tenth}");
    }
}
