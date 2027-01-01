// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use measurements::{MAX_FRAMES, MEMORY, Recorder, Unit, WAITING, module, registering, time};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Returns how long it really took, which can be much longer on a busy computer.
fn work(milliseconds: u64) -> Duration {
    let start = Instant::now();
    sleep(Duration::from_millis(milliseconds));
    start.elapsed()
}

#[test]
fn each_module_gets_only_its_own_time() {
    let mut recorder = Recorder::default();
    let start = Instant::now();
    recorder.begin("game");
    let (world, doors) = {
        let _outer = time("world");
        let before = work(10);
        let doors = {
            let _inner = time("doors");
            work(40)
        };
        // The same name again, inside of itself.
        let _same = time("world");
        (before + work(10), doors)
    };
    recorder.end();
    let waiting = work(30);
    recorder.pause();
    let all = start.elapsed();
    let frame = &recorder.frames()[0];
    let of = |name| {
        let mut found = frame.times.iter().filter(|(known, _)| *known == name);
        found.next().map(|(_, time)| *time).unwrap()
    };
    let sum: Duration = frame.times.iter().map(|(_, time)| *time).sum();
    assert_eq!(sum, frame.took);
    // Each has at least its own work, so with this sum, none has the work of another.
    assert!(of("world") >= world && of("doors") >= doors && of(WAITING) >= waiting);
    assert!(sum <= all);
}

#[test]
fn a_report_explains_the_slowest_frame() {
    let mut recorder = Recorder::default();
    for i in 0..20 {
        recorder.begin("game");
        measurements::add("shots", i);
        measurements::add("shots", 1);
        measurements::set_bytes("pictures", 5);
        measurements::set_bytes("pictures", 7);
        if i == 12 {
            let _time = time("scripts");
            work(50);
        }
        recorder.end();
    }
    recorder.pause();
    let report = recorder.report().unwrap();
    assert_eq!(report.frames, 20);
    assert!(report.slowest[0].times["scripts"] >= 50.0);
    assert_eq!(report.times[0].name, "scripts");
    let count = |name| report.counts.iter().find(|c| c.name == name).unwrap();
    assert_eq!((count("shots").most, count("shots").last), (20, 20));
    assert_eq!(count("shots").average, 10.5);
    let pictures = count("pictures");
    assert_eq!((pictures.unit, pictures.last), (Unit::Bytes, 7));
    if cfg!(target_os = "linux") {
        assert!(count(MEMORY).last > 100_000);
    }
    let json = serde_json::to_value(&report).unwrap();
    assert!(json["times"][0]["average"].as_f64().unwrap() > 0.0);
    let few = recorder.report_last(3).unwrap();
    assert_eq!(few.frames, 3);
    assert!(few.times.iter().all(|time| time.name != "scripts"));
}

#[test]
fn nothing_is_measured_outside_of_frames() {
    let mut recorder = Recorder::default();
    let before = time("before");
    recorder.begin("game");
    let forgotten = time("forgotten");
    // As after an error in the middle of a frame.
    recorder.begin("game");
    drop((before, forgotten));
    recorder.end();
    drop(time("after"));
    measurements::add("after", 1);
    recorder.pause();
    assert_eq!(recorder.frames().len(), 1);
    let frame = &recorder.frames()[0];
    let names: Vec<_> = frame.times.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["game", WAITING]);
    assert!(frame.counts.iter().all(|count| count.name == MEMORY));
    recorder.begin("game");
    drop(recorder);
    assert!(!measurements::is_on());
}

#[test]
fn only_so_many_frames_are_kept() {
    let mut recorder = Recorder::default();
    assert!(recorder.report().is_none());
    for _ in 0..MAX_FRAMES + 10 {
        recorder.begin("game");
        recorder.end();
    }
    recorder.pause();
    assert_eq!(recorder.frames().len(), MAX_FRAMES);
}

#[test]
fn the_registering_module_is_known() {
    assert_eq!(module(), None);
    let inner = registering("a", || (registering("b", module), module()));
    assert_eq!((inner, module()), ((Some("b"), Some("a")), None));
}

/// What stays in the code while nobody looks.
#[test]
fn it_costs_next_to_nothing_while_it_is_off() {
    const TIMES: u32 = 100_000;
    let fastest = (0..5).map(|_| {
        let start = Instant::now();
        for _ in 0..TIMES {
            let _time = time(std::hint::black_box("off"));
            measurements::add("off", 1);
        }
        start.elapsed() / TIMES
    });
    let fastest = fastest.min().unwrap();
    // A frame has some hundred, and 1% of one is 167,000 ns with 60 in a second.
    assert!(fastest < Duration::from_nanos(300), "{fastest:?}");
}
