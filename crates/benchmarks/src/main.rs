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
    ("movement-field", work::movement_field),
    ("entities", work::entities),
    ("messages", work::messages),
    ("encryption", work::encryption),
    ("multiplayer", work::multiplayer),
    ("resting", work::resting),
    ("trains", work::trains),
    ("pieces-field", work::pieces_field),
    ("drawing", work::drawing),
    ("drawing-rooms", work::drawing_rooms),
    ("poses-field", work::poses_field),
    ("sounds", work::sounds),
    ("echo", work::echo),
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
    use game_client::scene::camera;
    use game_client::view::View;
    use render_api::Frame;
    use std::time::Duration;

    #[test]
    fn hidden_ones_of_fifty_rooms_are_not_drawn() {
        let (mut renderer, scene, eye) = super::work::rooms();
        for turn in 0..16 {
            let camera = camera(eye, turn as f32 * std::f32::consts::FRAC_PI_8, -0.1);
            let view = View::new(&camera, 320.0 / 180.0);
            let statistics = scene.statistics(&view, &[]);
            assert_eq!(statistics.areas, 50);
            assert!((2..=25).contains(&statistics.visible_areas));
            // Joined parts bring some hidden triangles along, for fewer commands.
            assert!(statistics.drawn_triangles < statistics.triangles * 2 / 3);

            let mut picture = |view| {
                let draws = &scene.draws(view, &[], &[], Duration::ZERO);
                let clear = [0.0; 3];
                let frame = Frame {
                    camera,
                    area: None,
                    clear,
                    sky: None,
                    fog: None,
                    draws,
                    sprites: &[],
                    overlay: &Default::default(),
                    lights: &[],
                };
                renderer.render(&frame).unwrap();
                renderer.capture().unwrap().rgba
            };
            assert!(picture(Some(&view)) == picture(None));
        }
    }

    /// The work checks its own results.
    #[test]
    fn every_benchmark_works() {
        for (_, prepare) in super::BENCHMARKS {
            prepare()();
        }
    }
}
