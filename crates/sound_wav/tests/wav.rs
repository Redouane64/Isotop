// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use assets::{Asset, Assets, Embedded, Importers, Sound};
use sound_wav::{WavModule, import};

const RATE: u32 = 22_050;

fn chunk(name: &[u8; 4], content: &[u8]) -> Vec<u8> {
    let size = content.len() as u32;
    let mut chunk = [name, &size.to_le_bytes(), content].concat();
    chunk.resize(chunk.len().next_multiple_of(2), 0);
    chunk
}

fn format(kind: u16, channels: u16, rate: u32, bits: u16) -> Vec<u8> {
    let frame = channels * (bits / 8);
    let mut format = [kind.to_le_bytes(), channels.to_le_bytes()].concat();
    format.extend(rate.to_le_bytes());
    format.extend((rate * u32::from(frame)).to_le_bytes());
    format.extend([frame.to_le_bytes(), bits.to_le_bytes()].concat());
    format
}

fn wav(chunks: &[Vec<u8>]) -> Vec<u8> {
    let chunks = chunks.concat();
    let size = chunks.len() as u32 + 4;
    [b"RIFF", &size.to_le_bytes()[..], b"WAVE", &chunks].concat()
}

fn file(kind: u16, channels: u16, bits: u16, data: &[u8]) -> Vec<u8> {
    wav(&[
        chunk(b"fmt ", &format(kind, channels, RATE, bits)),
        chunk(b"data", data),
    ])
}

fn samples(file: &[u8]) -> Vec<i16> {
    let sound = import(file).unwrap();
    assert_eq!(sound.rate, RATE);
    sound.samples
}

#[test]
fn every_kind_of_number_is_read() {
    let bytes = [128, 0, 255, 192];
    assert_eq!(
        samples(&file(1, 1, 8, &bytes)),
        [0, -32768, 127 * 256, 16384]
    );
    let shorts = [0i16, -32768, 32767, 5].map(i16::to_le_bytes);
    let expected = [0, -32768, 32767, 5];
    assert_eq!(samples(&file(1, 1, 16, shorts.as_flattened())), expected);
    let wide = [[0, 0, 0], [0, 0, 0x80], [0xFF, 0xFF, 0x7F], [9, 5, 0]];
    assert_eq!(samples(&file(1, 1, 24, wide.as_flattened())), expected);
    let floats = [0.0f32, -1.0, 0.5, 7.0, f32::NAN, f32::NEG_INFINITY];
    let floats = floats.map(f32::to_le_bytes);
    assert_eq!(
        samples(&file(3, 1, 32, floats.as_flattened())),
        [0, -32768, 16384, 32767, 0, -32768]
    );
}

#[test]
fn two_channels_become_one() {
    let shorts = [100i16, 300, 32767, 32767, -5000, 5000].map(i16::to_le_bytes);
    let both = file(1, 2, 16, shorts.as_flattened());
    assert_eq!(samples(&both), [200, 32767, 0]);
}

#[test]
fn other_chunks_and_long_formats_are_understood() {
    let mut long = format(0xFFFE, 1, RATE, 16);
    long.extend([22, 0, 16, 0, 4, 0, 0, 0, 1, 0]);
    long.extend([0; 14]);
    let file = wav(&[
        chunk(b"LIST", b"odd"),
        chunk(b"fmt ", &long),
        chunk(b"cue ", &[]),
        chunk(b"data", &[7, 0]),
        chunk(b"LIST", b"after"),
    ]);
    assert_eq!(samples(&file), [7]);
}

#[test]
fn bad_files_are_refused_with_a_reason() {
    let good = file(1, 1, 16, &[1, 2, 3, 4]);
    for length in 0..good.len() {
        assert!(import(&good[..length]).is_err(), "{length}");
    }
    let data = chunk(b"data", &[0; 8]);
    let with = |rate| wav(&[chunk(b"fmt ", &format(1, 1, rate, 16)), data.clone()]);
    let cases = [
        (b"OggS and more than twelve".to_vec(), "is not a WAV file"),
        (file(1, 1, 16, &[]), "is empty"),
        (file(1, 1, 16, &[1]), "is empty"),
        (file(1, 0, 16, &[0; 8]), "0 channels"),
        (file(1, 6, 16, &[0; 24]), "6 channels"),
        (file(1, 1, 0, &[0; 8]), "0 bits"),
        (file(1, 1, 12, &[0; 8]), "12 bits"),
        (file(3, 1, 64, &[0; 8]), "64 bits"),
        (file(0x55, 1, 16, &[0; 8]), "kind 85"),
        (with(0), "0 samples per second"),
        (with(Sound::MAX_RATE + 1), "192001 samples per second"),
        (wav(std::slice::from_ref(&data)), "before their format"),
        (wav(&[]), "has no samples"),
        (wav(&[chunk(b"fmt ", &[1; 15])]), "damaged format"),
        (
            wav(&[chunk(b"fmt ", &format(0xFFFE, 1, RATE, 16))]),
            "damaged format",
        ),
        (
            file(1, 1, 8, &vec![128; Sound::MAX_SAMPLES + 1]),
            "seconds long",
        ),
    ];
    for (file, reason) in cases {
        let mistake = import(&file).unwrap_err();
        assert!(mistake.message.contains(reason), "{mistake}, not {reason}");
    }
}

#[test]
fn a_program_with_the_module_loads_sounds_by_name() {
    let mut registry = modules::assemble(&[&WavModule]).unwrap();
    let good: &'static [u8] = file(1, 1, 8, &[255; 3]).leak();
    let files = vec![("sounds/a.wav", good), ("sounds/bad.wav", &good[..40])];
    let source = Embedded(files.leak());
    let importers = registry.take::<Importers>().unwrap();
    let assets = Assets::new(vec![Box::new(source)], importers, None);
    let sound = assets.load::<Sound>("sounds/a.wav");
    assert_eq!((sound.problem(), sound.get().samples.len()), (None, 3));
    assert_eq!(
        Sound::decode(&sound.get().encode()),
        Ok((*sound.get()).clone())
    );
    let bad = assets.load::<Sound>("sounds/bad.wav");
    assert!(bad.problem().is_some());
    // It can be heard, begins and ends in silence, and is valid itself.
    let beeps = bad.get();
    assert!(beeps.samples.iter().any(|s| *s > 3000));
    assert_eq!((beeps.samples[0], beeps.samples.last()), (0, Some(&0)));
    assert_eq!(Sound::decode(&beeps.encode()), Ok((*beeps).clone()));
}
