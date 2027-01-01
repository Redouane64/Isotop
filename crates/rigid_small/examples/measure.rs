// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How long steps take with people that fall: `cargo run --release -p rigid_small --example
//! measure`.

use glam::{Quat, Vec3};
use rigid_api::Around;
use rigid_checks::{person, room};
use std::time::Instant;

const SECONDS: f32 = 1.0 / 60.0;
const ROUNDS: usize = 20;

fn main() {
    let air = |_, _: Vec3| Around {
        gain: Vec3::NEG_Z * 20.32,
        ..Around::default()
    };
    for count in [1, 8, 16] {
        let (mut average, mut worst, mut resting) = (Vec::new(), Vec::new(), Vec::new());
        let (mut rest, mut slowest, mut awake) = (Vec::new(), 0.0f32, 0);
        for round in 0..ROUNDS {
            let mut rigid = (rigid_small::BACKEND.create)(&room());
            let ids: Vec<_> = (0..count)
                .filter_map(|i| {
                    let at = Vec3::new((i % 4) as f32 * 1.6 - 2.4, (i / 4) as f32 * 1.6 - 2.4, 0.3);
                    let yaw = (i * 7 + round) as f32 * 0.9;
                    let velocity = Quat::from_rotation_z(yaw * 1.7) * Vec3::X * 3.0;
                    rigid.add(&person(at, yaw, velocity))
                })
                .collect();
            let mut times = Vec::new();
            let mut rested = None;
            for step in 0..20 * 60 {
                let start = Instant::now();
                rigid.step(SECONDS, &air);
                times.push(start.elapsed().as_secs_f64() * 1e6);
                if rested.is_none() && ids.iter().all(|id| rigid.is_resting(*id)) {
                    rested = Some(step);
                }
            }
            average.push(times[..180].iter().sum::<f64>() / 180.0);
            worst.push(times[..180].iter().copied().fold(0.0, f64::max));
            match rested {
                Some(step) => {
                    let seconds = (step + 1) as f32 * SECONDS;
                    rest.push(seconds);
                    slowest = slowest.max(seconds);
                    let still = &times[step + 1..];
                    resting.push(still.iter().sum::<f64>() / still.len() as f64);
                }
                None => awake += 1,
            }
        }
        // The middle one of all rounds, so that other programs don't count.
        let middle = |values: &mut Vec<f64>| {
            values.sort_by(f64::total_cmp);
            values.get(values.len() / 2).copied().unwrap_or(f64::NAN)
        };
        println!(
            "{count:2} people: {:.0} us a step, worst {:.0} us, at rest {:.2} us; rest after \
             {:.1} s, at most {slowest:.1} s; {awake} of {ROUNDS} rounds never rest",
            middle(&mut average),
            middle(&mut worst),
            middle(&mut resting),
            rest.iter().sum::<f32>() / rest.len() as f32,
        );
    }
}
