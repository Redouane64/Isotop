// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Players on roads and in tunnels that are drawn along a path.

use glam::{Vec2, Vec3};
use map_api::Map;
use physics_api::{Command, PlayerState};

const TICK: f32 = 1.0 / 60.0;
/// Bends to both sides, also up and down.
const PATHS: [&str; 3] = [
    "path a at 0 0 0 at 14 0 0 radius 6 at 14 16 2 radius 7 at 34 20 5 radius 5 at 40 4 1 at 60 4 0",
    "path a at 0 0 0 at 9 0 2 at 9 9 0 at 18 9 2 at 18 0 0 at 30 0 0",
    "path a closed at 0 0 0 at 20 0 3 at 20 15 0 at 0 15 3",
];
const ROAD: &str = "sweep a min -1.5 -0.3 max 1.5 0 texture x";
const TUNNEL: &str = "sweep a min -1.5 -0.3 max 1.5 0 texture x
sweep a min -1.8 -0.3 max -1.5 2.6 texture x
sweep a min 1.5 -0.3 max 1.8 2.6 texture x
sweep a min -1.8 2.6 max 1.8 2.9 texture x";

fn map(lines: &str) -> Map {
    let text = format!("isotope-map 1\nspawn at 0 0 0\n{lines}");
    map_text::parse(text.as_bytes()).unwrap_or_else(|error| panic!("{lines}: {error}"))
}

/// Runs along the path, and looks `aside` radians to the left of where it leads. Returns
/// the metres that the slowest quarter of a second got along it, after the start.
fn run(lines: &str, aside: f32) -> f32 {
    let map = map(lines);
    let path = &map.paths[0].path;
    let physics = (physics_classic::BACKEND.create)(&map);
    let start = path.at(1.0).place + Vec3::Z * 0.3;
    let mut player = PlayerState::at(start);
    let (mut before, mut slowest) = (1.0, f32::MAX);
    for tick in 1..3000 {
        let along = path.nearest(player.position);
        if along > path.length() - 1.5 {
            return slowest;
        }
        let ahead = path.at(along + 1.0).place - player.position;
        let command = Command {
            forward: 127,
            side: 0,
            yaw: ahead.y.atan2(ahead.x) + aside,
            pitch: 0.0,
            jump: false,
            duck: false,
            use_key: false,
        };
        physics.move_player(&mut player, &command, &[], TICK);
        let off = Vec2::distance(player.position.truncate(), path.at(along).place.truncate());
        // Few sides cut a bend short.
        assert!(off < 2.5, "{lines}, {aside}: left the road at {player:?}");
        let height = player.position.z - path.at(along).place.z;
        assert!(
            height.abs() < 1.2,
            "{lines}, {aside}: {height} at {player:?}"
        );
        if tick % 15 == 0 {
            if tick > 30 {
                slowest = slowest.min((along - before) as f32);
            }
            before = along;
        }
    }
    panic!("{lines}, {aside}: stuck at {player:?}");
}

#[test]
fn nobody_who_runs_along_a_road_sticks_or_falls() {
    let speed = run(
        "path a at 0 0 0 at 60 0 0\nsweep a min -1.5 -0.3 max 1.5 0 texture x",
        0.0,
    );
    for path in PATHS {
        for sides in ["", " sides 3"] {
            let slowest = run(&format!("{path}\n{ROAD}{sides}"), 0.0);
            assert!(slowest > speed * 0.8, "{path}{sides}: {slowest} of {speed}");
        }
    }
}

#[test]
fn nobody_who_runs_into_the_wall_of_a_tunnel_sticks() {
    let straight = format!("path a at 0 0 0 at 60 0 0\n{TUNNEL}");
    for aside in [0.0, 0.2, -0.2, 0.5, -0.5, 0.9, -0.9] {
        let speed = run(&straight, aside);
        for path in PATHS {
            let slowest = run(&format!("{path}\n{TUNNEL}"), aside);
            assert!(
                slowest > speed * 0.6,
                "{path}, {aside}: {slowest} of {speed}"
            );
        }
    }
}

#[test]
fn players_walk_over_rails() {
    let world = map("path a at -20 0 0 at 0 0 0 radius 9 at 0 20 0
        box min -40 -40 -1 max 40 40 0 texture x
        sweep a min -0.8 0 max -0.7 0.15 texture x
        sweep a min 0.7 0 max 0.8 0.15 texture x
        repeat a every 0.6 min -0.1 -1.1 0 max 0.1 1.1 0.05 texture x");
    let physics = (physics_classic::BACKEND.create)(&world);
    for start in 0..60 {
        let mut player = PlayerState::at(Vec3::new(-17.0 + 0.3 * start as f32, 14.0, 0.2));
        let command = Command {
            forward: 127,
            side: 0,
            yaw: -1.2,
            pitch: 0.0,
            jump: false,
            duck: false,
            use_key: false,
        };
        for _ in 0..240 {
            physics.move_player(&mut player, &command, &[], TICK);
        }
        assert!(player.position.y < -4.0, "{start}: {player:?}");
    }
}

struct Random(u32);

impl Random {
    fn between(&mut self, min: f32, max: f32) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        min + (max - min) * (self.0 >> 8) as f32 / (1 << 24) as f32
    }
}

#[test]
fn nobody_sticks_in_the_tunnels_of_random_paths() {
    let mut random = Random(5);
    let straight = format!("path a at 0 0 0 at 60 0 0\n{TUNNEL}");
    for _ in 0..60 {
        let (mut place, mut yaw) = (Vec3::ZERO, 0.0f32);
        let mut path = String::from("path a at 0 0 0");
        for _ in 0..5 {
            yaw += random.between(-1.6, 1.6);
            let length = random.between(9.0, 20.0);
            let rise = random.between(-3.0, 3.0);
            place += Vec3::new(yaw.cos() * length, yaw.sin() * length, rise);
            path += &format!(" at {} {} {}", place.x, place.y, place.z);
        }
        let aside = random.between(-0.8, 0.8);
        let sides = ["", " sides 2", " sides 5"][random.between(0.0, 3.0) as usize];
        let tunnel = TUNNEL.replace(" texture", &format!("{sides} texture"));
        let speed = run(&straight, aside);
        let slowest = run(&format!("{path}\n{tunnel}"), aside);
        assert!(
            slowest > speed * 0.4,
            "{path}{sides}, {aside}: {slowest} of {speed}"
        );
    }
}
