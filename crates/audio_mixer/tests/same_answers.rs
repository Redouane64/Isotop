// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A test with the silent audio system must find the same mistakes as a player
//! with the mixer would.

use audio_api::*;
use audio_mixer::Mixer;
use audio_silent::SilentModule;

#[test]
fn the_mixer_and_the_silent_one_refuse_the_same() {
    let mut registry = modules::assemble(&[&SilentModule]).unwrap();
    let silent: Box<dyn Audio> = registry.take().unwrap();
    for mut audio in [silent, Box::new(Mixer::new(48_000).unwrap())] {
        let data = |rate, samples| SoundData { rate, samples };
        for wrong in [data(0, &[0]), data(u32::MAX, &[0]), data(48_000, &[])] {
            assert!(audio.create_sound(&wrong).is_err());
        }

        let sound = audio.create_sound(&data(48_000, &[0])).unwrap();
        let play = Play {
            sound,
            place: None,
            volume: 1.0,
            group: Group::Effects,
            priority: 0,
            repeat: false,
        };
        assert_ne!(audio.play(&play).unwrap(), audio.play(&play).unwrap());
        let repeating = Play {
            repeat: true,
            ..play
        };
        let [stopped, left] = [(); 2].map(|()| audio.play(&repeating).unwrap());
        audio.stop(stopped);
        assert!(!audio.is_playing(stopped) && audio.is_playing(left));
        assert!(!audio.is_playing(PlayingId(u64::MAX)));
        audio.destroy_sound(sound);
        audio.destroy_sound(sound);
        assert!(!audio.is_playing(left));
        assert_eq!(audio.play(&play), Err(AudioError::UnknownSound(sound)));
        let new = audio.create_sound(&data(48_000, &[0])).unwrap();
        assert_ne!(new, sound);
    }
}
