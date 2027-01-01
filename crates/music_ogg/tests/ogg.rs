// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use audio_api::{MusicFormats, Stream};
use music_ogg::{Music, OggModule};

/// A tone of 440 Hz with one channel, for 0.2 seconds.
const BEEP: &[u8] = include_bytes!("beep.ogg");
const THEME: &[u8] = include_bytes!("../../../test-files/music/theme.ogg");

fn all(music: &mut dyn Stream) -> Vec<[i16; 2]> {
    let mut out = Vec::new();
    loop {
        let before = out.len();
        music.read(&mut out);
        if out.len() == before {
            return out;
        }
    }
}

#[test]
fn music_is_read_in_parts_and_again() {
    let mut registry = modules::assemble(&[&OggModule]).unwrap();
    let formats: MusicFormats = registry.take().unwrap();
    assert_eq!(formats.0[0].ending, "ogg");
    let mut beep = (formats.0[0].open)(BEEP.into()).unwrap();
    assert_eq!(beep.rate(), 8000);
    let samples = all(beep.as_mut());
    assert!((1500..=1700).contains(&samples.len()), "{}", samples.len());
    assert!(samples.iter().all(|[left, right]| left == right));
    // Twice for each wave.
    let turns = samples
        .windows(2)
        .filter(|s| (s[0][0] < 0) != (s[1][0] < 0));
    assert!((160..=190).contains(&turns.count()));
    beep.rewind();
    assert_eq!(all(beep.as_mut()), samples);
}

#[test]
fn both_channels_and_the_whole_length_arrive() {
    let mut theme = Music::open(THEME.into()).unwrap();
    let samples = all(&mut theme);
    assert_eq!((theme.rate(), samples.len()), (32_000, 24 * 32_000));
    assert_eq!(theme.length(), Some(24 * 32_000));
    assert!(
        samples
            .iter()
            .any(|[left, right]| left.abs_diff(*right) > 1000)
    );
}

#[test]
fn broken_files_are_refused_or_end_early() {
    for broken in [&b""[..], b"RIFF", &BEEP[..100]] {
        assert!(Music::open(broken.into()).is_err());
    }
    let mut cut = Music::open(THEME[..THEME.len() / 2].into()).unwrap();
    let said = cut.length().unwrap();
    let length = all(&mut cut).len();
    assert!(said.abs_diff(length as u64) < 32_000, "{said} {length}");
    assert!((8 * 32_000..20 * 32_000).contains(&length), "{length}");
}
