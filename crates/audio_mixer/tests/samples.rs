// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Looks at the samples that come out.

use audio_api::*;
use audio_mixer::{MAX_VOICES, Mixer};
use glam::Vec3;
use std::f32::consts::{PI, SQRT_2};

const RATE: u32 = 48_000;
/// Samples in a step of the mixer, after which every change is complete.
const STEP: usize = RATE as usize / 200;

fn mixer() -> Mixer {
    Mixer::new(RATE).unwrap()
}

fn create(mixer: &mut Mixer, rate: u32, samples: &[i16]) -> SoundId {
    mixer.create_sound(&SoundData { rate, samples }).unwrap()
}

/// The same level all the time, so that what comes out is the volume. One that
/// is as loud as `level` reaches each ear at `level / √2` from straight ahead.
fn steady(mixer: &mut Mixer, level: f32) -> Play {
    let sound = create(mixer, RATE, &[(level * 32768.0) as i16; 100]);
    Play {
        sound,
        place: None,
        volume: 1.0,
        group: Group::Effects,
        priority: 0,
        repeat: true,
        muffled: 0.0,
    }
}

fn at(position: Vec3) -> Option<Place> {
    let range = 100.0;
    Some(Place { position, range })
}

fn mix(mixer: &mut Mixer, count: usize) -> Vec<[f32; 2]> {
    let mut out = vec![[f32::NAN; 2]; count];
    mixer.mix(&mut out);
    out
}

/// What is heard once all changes are complete.
fn settled(mixer: &mut Mixer) -> [f32; 2] {
    mix(mixer, 3 * STEP)[3 * STEP - 1]
}

fn assert_near(a: f32, b: f32) {
    assert!((a - b).abs() < 1e-3, "{a} is not {b}");
}

#[test]
fn a_sound_is_louder_on_its_side_and_turning_around_swaps_it() {
    let mut mixer = mixer();
    let mut play = steady(&mut mixer, 0.5);
    // The listener looks along +X, so -Y is on the right.
    play.place = at(Vec3::new(0.0, -10.0, 0.0));
    let id = mixer.play(&play).unwrap();
    let [left, right] = settled(&mut mixer);
    assert!(right > 0.3 && left < 0.01, "{left} {right}");

    let mut listener = Listener {
        position: Vec3::ZERO,
        yaw: PI,
    };
    mixer.set_listener(listener);
    let turned = settled(&mut mixer);
    assert_near(turned[0], right);
    assert_near(turned[1], left);

    mixer.move_to(id, Vec3::new(0.0, 10.0, 0.0));
    assert_near(settled(&mut mixer)[1], right);

    // Straight ahead and behind are the same in both ears.
    for x in [-10.0, 10.0] {
        mixer.move_to(id, Vec3::X * x);
        let [left, right] = settled(&mut mixer);
        assert!(left > 0.2);
        assert_near(left, right);
    }

    // Listeners who walk past it hear it on the other side.
    mixer.move_to(id, Vec3::ZERO);
    listener.yaw = 0.0;
    for (y, louder) in [(10.0, 1), (-10.0, 0)] {
        listener.position.y = y;
        mixer.set_listener(listener);
        let ears = settled(&mut mixer);
        assert!(ears[louder] > ears[1 - louder] + 0.3, "{ears:?}");
    }
}

#[test]
fn farther_is_quieter_until_it_is_silent() {
    let mut mixer = mixer();
    let mut play = steady(&mut mixer, 0.5);
    play.place = at(Vec3::ZERO);
    let id = mixer.play(&play).unwrap();
    let mut last = f32::INFINITY;
    for distance in [0.0, 1.0, 10.0, 50.0, 99.0] {
        mixer.move_to(id, Vec3::Z * distance);
        let [left, _] = settled(&mut mixer);
        assert!(left < last && left > 0.0);
        last = left;
    }
    for distance in [100.0, 1000.0] {
        mixer.move_to(id, Vec3::Z * distance);
        assert_eq!(settled(&mut mixer), [0.0; 2]);
    }
}

#[test]
fn each_group_has_its_own_volume() {
    let mut mixer = mixer();
    let mut play = steady(&mut mixer, 0.2 * SQRT_2);
    mixer.play(&play).unwrap();
    play.group = Group::Music;
    mixer.play(&play).unwrap();
    for (group, volume, expected) in [
        (Group::Interface, 0.0, 0.4),
        (Group::Music, 0.5, 0.3),
        (Group::Effects, 0.0, 0.1),
        (Group::Music, 7.0, 0.2),
    ] {
        mixer.set_volume(group, volume);
        assert_near(settled(&mut mixer)[0], expected);
    }
}

#[test]
fn the_least_important_of_65_sounds_is_dropped() {
    // Each sound has another level, so that the sum tells which one is missing.
    let level = |i: usize| (64 + 4 * i) as f32 / 32768.0;
    let play_all = |change: &dyn Fn(usize, &mut Play)| {
        let mut mixer = mixer();
        let mut sum = 0.0;
        for i in 0..=MAX_VOICES {
            let mut play = steady(&mut mixer, level(i));
            play.priority = 5;
            change(i, &mut play);
            mixer.play(&play).unwrap();
            sum += level(i);
            // Half of them already play when the last one comes.
            if i == MAX_VOICES / 2 {
                settled(&mut mixer);
            }
        }
        let missing = sum - settled(&mut mixer)[0] * SQRT_2;
        (0..=MAX_VOICES)
            .min_by(|&a, &b| {
                let off = |i| (level(i) - missing).abs();
                off(a).total_cmp(&off(b))
            })
            .unwrap()
    };
    // The oldest, the lowest priority wherever it is, and the quietest.
    assert_eq!(play_all(&|_, _| ()), 0);
    for least in [10, 40, MAX_VOICES] {
        assert_eq!(play_all(&|i, p| p.priority -= u8::from(i == least)), least);
        let quieter = |i, p: &mut Play| p.volume = if i == least { 0.99 } else { 1.0 };
        assert_eq!(play_all(&quieter), least);
    }
}

#[test]
fn sounds_play_at_their_own_rate_and_end() {
    // A ramp shows the position in the sound.
    let ramp: Vec<_> = (0..100).map(|i| i * 100).collect();
    for (rate, length) in [(24_000, 200), (36_000, 134), (48_000, 100), (96_000, 50)] {
        let mut mixer = mixer();
        let mut play = steady(&mut mixer, 0.0);
        play.sound = create(&mut mixer, rate, &ramp);
        play.repeat = false;
        mixer.play(&play).unwrap();
        let out = mix(&mut mixer, 4 * STEP);
        for (i, [left, _]) in out.iter().enumerate().take(length - 2) {
            let expected = i as f32 * 100.0 * rate as f32 / RATE as f32;
            assert_near(left * SQRT_2 * 32768.0 / 10_000.0, expected / 10_000.0);
        }
        assert!(out[length..].iter().all(|ears| *ears == [0.0; 2]));

        play.repeat = true;
        mixer.play(&play).unwrap();
        // Every second it is at the same place again, having lost no fraction.
        let second = RATE as usize;
        let again = mix(&mut mixer, second + STEP);
        assert_ne!(again[second + 7][0], 0.0);
        assert!(again[second..] == again[..STEP]);
    }
}

#[test]
fn a_sound_that_starts_between_steps_is_heard_from_its_beginning() {
    let mut mixer = mixer();
    let mut play = steady(&mut mixer, 0.0);
    // Shorter than a step, so skipping its start could leave nothing.
    play.sound = create(&mut mixer, RATE, &[1000, 2000, 3000]);
    play.repeat = false;
    mix(&mut mixer, 100);
    mixer.play(&play).unwrap();
    let out = mix(&mut mixer, STEP);
    let start = STEP - 100;
    assert!(out[..start].iter().all(|ears| *ears == [0.0; 2]));
    for (i, expected) in [1000.0, 2000.0, 3000.0, 0.0].into_iter().enumerate() {
        assert_near(out[start + i][0] * SQRT_2 * 32.768, expected / 1000.0);
    }
}

#[test]
fn nothing_clicks_when_sounds_stop_move_or_are_dropped() {
    let mut mixer = mixer();
    let mut play = steady(&mut mixer, 0.5 * SQRT_2);
    let mut out = Vec::new();
    let mut next = |mixer: &mut Mixer| {
        // Not a whole number of steps, so changes come in the middle of one.
        out.extend(mix(mixer, 700));
        out.last().unwrap()[0]
    };

    let id = mixer.play(&play).unwrap();
    assert_near(next(&mut mixer), 0.5);
    mixer.stop(id);
    assert_eq!(next(&mut mixer), 0.0);

    // Dropped by more important ones that are silent.
    mixer.play(&play).unwrap();
    assert_near(next(&mut mixer), 0.5);
    let silent = Play {
        volume: 0.0,
        priority: 1,
        ..play
    };
    let silent: Vec<_> = (0..MAX_VOICES)
        .map(|_| mixer.play(&silent).unwrap())
        .collect();
    assert_eq!(next(&mut mixer), 0.0);
    silent.into_iter().for_each(|id| mixer.stop(id));

    play.place = at(Vec3::ZERO);
    let id = mixer.play(&play).unwrap();
    assert_near(next(&mut mixer), 0.5);
    mixer.move_to(id, Vec3::Z * 50.0);
    assert_near(next(&mut mixer), 0.125);
    mixer.set_volume(Group::Effects, 0.0);
    assert_eq!(next(&mut mixer), 0.0);
    mixer.set_volume(Group::Effects, 1.0);
    assert_near(next(&mut mixer), 0.125);
    for (volume, expected) in [(0.2, 0.025), (f32::NAN, 0.0), (7.0, 0.125)] {
        mixer.change_volume(id, volume);
        assert_near(next(&mut mixer), expected);
    }
    mixer.change_range(id, 200.0);
    assert_near(next(&mut mixer), 0.28125);
    mixer.destroy_sound(play.sound);
    assert_eq!(next(&mut mixer), 0.0);

    // The sound itself starts loud, so only what gets quieter is checked.
    let steepest = out.windows(2).map(|w| w[0][0] - w[1][0]).reduce(f32::max);
    assert!(steepest.unwrap() < 0.01, "{steepest:?}");
}

#[test]
fn a_sound_goes_on_where_it_is_when_its_volume_changes() {
    let run = |is_changed: bool| {
        let mut mixer = mixer();
        let mut play = steady(&mut mixer, 0.0);
        let ramp: Vec<_> = (0..1000).map(|i| i * 10).collect();
        play.sound = create(&mut mixer, RATE, &ramp);
        let id = mixer.play(&play).unwrap();
        mix(&mut mixer, 700);
        if is_changed {
            mixer.change_volume(id, 0.5);
        }
        // Past the end of the step in which it slides.
        mix(&mut mixer, 2 * STEP);
        mix(&mut mixer, 2000)
    };
    for (whole, half) in run(false).into_iter().zip(run(true)) {
        assert!((whole[0] / 2.0 - half[0]).abs() < 1e-6);
    }
}

#[test]
fn ids_of_sounds_that_are_gone_do_nothing() {
    let mut mixer = mixer();
    let play = steady(&mut mixer, 0.5);
    let old = mixer.play(&play).unwrap();
    mixer.stop(old);
    mixer.play(&play).unwrap();
    mixer.stop(old);
    mixer.move_to(old, Vec3::Z * 1000.0);
    mixer.change_volume(old, 0.0);
    assert!(settled(&mut mixer)[0] > 0.3);

    mixer.destroy_sound(play.sound);
    mixer.destroy_sound(play.sound);
    let unknown = Err(AudioError::UnknownSound(play.sound));
    assert_eq!(mixer.play(&play), unknown);
    assert_ne!(steady(&mut mixer, 0.5).sound, play.sound);
}

#[test]
fn the_size_of_a_request_changes_nothing() {
    let run = |sizes: &[usize]| {
        let mut mixer = mixer();
        let mut play = steady(&mut mixer, 0.5);
        play.sound = create(&mut mixer, 44_100, &[5, 30_000, -20_000, 7, 900]);
        play.place = at(Vec3::Y);
        mixer.play(&play).unwrap();
        let mut out = mix(&mut mixer, STEP);
        mixer.set_volume(Group::Effects, 0.3);
        for &size in sizes {
            out.extend(mix(&mut mixer, size));
        }
        out
    };
    let whole = run(&[2000]);
    assert!(whole == run(&[1, 0, 239, 1, 700, 59, 1000]));
    assert!(whole == run(&[1; 2000]));
}

#[test]
fn hostile_values_give_neither_nan_nor_overflow() {
    let wrong = [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::MAX,
        f32::MIN,
        -1.0,
        0.0,
        f32::MIN_POSITIVE,
        1.0,
        1e30,
    ];
    let mut mixer = mixer();
    let mut sounds = Vec::new();
    for rate in [1, RATE, SoundData::MAX_RATE] {
        for samples in [&[i16::MIN][..], &[i16::MAX, i16::MIN, i16::MIN]] {
            sounds.push(create(&mut mixer, rate, samples));
        }
    }
    let mut play = steady(&mut mixer, 1.0);
    let mut loudest = 0.0_f32;
    let mut check = |mixer: &mut Mixer| {
        for sample in mix(mixer, 2 * STEP).as_flattened() {
            assert!(sample.abs() <= 1.0, "{sample}");
            loudest = loudest.max(sample.abs());
        }
    };
    for a in wrong {
        for b in wrong {
            let mut last = None;
            for (i, &sound) in sounds.iter().enumerate() {
                play = Play {
                    sound,
                    place: Some(Place {
                        position: Vec3::new(a, b, 0.0),
                        range: b,
                    }),
                    volume: a,
                    group: Group::Music,
                    repeat: i % 2 == 0,
                    ..play
                };
                mixer.play(&play).unwrap();
                play.place = None;
                last = Some(mixer.play(&play).unwrap());
            }
            check(&mut mixer);
            mixer.move_to(last.unwrap(), Vec3::splat(a));
            mixer.set_volume(Group::Music, b);
            mixer.set_listener(Listener {
                position: Vec3::splat(b),
                yaw: a,
            });
            check(&mut mixer);
        }
    }
    // Devices with 384 kHz exist.
    for rate in [200, 384_000] {
        let mut mixer = Mixer::new(rate).unwrap();
        let play = steady(&mut mixer, 0.5);
        mixer.play(&play).unwrap();
        check(&mut mixer);
    }
    // Many loud sounds together did reach the limit.
    assert!(loudest > 0.95, "{loudest}");

    for rate in [0, 199, u32::MAX] {
        assert!(Mixer::new(rate).is_err());
    }
}

#[test]
fn a_sound_goes_on_at_another_rate() {
    let mut mixer = mixer();
    // 100 ms, of which half remains.
    let sound = create(&mut mixer, RATE, &[1000; 4800]);
    let mut play = steady(&mut mixer, 0.5);
    (play.sound, play.repeat) = (sound, false);
    let id = mixer.play(&play).unwrap();
    mix(&mut mixer, 2400);
    mixer.set_rate(RATE / 2).unwrap();
    mix(&mut mixer, 1190);
    assert!(mixer.is_playing(id));
    mix(&mut mixer, 20);
    assert!(!mixer.is_playing(id));
    assert!(mixer.set_rate(0).is_err());
}

#[test]
fn a_sound_that_was_stopped_or_dropped_plays_no_more() {
    let mut mixer = mixer();
    let play = steady(&mut mixer, 0.1);
    let first = mixer.play(&play).unwrap();
    let second = mixer.play(&play).unwrap();
    mix(&mut mixer, STEP);
    mixer.stop(first);
    assert!(!mixer.is_playing(first) && mixer.is_playing(second));
    for _ in 0..MAX_VOICES {
        mixer.play(&play).unwrap();
    }
    assert!(!mixer.is_playing(second));
}

#[test]
fn a_wall_takes_the_high_tones_away() {
    let mut heard = |samples: &[i16], muffled| {
        let mut mixer = mixer();
        let sound = create(&mut mixer, RATE, samples);
        let play = steady(&mut mixer, 0.0);
        let id = mixer.play(&Play { sound, ..play }).unwrap();
        mixer.muffle(id, muffled);
        let out = mix(&mut mixer, 10 * STEP);
        let last = out[5 * STEP..].iter().map(|[left, _]| left.abs());
        last.fold(0.0, f32::max)
    };
    let wave = |hertz: f32| -> Vec<i16> {
        let count = (RATE as f32 / hertz) as usize;
        let sample = |i: usize| (i as f32 / count as f32 * 2.0 * PI).sin() * 16_000.0;
        (0..count).map(|i| sample(i) as i16).collect()
    };
    let [low, high] = [wave(100.0), wave(4000.0)];
    let share = |samples: &[i16], heard: &mut dyn FnMut(&[i16], f32) -> f32, muffled| {
        heard(samples, muffled) / heard(samples, 0.0)
    };
    assert!((0.5..0.65).contains(&share(&low, &mut heard, 1.0)));
    assert!(share(&high, &mut heard, 1.0) < 0.12);
    let half = share(&high, &mut heard, 0.5);
    assert!((0.12..0.8).contains(&half), "{half}");
    // Nobody can be wrong enough to break something.
    assert_eq!(share(&low, &mut heard, f32::NAN), 1.0);
}

/// Counts up on the left and down on the right, in parts of odd lengths.
struct Counting {
    rate: u32,
    at: i16,
    end: i16,
}

impl Stream for Counting {
    fn rate(&self) -> u32 {
        self.rate
    }
    fn read(&mut self, out: &mut Vec<[i16; 2]>) {
        for _ in 0..77.min(self.end - self.at) {
            out.push([self.at, -self.at]);
            self.at += 1;
        }
    }
    fn rewind(&mut self) {
        self.at = 0;
    }
}

fn counting(end: i16) -> Box<Counting> {
    let (rate, at) = (RATE, 0);
    Box::new(Counting { rate, at, end })
}

#[test]
fn a_stream_repeats_without_a_seam_and_ends_without_repeating() {
    for repeat in [false, true] {
        let mut mixer = mixer();
        let id = mixer
            .play_stream(counting(1000), Group::Music, repeat)
            .unwrap();
        assert_eq!(
            mix(&mut mixer, STEP),
            [[0.0; 2]; STEP],
            "nobody read it yet"
        );
        mixer.read_streams();
        let out = mix(&mut mixer, 2500);
        let expected = |i: usize| match repeat || i < 1000 {
            true => (i % 1000) as f32 / 32768.0,
            false => 0.0,
        };
        for (i, [left, right]) in out.iter().enumerate() {
            assert!((left - expected(i)).abs() < 1e-6, "{i}: {left}");
            assert!((right + expected(i)).abs() < 1e-6, "{i}: {right}");
        }
        assert_eq!(mixer.is_playing(id), repeat);
        mixer.stop(id);
        mix(&mut mixer, 2 * STEP);
        assert!(!mixer.is_playing(id));
        assert_eq!(mix(&mut mixer, STEP), [[0.0; 2]; STEP]);
    }
}

#[test]
fn what_is_held_goes_on_where_it_was_and_nothing_else_waits() {
    let mut mixer = mixer();
    let id = mixer
        .play_stream(counting(30_000), Group::Music, false)
        .unwrap();
    mixer.read_streams();
    let last = settled(&mut mixer)[0];
    mixer.hold(id, true);
    mix(&mut mixer, STEP);
    for _ in 0..100 {
        assert_eq!(settled(&mut mixer), [0.0; 2]);
        mixer.read_streams();
    }
    assert!(mixer.is_playing(id));
    let play = steady(&mut mixer, 0.5);
    let other = mixer.play(&play).unwrap();
    assert!(settled(&mut mixer)[0] > 0.3);
    mixer.stop(other);
    settled(&mut mixer);
    mixer.hold(id, false);
    // One step to become silent, and three to get here.
    let steps = (settled(&mut mixer)[0] - last) * 32768.0 / STEP as f32;
    assert!((3.0..=5.0).contains(&steps), "{steps}");

    // One that is held at once is not heard at all.
    let mut mixer = self::mixer();
    let play = steady(&mut mixer, 0.5);
    let id = mixer.play(&play).unwrap();
    mixer.hold(id, true);
    assert_eq!(mix(&mut mixer, 4 * STEP), vec![[0.0; 2]; 4 * STEP]);
}

#[test]
fn a_stream_that_is_read_late_goes_on_where_it_was() {
    let mut mixer = mixer();
    let mut stream = counting(30_000);
    // Half as fast as the device.
    stream.rate = RATE / 2;
    mixer.play_stream(stream, Group::Music, false).unwrap();
    mixer.read_streams();
    let before = mix(&mut mixer, 2 * RATE as usize);
    let last = before.iter().rev().find(|out| out[0] != 0.0).unwrap()[0];
    mixer.read_streams();
    let next = mix(&mut mixer, STEP)[0][0];
    assert!((next - last).abs() < 2.0 / 32768.0, "{last} {next}");
    assert_near(last, 24_000.0 / 32768.0);
}

#[test]
fn many_sounds_never_drop_the_music() {
    let mut mixer = mixer();
    let music = mixer
        .play_stream(counting(1000), Group::Music, true)
        .unwrap();
    let play = Play {
        priority: u8::MAX - 1,
        ..steady(&mut mixer, 0.01)
    };
    let sounds: Vec<_> = (0..MAX_VOICES)
        .map(|_| mixer.play(&play).unwrap())
        .collect();
    assert!(mixer.is_playing(music) && !mixer.is_playing(sounds[0]));
    assert!(sounds[1..].iter().all(|id| mixer.is_playing(*id)));
}
