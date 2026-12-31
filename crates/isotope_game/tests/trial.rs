// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Trying out a map, as the editor does it.

use game_client::Client;
use game_start::{Options, Place, start};
use glam::{Vec3, vec3};
use modules::Module;
use platform_api::{Event, Key, Platform, WindowOptions};
use platform_test::Scripted;
use std::time::Duration;

/// Plays 30 frames of the engine's own room, unless Escape ends that before. The key is
/// pressed in these frames.
fn play(options: Options, escape: &[u32]) -> Client {
    let press = |pressed| Event::Key {
        key: Key::Escape,
        pressed,
    };
    let events = escape.iter();
    let events = events.flat_map(|&at| [(at, press(true)), (at + 1, press(false))]);
    let platform = Scripted {
        frame_time: Duration::from_millis(16),
        frames: 30,
        events: events.collect(),
        scale: 1.0,
    };
    let modules: [&dyn Module; 6] = [
        &render_soft::SoftModule,
        &platform,
        &net_memory::MemoryModule,
        &physics_classic::ClassicModule,
        &map_text::TextModule,
        &audio_silent::SilentModule,
    ];
    let mut registry = modules::assemble(&modules).unwrap();
    let mut client = start(&mut registry, options, |_| {}).unwrap();
    let platform: Box<dyn Platform> = registry.take().unwrap();
    let window = WindowOptions {
        title: String::new(),
        width: 160,
        height: 90,
        icon: None,
    };
    platform.run(window, &mut client).unwrap();
    client
}

fn position(client: &Client) -> Vec3 {
    client.session().unwrap().player().unwrap().position
}

#[test]
fn a_player_starts_where_the_camera_was_if_there_is_room() {
    let spawn = position(&play(Options::default(), &[]));
    let from = |eye| {
        let place = Some(Place {
            eye,
            yaw: 1.0,
            pitch: 0.5,
        });
        let client = play(
            Options {
                place,
                ..Options::default()
            },
            &[],
        );
        let camera = client.placement().unwrap();
        (position(&client), camera.yaw, camera.pitch)
    };
    let near = spawn + vec3(1.0, 0.0, 0.0);
    // At the height of standing eyes, and of eyes closer to the floor.
    for height in [1.7, 0.5] {
        let (feet, yaw, pitch) = from(near + Vec3::Z * height);
        assert!(feet.distance(near) < 0.1, "{height}: {feet}");
        assert!((yaw - 1.0).abs() < 0.01 && pitch == 0.5, "{yaw} {pitch}");
    }
    // In the floor, outside, and nowhere at all.
    for eye in [
        near - Vec3::Z * 0.1,
        vec3(500.0, 0.0, 5.0),
        Vec3::splat(f32::MAX),
        Vec3::splat(f32::NAN),
    ] {
        let (feet, yaw, pitch) = from(eye);
        assert!(feet.distance(spawn) < 0.01, "{eye}: {feet}");
        assert!(yaw != 1.0 && pitch == 0.0, "{eye}");
    }
}

#[test]
fn escape_ends_a_trial_once_the_mouse_is_free() {
    // A player who has left has no connection, and so a program that goes on fails.
    let trial = |escape: &[u32]| {
        let options = Options {
            is_trial: true,
            ..Options::default()
        };
        play(options, escape).session().unwrap().last_command()
    };
    let whole = trial(&[]);
    assert_eq!(trial(&[10]), whole);
    assert!(trial(&[10, 20]) < whole);

    let game = |escape: &[u32]| {
        play(Options::default(), escape)
            .session()
            .unwrap()
            .last_command()
    };
    assert_eq!(game(&[10, 20]), game(&[]));
}
