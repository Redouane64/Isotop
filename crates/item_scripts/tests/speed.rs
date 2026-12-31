// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How long scripts take. Run it by hand:
//! `cargo test --release -p item_scripts --test speed -- --ignored --nocapture`

mod common;

use common::{LONG, from_guide, step, with_errors};
use item_scripts::Times;
use std::time::{Duration, Instant};

#[test]
#[ignore = "it only measures"]
fn measure_the_examples_of_the_guide() {
    const CALLS: u32 = 200_000;
    let sources = [from_guide(0), from_guide(1)];
    let start = Instant::now();
    let sources = [("torch", &*sources[0]), ("pistol", &*sources[1])];
    let (mut scripts, errors) = with_errors(&sources, LONG);
    assert!(errors.is_empty(), "{errors:?}");
    eprintln!("loading both: {:?}", start.elapsed());
    for (item, action) in [("torch", "light"), ("pistol", "fire")] {
        for (what, every) in [("idle", u32::MAX), ("a press every 20 steps", 20)] {
            let mut state = scripts.start(item, 0, 0).unwrap();
            let mut times: Vec<Duration> = (1..=CALLS)
                .map(|i| {
                    scripts.begin(Duration::ZERO);
                    let actions: &[&str] = if i % every == 0 { &[action] } else { &[] };
                    let start = Instant::now();
                    step(&mut scripts, item, &mut state, actions);
                    start.elapsed()
                })
                .collect();
            let mean = times.iter().sum::<Duration>() / CALLS;
            times.sort();
            let [half, most] = [0.5, 0.999].map(|share| times[(f64::from(CALLS) * share) as usize]);
            let longest = times.last().unwrap();
            eprintln!(
                "{item}, {what}: mean {mean:?}, median {half:?}, 99.9 % {most:?}, longest {longest:?}"
            );
        }
    }
    // How often a pause of the system ends a call that did nothing wrong.
    let (mut scripts, _) = with_errors(&sources, Times::default());
    let mut state = scripts.start("pistol", 0, 0).unwrap();
    let log = common::logged(|| {
        for i in 0..CALLS {
            scripts.begin(Duration::from_secs(1) * i / 60);
            step(&mut scripts, "pistol", &mut state, &[]);
        }
    });
    eprintln!(
        "with the usual limits: {}",
        if log.is_empty() { "no rest" } else { &log }
    );
}
