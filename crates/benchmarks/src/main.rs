// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The work that `compare.py` measures. `docs/performance.md` describes it.
//!
//! `benchmarks` runs everything and prints how long it took, `benchmarks NAME`
//! runs one, and `benchmarks --list` prints the names.

mod map;
mod work;

use std::process::ExitCode;
use std::time::{Duration, Instant};

/// Gets everything ready, and returns the work to measure. The work must do
/// the same every time, so nothing in it may depend on the clock or on chance.
type Prepare = fn() -> Box<dyn FnMut()>;

const BENCHMARKS: &[(&str, Prepare)] = &[
    ("map-read", work::map_read),
    ("map-light", work::map_light),
    ("map-visibility", work::map_visibility),
    ("movement", work::movement),
    ("entities", work::entities),
    ("messages", work::messages),
    ("multiplayer", work::multiplayer),
    ("drawing", work::drawing),
    ("drawing-rooms", work::drawing_rooms),
];

/// Valgrind counts only while this runs, and finds it by its name.
#[unsafe(no_mangle)]
#[inline(never)]
fn isotope_measured_work(work: &mut dyn FnMut()) -> Duration {
    let start = Instant::now();
    work();
    start.elapsed()
}

fn main() -> ExitCode {
    let wanted = std::env::args().nth(1);
    if wanted.as_deref() == Some("--list") {
        for (name, _) in BENCHMARKS {
            println!("{name}");
        }
        return ExitCode::SUCCESS;
    }
    let mut found = false;
    for (name, prepare) in BENCHMARKS {
        if wanted.as_ref().is_none_or(|w| w == name) {
            found = true;
            let time = isotope_measured_work(&mut prepare());
            println!("{name}: {:.2} ms", time.as_secs_f64() * 1000.0);
        }
    }
    if !found {
        eprintln!("There is no such benchmark. Try --list.");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    /// The work checks its own results.
    #[test]
    fn every_benchmark_works() {
        for (_, prepare) in super::BENCHMARKS {
            prepare()();
        }
    }
}
