// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What people and agents get to know about a sound or music without hearing it.

use crate::packs::mistake_in;
use assets::{Assets, Error, Sound};
use audio_api::MusicFormats;
use editor_api::SoundDetails;

/// As many values as a small picture of a sound has room for.
const PARTS: usize = 64;
/// The game reads no larger ones.
const MAX_MUSIC_BYTES: usize = 64 * 1024 * 1024;

pub fn sound_details(assets: &Assets, file: &str) -> Result<SoundDetails, project::Error> {
    let handle = assets.load::<Sound>(file);
    if let Some(problem) = handle.problem() {
        return Err(mistake_in(file, problem));
    }
    let Sound { rate, samples } = &*handle.get();
    Ok(SoundDetails {
        seconds: samples.len() as f32 / *rate as f32,
        rate: *rate,
        loudness: loudness(samples),
        problem: None,
    })
}

/// Reads only the beginning and the end. `seconds` is 0 if the file does not say its length.
pub fn music_details(
    assets: &Assets,
    formats: &MusicFormats,
    file: &str,
) -> Result<SoundDetails, project::Error> {
    let mistake = |error| mistake_in(file, error);
    let format = formats.0.iter().find(|format| {
        let name = file.strip_suffix(format.ending);
        name.is_some_and(|name| name.ends_with('.'))
    });
    let format = format.ok_or_else(|| {
        let message = "this program can't play such a file".to_owned();
        mistake(Error::from(message))
    })?;
    let bytes = assets.read(file, MAX_MUSIC_BYTES).map_err(mistake)?;
    let stream = (format.open)(bytes.into()).map_err(|error| mistake(error.into()))?;
    Ok(SoundDetails {
        seconds: stream.length().unwrap_or_default() as f32 / stream.rate() as f32,
        rate: stream.rate(),
        ..SoundDetails::default()
    })
}

/// The loudest moment of each part.
fn loudness(samples: &[i16]) -> Vec<f32> {
    let parts = PARTS.min(samples.len());
    let start = |part: usize| part * samples.len() / parts;
    let loudest = |part| {
        let samples = samples[start(part)..start(part + 1)].iter();
        let loudest = samples.map(|sample| sample.unsigned_abs()).max();
        f32::from(loudest.unwrap_or_default()) / 32768.0
    };
    (0..parts).map(loudest).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loudness_follows_the_sound_and_leaves_nothing_out() {
        let mut samples = vec![0; 6401];
        samples[0] = i16::MIN;
        samples[3200] = -16384;
        samples[6400] = 8192;
        let values = loudness(&samples);
        assert_eq!(values.len(), 64);
        let mut loud = values.iter().filter(|loud| **loud > 0.0);
        assert_eq!((values[0], values[63]), (1.0, 0.25));
        assert_eq!(loud.nth(1), Some(&0.5));
        assert_eq!(loudness(&[i16::MIN, 0]), [1.0, 0.0]);
        assert!(loudness(&[]).is_empty());
    }
}
