// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Recordings, and what they are converted to.

use crate::{Shape, Target};
use assets::{Asset, Sound};
use audio_api::Stream;
use std::time::Duration;

const MIB: usize = 1 << 20;

/// `bits` for each of `channels`, after a chunk that says something else.
fn wav(kind: u16, channels: u16, bits: u16) -> Vec<u8> {
    let short = u16::to_le_bytes;
    let frame = channels * bits / 8;
    let mut format = [short(kind), short(channels)].concat();
    format.extend(8000u32.to_le_bytes());
    format.extend((8000 * u32::from(frame)).to_le_bytes());
    format.extend([short(frame), short(bits)].concat());
    if kind == 0xFFFE {
        format.extend([22, 0, bits as u8, 0, 4, 0, 0, 0, 1, 0]);
        format.extend([0; 14]);
    }
    let data: Vec<u8> = (0..frame * 6).map(|i| (i * 37) as u8).collect();
    let mut file = b"RIFF\0\0\0\0WAVE".to_vec();
    for (name, content) in [
        (b"LIST", &b"note"[..]),
        (b"fmt ", &format),
        (b"data", &data),
    ] {
        file.extend(name);
        file.extend((content.len() as u32).to_le_bytes());
        file.extend(content);
        file.resize(file.len().next_multiple_of(2), 0);
    }
    file
}

pub const WAV: Target = Target {
    name: "wav",
    readers: &["sound_wav::import"],
    shape: Shape::Packet,
    seeds: || {
        let kinds = [
            (1, 1, 8),
            (1, 2, 16),
            (1, 1, 24),
            (3, 2, 32),
            (0xFFFE, 1, 16),
        ];
        let seeds = kinds.map(|(kind, channels, bits)| wav(kind, channels, bits));
        seeds.into()
    },
    max_len: 4096,
    max_memory: MIB,
    max_time: Duration::from_secs(3),
    run: |input| {
        let Ok(sound) = sound_wav::import(input) else {
            return false;
        };
        assert!(sound.samples.len() <= input.len());
        assert_eq!(Sound::decode(&sound.encode()), Ok(sound));
        true
    },
};

/// What a sound's engine file holds, without the header.
pub const SOUND: Target = Target {
    name: "sound",
    readers: &["assets::sound::Sound::decode"],
    shape: Shape::Packet,
    seeds: || vec![Sound::placeholder().encode(), Sound::silence().encode()],
    max_len: 8192,
    max_memory: MIB,
    max_time: Duration::from_secs(3),
    run: |input| {
        let Ok(sound) = Sound::decode(input) else {
            return false;
        };
        assert!(Sound::check(sound.rate, sound.samples.len()).is_ok());
        assert_eq!(sound.encode(), input);
        true
    },
};

/// Makes the checksums of a file fit again, or damaged ones would not get far.
fn with_checksums(file: &[u8]) -> Vec<u8> {
    let mut file = file.to_vec();
    let mut at = 0;
    while let Some(page) = file.get_mut(at..).filter(|page| page.len() >= 27) {
        if !page.starts_with(b"OggS") {
            at += 1;
            continue;
        }
        let parts = usize::from(page[26]);
        let content: usize = page
            .iter()
            .skip(27)
            .take(parts)
            .map(|n| usize::from(*n))
            .sum();
        let length = page.len().min(27 + parts + content);
        page[22..26].fill(0);
        let sum = page[..length].iter().fold(0u32, |sum, byte| {
            (0..8).fold(sum ^ u32::from(*byte) << 24, |sum, _| {
                (sum << 1) ^ if sum >> 31 == 1 { 0x04C1_1DB7 } else { 0 }
            })
        });
        page[22..26].copy_from_slice(&sum.to_le_bytes());
        at += length;
    }
    file
}

pub const MUSIC: Target = Target {
    name: "music",
    readers: &["music_ogg::Music::open", "music_ogg::codebooks::are_small"],
    shape: Shape::Packet,
    seeds: || vec![include_bytes!("../../../music_ogg/tests/beep.ogg").to_vec()],
    max_len: 8192,
    max_memory: 8 * MIB,
    max_time: Duration::from_secs(3),
    run: |input| {
        let Ok(mut music) = music_ogg::Music::open(with_checksums(input).into()) else {
            return false;
        };
        let _ = music.length();
        let mut samples = Vec::new();
        for _ in 0..64 {
            music.read(&mut samples);
        }
        music.rewind();
        music.read(&mut samples);
        true
    },
};
