// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What is still heard when the sounds themselves have ended.

use audio_api::*;
use audio_mixer::Mixer;
use glam::Vec3;

const RATE: u32 = 48_000;
const PLACE: Option<Place> = Some(Place {
    position: Vec3::X,
    range: 100.0,
});

/// Plays a sound, 5 ms long if it does not repeat.
fn begin(mixer: &mut Mixer, place: Option<Place>, group: Group, repeat: bool) -> PlayingId {
    let data = SoundData {
        rate: 48_000,
        samples: &[30_000; 240],
    };
    let play = Play {
        sound: mixer.create_sound(&data).unwrap(),
        place,
        volume: 1.0,
        group,
        priority: 0,
        repeat,
        muffled: 0.0,
    };
    mixer.play(&play).unwrap()
}

fn mix(mixer: &mut Mixer, count: usize) -> Vec<[f32; 2]> {
    let mut out = vec![[f32::NAN; 2]; count];
    mixer.mix(&mut out);
    out
}

fn loudest(out: &[[f32; 2]]) -> f32 {
    let all = out.as_flattened().iter();
    all.fold(0.0, |loudest, sample| loudest.max(sample.abs()))
}

/// Seconds after a click of 5 ms until nothing is louder than a thousandth of it.
fn seconds(mixer: &mut Mixer, rate: u32) -> f32 {
    begin(mixer, PLACE, Group::Effects, false);
    let out = mix(mixer, rate as usize * 4);
    let least = loudest(&out) / 1000.0;
    let heard = |ears: &[f32; 2]| loudest(&[*ears]) > least;
    let last = out.iter().rposition(heard).unwrap();
    last as f32 / rate as f32
}

fn steepest(out: &[[f32; 2]]) -> f32 {
    let steps = out.windows(2).map(|two| (two[0][0] - two[1][0]).abs());
    steps.fold(0.0, f32::max)
}

#[test]
fn a_larger_number_is_a_longer_and_louder_echo_at_any_rate() {
    for rate in [8_000, 44_100, RATE, 192_000] {
        let mut mixer = Mixer::new(rate).unwrap();
        assert!(seconds(&mut mixer, rate) < 0.01, "no echo until it is set");
        let mut last = (0.1, 0.0);
        for echo in [0.2, 0.5, 1.0] {
            mixer.set_echo(echo);
            let length = seconds(&mut mixer, rate);
            begin(&mut mixer, PLACE, Group::Effects, false);
            let out = mix(&mut mixer, rate as usize / 4);
            let loudness = loudest(&out[rate as usize / 50..]);
            assert!(length > 1.3 * last.0 && loudness > 1.3 * last.1, "{rate}");
            last = (length, loudness);
        }
        // It ends completely.
        mix(&mut mixer, 7 * rate as usize);
        assert_eq!(loudest(&mix(&mut mixer, 1000)), 0.0);
        assert!((1.0..3.0).contains(&last.0), "{rate}: {last:?}");
    }
}

#[test]
fn both_ears_hear_another_echo_and_the_sound_itself_as_before() {
    let heard = |echo| {
        let mut mixer = Mixer::new(RATE).unwrap();
        mixer.set_echo(echo);
        begin(&mut mixer, PLACE, Group::Effects, false);
        mix(&mut mixer, RATE as usize)
    };
    let (dry, wet) = (heard(0.0), heard(1.0));
    // Nothing comes back from a wall sooner.
    assert!(wet[..1000] == dry[..1000] && loudest(&dry) > 0.5);
    let wide = wet.iter().filter(|[left, right]| left != right);
    assert!(wide.count() > RATE as usize / 2);
}

#[test]
fn only_sounds_of_the_world_with_a_place_echo() {
    for (place, group) in [
        (None, Group::Effects),
        (PLACE, Group::Music),
        (PLACE, Group::Interface),
    ] {
        let mut mixer = Mixer::new(RATE).unwrap();
        mixer.set_echo(1.0);
        // Also while another sound does echo.
        for echoes in [false, true] {
            let heard = |mixer: &mut Mixer, is_played: bool| {
                if echoes {
                    begin(mixer, PLACE, Group::Effects, false);
                }
                if is_played {
                    begin(mixer, place, group, false);
                }
                mix(mixer, 10 * RATE as usize).split_off(1000)
            };
            let without = heard(&mut mixer, false);
            let with = heard(&mut mixer, true);
            assert_eq!(loudest(&without) > 0.0, echoes);
            let other = without.iter().zip(&with);
            let other = other.map(|(a, b)| [a[0] - b[0], a[1] - b[1]]);
            assert!(loudest(&other.collect::<Vec<_>>()) < 1e-5);
        }
    }
}

#[test]
fn the_size_of_a_request_changes_nothing() {
    let run = |sizes: &[usize]| {
        let mut mixer = Mixer::new(RATE).unwrap();
        mixer.set_echo(0.7);
        begin(&mut mixer, PLACE, Group::Effects, true);
        let mut out = mix(&mut mixer, 240);
        mixer.set_echo(0.3);
        for &size in sizes {
            out.extend(mix(&mut mixer, size));
        }
        out
    };
    let whole = run(&[6000]);
    assert!(whole == run(&[1, 0, 239, 1, 700, 59, 5000]));
    assert!(whole == run(&[1; 6000]));
}

#[test]
fn nothing_clicks_when_the_echo_changes_and_what_is_in_the_air_dies_away() {
    let mut mixer = Mixer::new(RATE).unwrap();
    let id = begin(&mut mixer, PLACE, Group::Effects, true);
    mix(&mut mixer, 700);
    let mut out = Vec::new();
    for echo in [1.0, 0.0, 0.5, 1.0, 0.1] {
        mixer.set_echo(echo);
        out.extend(mix(&mut mixer, 5000));
    }
    assert!(steepest(&out) < 0.01, "{}", steepest(&out));

    mixer.set_echo(1.0);
    mix(&mut mixer, RATE as usize);
    mixer.hold(id, true);
    mix(&mut mixer, 2 * 240);
    mixer.set_echo(0.0);
    let out = mix(&mut mixer, 2 * RATE as usize);
    assert!(steepest(&out) < 0.01, "{}", steepest(&out));
    let parts: Vec<_> = out.chunks(4800).map(loudest).collect();
    assert!(parts[0] > 0.01, "{parts:?}");
    assert!(parts.is_sorted_by(|a, b| a >= b), "{parts:?}");
    assert_eq!(parts[parts.len() - 1], 0.0);

    // And now it is as if there had never been an echo.
    mixer.hold(id, false);
    let mut other = Mixer::new(RATE).unwrap();
    begin(&mut other, PLACE, Group::Effects, true);
    mix(&mut mixer, 2400);
    mix(&mut other, 2400);
    assert!(mix(&mut mixer, 2400) == mix(&mut other, 2400));
}

#[test]
fn a_loud_sound_that_never_ends_stays_bounded() {
    let mut mixer = Mixer::new(RATE).unwrap();
    mixer.set_echo(1.0);
    for _ in 0..8 {
        begin(&mut mixer, PLACE, Group::Effects, true);
    }
    // The worst is a tone that fits into a delay of the echo.
    let wave: Vec<i16> = (0..1781)
        .map(|i| if i < 890 { i16::MAX } else { i16::MIN })
        .collect();
    let data = SoundData {
        rate: RATE,
        samples: &wave,
    };
    let sound = mixer.create_sound(&data).unwrap();
    let play = Play {
        sound,
        place: PLACE,
        volume: 1.0,
        group: Group::Effects,
        priority: 0,
        repeat: true,
        muffled: 0.0,
    };
    mixer.play(&play).unwrap();
    for _ in 0..20 {
        let out = mix(&mut mixer, RATE as usize);
        assert!(out.as_flattened().iter().all(|sample| sample.abs() <= 1.0));
    }
    // It has not built up, or it would take longer to die away.
    mixer.destroy_sound(sound);
    mixer.set_volume(Group::Effects, 0.0);
    mix(&mut mixer, 3 * RATE as usize);
    assert!(loudest(&mix(&mut mixer, 1000)) < 0.005);
}

#[test]
fn wrong_numbers_count_as_the_nearest() {
    let heard = |echo| {
        let mut mixer = Mixer::new(RATE).unwrap();
        mixer.set_echo(echo);
        begin(&mut mixer, PLACE, Group::Effects, false);
        mix(&mut mixer, RATE as usize / 5)
    };
    for (wrong, nearest) in [
        (f32::NAN, 0.0),
        (f32::NEG_INFINITY, 0.0),
        (-1.0, 0.0),
        (1.5, 1.0),
        (f32::INFINITY, 1.0),
    ] {
        assert!(heard(wrong) == heard(nearest), "{wrong}");
    }
    assert!(heard(0.0) != heard(1.0));
    let tiny = heard(f32::MIN_POSITIVE);
    assert!(tiny.as_flattened().iter().all(|sample| sample.is_finite()));
}

#[test]
fn another_device_keeps_the_echo() {
    let mut mixer = Mixer::new(RATE).unwrap();
    mixer.set_echo(1.0);
    // The first step is for the change.
    mix(&mut mixer, 240);
    let before = seconds(&mut mixer, RATE);
    for rate in [8_000, 192_000, 200, 768_000, RATE] {
        begin(&mut mixer, PLACE, Group::Effects, false);
        mix(&mut mixer, 10_000);
        mixer.set_rate(rate).unwrap();
        assert!(loudest(&mix(&mut mixer, rate as usize)) <= 1.0);
    }
    let after = seconds(&mut mixer, RATE);
    assert!((before - after).abs() < 0.01, "{before} {after}");
}
