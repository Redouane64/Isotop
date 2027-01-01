// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Measures the real game, without a screen, on a list with a module that measures
//! nothing itself.

use game_client::Client;
use isotope_game::{Options, start};
use map_api::{Entity, Format};
use measurements::{DRAW_CALLS, ENTITIES, Report, WAITING};
use modules::{Info, Module, RegisterError, Registry, assemble};
use platform_api::{Platform, WindowOptions};
use platform_test::Scripted;
use std::hint::black_box;
use std::time::{Duration, Instant};
use world::{EntityType, EntityTypes};

const FRAMES: u32 = 20;
const DELAY: Duration = Duration::from_millis(20);

/// Has an entity type that takes this long at every step, and a map with one.
struct Slow(Duration);

impl Module for Slow {
    fn info(&self) -> Info {
        Info {
            name: "slow",
            version: "1.0.0",
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.provide(Format {
            name: "slow",
            parse: |_| {
                let room = "isotope-map 1\nspawn at 0 0 0\n\
                    box min -2 -2 -1 max 2 2 0 texture tiles";
                let mut map = map_text::parse(room.as_bytes())?;
                map.entities.push(Entity {
                    line: None,
                    type_name: "sleeper".into(),
                    properties: Vec::new(),
                });
                Ok(map)
            },
        })?;
        let delay = self.0;
        let sleeper = EntityType::new("sleeper", "Takes its time").logic(move |_, _| {
            std::thread::sleep(delay);
            Ok(())
        });
        Ok(registry.slot::<EntityTypes>().register(sleeper)?)
    }
}

/// The game after some frames, all of them measured.
fn play(delay: Duration) -> Client {
    let platform = Scripted {
        frame_time: Duration::from_millis(16),
        frames: FRAMES,
        events: Vec::new(),
        scale: 1.0,
    };
    let modules: &[&dyn Module] = &[
        &render_soft::SoftModule,
        &platform,
        &net_memory::MemoryModule,
        &physics_classic::ClassicModule,
        &audio_silent::SilentModule,
        &Slow(delay),
    ];
    let mut registry = assemble(modules).unwrap();
    let mut client = start(&mut registry, Options::default(), |_| {}).unwrap();
    client.measure(true);
    let platform: Box<dyn Platform> = registry.take().unwrap();
    let window = WindowOptions {
        title: String::new(),
        width: 32,
        height: 18,
        icon: None,
    };
    platform.run(window, &mut client).unwrap();
    client.measure(false);
    client
}

/// The time of a module in all frames together, in milliseconds.
fn total(report: &Report, name: &str) -> f64 {
    let found = report.times.iter().find(|time| time.name == name);
    let time = found.unwrap_or_else(|| panic!("no {name} in {report:?}"));
    time.time.average * report.frames as f64
}

#[test]
fn a_slow_module_stands_out_in_the_report() {
    let client = play(DELAY);
    let report = client.measurements().report().unwrap();
    let slow = total(&report, "slow");
    // One step for each frame but the first, and sleeping can only take longer. The
    // report rounds a little.
    let least = DELAY.as_secs_f64() * 1000.0 * f64::from(FRAMES - 1);
    assert!(slow >= least * 0.99, "{report:?}");
    for time in &report.times {
        let is_other = ![WAITING, "slow"].contains(&time.name);
        assert!(
            !is_other || total(&report, time.name) < slow / 2.0,
            "{report:?}"
        );
    }
    // Those that the engine calls have their own names.
    for name in ["game_client", "game_server", "physics_classic", "soft"] {
        total(&report, name);
    }
    let count = |name| {
        let found = report.counts.iter().find(|count| count.name == name);
        found.map(|count| count.last)
    };
    assert_eq!(count(ENTITIES), Some(1));
    assert!(count(DRAW_CALLS) > Some(0));
}

/// Counts what a frame would measure, and what each of that costs while nobody looks.
#[test]
fn it_costs_next_to_nothing_while_nobody_looks() {
    let client = play(Duration::ZERO);
    let frames = client.measurements().frames();
    let calls = frames.iter().map(|frame| frame.calls).max().unwrap();
    assert!(calls >= 10, "only {calls}");
    const TIMES: u32 = 100_000;
    // The fastest of some tries, because the computer has other work too.
    let tries = (0..10).map(|_| {
        let start = Instant::now();
        for _ in 0..TIMES {
            let _time = measurements::time(black_box("module"));
            measurements::add(black_box("number"), black_box(1));
        }
        start.elapsed()
    });
    let each = tries.min().unwrap() / TIMES;
    let cost = each * calls as u32;
    let most = Duration::from_secs(1) / 60 / 100;
    assert!(cost < most, "{calls} calls of {each:?} take {cost:?}");
}
