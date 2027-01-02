// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The mixer on a device that exists only here, and comes and goes.

use audio_api::*;
use audio_mixer::Player;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

const RETRY: Duration = Duration::from_millis(30);

/// What the player opened. It plays only when the test asks it to.
struct Device {
    feed: Arc<dyn Feed>,
    /// Whether the player still holds it.
    is_open: Arc<AtomicBool>,
}

impl Device {
    /// The loudest of the next 10 ms.
    fn loudest(&self) -> f32 {
        let mut out = [[0.0; 2]; 480];
        self.feed.fill(&mut out);
        out.as_flattened()
            .iter()
            .fold(0.0, |a: f32, b| a.max(b.abs()))
    }
}

struct Close(Arc<AtomicBool>);

impl Drop for Close {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Opens one device for each rate, in this order. Then, and where there is no
/// rate, it refuses.
fn devices(rates: Vec<Option<u32>>) -> (Speakers, Receiver<Device>) {
    let mut rates = rates.into_iter();
    let (sender, opened) = channel();
    let open = move |feed: Arc<dyn Feed>| {
        let rate = rates.next().flatten().ok_or("nothing is plugged in")?;
        feed.set_rate(rate)?;
        let is_open = Arc::new(AtomicBool::new(true));
        let close = Close(is_open.clone());
        sender.send(Device { feed, is_open })?;
        Ok(Box::new(close) as _)
    };
    (Speakers(Box::new(open)), opened)
}

/// As at the start of a game, which sets the volumes.
fn started(open: Speakers) -> Player {
    let mut player = Player::start(open, RETRY).unwrap();
    player.set_volume(Group::Effects, 1.0);
    player
}

fn next(opened: &Receiver<Device>) -> Device {
    opened.recv_timeout(Duration::from_secs(20)).unwrap()
}

fn wait_until(what: &str, is_so: impl Fn() -> bool) {
    let start = Instant::now();
    while !is_so() {
        assert!(start.elapsed() < Duration::from_secs(20), "never {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn play(player: &mut Player, samples: usize, repeat: bool) -> PlayingId {
    let data = SoundData {
        rate: 48_000,
        samples: &vec![16_000; samples],
    };
    let sound = player.create_sound(&data).unwrap();
    let play = Play {
        sound,
        place: None,
        volume: 1.0,
        group: Group::Effects,
        priority: 0,
        repeat,
        muffled: 0.0,
    };
    player.play(&play).unwrap()
}

#[test]
fn a_sound_plays_on_the_device_until_it_ends() {
    let (open, opened) = devices(vec![Some(48_000)]);
    let mut player = started(open);
    let device = next(&opened);
    assert_eq!(device.loudest(), 0.0);
    // 15 ms.
    let id = play(&mut player, 720, false);
    assert!(device.loudest() > 0.3);
    assert!(player.is_playing(id));
    assert!(device.loudest() > 0.3);
    assert!(!player.is_playing(id));
    assert_eq!(device.loudest(), 0.0);
}

#[test]
fn a_sound_with_a_place_echoes_on_the_device() {
    let (open, opened) = devices(vec![Some(48_000)]);
    let mut player = started(open);
    let device = next(&opened);
    player.set_echo(1.0);
    let sound = SoundData {
        rate: 48_000,
        samples: &[16_000; 480],
    };
    let play = Play {
        sound: player.create_sound(&sound).unwrap(),
        place: Some(Place {
            position: glam::Vec3::X,
            range: 10.0,
        }),
        volume: 1.0,
        group: Group::Effects,
        priority: 0,
        repeat: false,
        muffled: 0.0,
    };
    let id = player.play(&play).unwrap();
    (0..3).for_each(|_| _ = device.loudest());
    assert!(!player.is_playing(id));
    assert!((0..5).any(|_| device.loudest() > 0.01));
}

#[test]
fn a_device_that_disappears_is_replaced_and_sounds_go_on() {
    let (open, opened) = devices(vec![Some(48_000), None, None, Some(24_000)]);
    let mut player = started(open);
    let first = next(&opened);
    let long = play(&mut player, 100, true);
    assert!(first.loudest() > 0.3);
    first.feed.fail("unplugged");
    first.feed.fail("still unplugged");
    wait_until("closed", || !first.is_open.load(Ordering::SeqCst));

    // While there is no device, the game can do everything as before.
    let short = play(&mut player, 480, false);
    wait_until("over", || !player.is_playing(short));

    let second = next(&opened);
    assert!(player.is_playing(long));
    assert!(second.loudest() > 0.3);
    // This one plays half as many samples in a second.
    let id = play(&mut player, 900, false);
    second.loudest();
    assert!(!player.is_playing(id));
    std::thread::sleep(2 * RETRY);
    assert!(second.is_open.load(Ordering::SeqCst));
}

#[test]
fn without_a_device_sounds_pass_unheard() {
    let (open, opened) = devices(vec![]);
    let mut player = started(open);
    let start = Instant::now();
    let long = play(&mut player, 100, true);
    let id = play(&mut player, 9_600, false);
    wait_until("over", || !player.is_playing(id));
    // The clock may have started up to one pause before the sound.
    assert!(start.elapsed() > Duration::from_millis(150));
    assert!(player.is_playing(long));
    assert!(opened.try_recv().is_err());
}

/// Commands without a game contain a player too.
#[test]
fn a_player_that_nobody_uses_opens_no_device() {
    let (open, opened) = devices(vec![Some(48_000)]);
    let player = Player::start(open, RETRY).unwrap();
    std::thread::sleep(3 * RETRY);
    drop(player);
    assert!(opened.try_recv().is_err());
}

#[test]
fn the_device_is_closed_with_the_player() {
    for wait in [Duration::ZERO, 3 * RETRY] {
        let (open, opened) = devices(vec![Some(48_000)]);
        let player = started(open);
        let device = next(&opened);
        std::thread::sleep(wait);
        assert!(device.is_open.load(Ordering::SeqCst));
        drop(player);
        assert!(!device.is_open.load(Ordering::SeqCst));
        // It may only notice later.
        device.feed.fail("closed");
    }
}

#[test]
fn a_device_that_is_stuck_does_not_keep_the_game_open() {
    let (stuck, is_stuck) = channel();
    let (free, freed) = channel::<()>();
    let open = move |_| {
        stuck.send(())?;
        let _ = freed.recv();
        Err("too late".into())
    };
    let player = started(Speakers(Box::new(open)));
    is_stuck.recv_timeout(Duration::from_secs(20)).unwrap();
    let (closed, is_closed) = channel();
    std::thread::spawn(move || {
        drop(player);
        let _ = closed.send(());
    });
    let result = is_closed.recv_timeout(Duration::from_secs(20));
    drop(free);
    assert!(result.is_ok(), "it waits for the device");
}

/// Copying a long sound takes many times longer than a device can wait.
#[test]
fn the_device_plays_on_while_a_long_sound_is_copied() {
    let (open, opened) = devices(vec![Some(48_000)]);
    let mut player = started(open);
    let device = next(&opened);
    let (played, stop) = (AtomicU32::new(0), AtomicBool::new(false));
    let long = vec![0; SoundData::MAX_SAMPLES];
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !stop.load(Ordering::SeqCst) {
                device.feed.fill(&mut [[0.0; 2]; 48]);
                played.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_micros(200));
            }
        });
        // A busy computer may not get to it every time.
        let most = (0..20).map(|_| {
            let before = played.load(Ordering::SeqCst);
            let data = SoundData {
                rate: 48_000,
                samples: &long,
            };
            let sound = player.create_sound(&data).unwrap();
            let count = played.load(Ordering::SeqCst) - before;
            player.destroy_sound(sound);
            count
        });
        let was_heard = most.into_iter().any(|count| count >= 10);
        stop.store(true, Ordering::SeqCst);
        assert!(was_heard, "the device had to wait");
    });
}
