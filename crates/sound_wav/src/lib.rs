// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes sounds from WAV files.
//!
//! The format is small enough to read here. That way nothing is copied before
//! its size is checked, and a mistake says what to do about it.

use assets::{Importer, Importers, Mistake, Sound};
use modules::{Module, Provides, RegisterError, Registry};

pub struct WavModule;

impl Module for WavModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "sound_wav",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Choice("importer")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let importer = Importer::new("wav", 1, &["wav"], import);
        Ok(registry.slot::<Importers>().add(importer)?)
    }
}

const WHOLE_NUMBERS: u16 = 1;
const FLOATS: u16 = 3;
/// The real kind comes later in the same chunk.
const EXTENSIBLE: u16 = 0xFFFE;

struct Format {
    kind: u16,
    channels: u16,
    rate: u32,
    bits: u16,
}

/// Reads whole numbers of 8, 16 and 24 bits and floats of 32 bits, with one or
/// two channels. Two become one.
pub fn import(file: &[u8]) -> Result<Sound, Mistake> {
    let chunks = match file.split_first_chunk() {
        Some(([b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'A', b'V', b'E'], chunks)) => chunks,
        _ => return Err("is not a WAV file".into()),
    };
    let (format, data) = find(chunks)?;
    let channels = usize::from(format.channels);
    if !(1..=2).contains(&channels) {
        return Err(Mistake::with_fix(
            format!("has {channels} channels, but must have one or two"),
            "save it with one channel",
        ));
    }
    let read: fn(&[u8]) -> i32 = match (format.kind, format.bits) {
        (WHOLE_NUMBERS, 8) => |b| (i32::from(b[0]) - 128) << 8,
        (WHOLE_NUMBERS, 16) => |b| i16::from_le_bytes([b[0], b[1]]).into(),
        (WHOLE_NUMBERS, 24) => |b| i16::from_le_bytes([b[1], b[2]]).into(),
        // Too loud ones become the loudest, and "not a number" becomes silence.
        (FLOATS, 32) => |b| {
            let sample = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            i32::from((sample * 32768.0) as i16)
        },
        (kind, bits) => {
            return Err(Mistake::with_fix(
                format!("holds samples of kind {kind} with {bits} bits, which can't be read"),
                "save it as PCM with 16 bits",
            ));
        }
    };
    let size = usize::from(format.bits / 8);
    // What is left at the end is less than one sample for each channel.
    let moments = data.chunks_exact(size * channels);
    Sound::check(format.rate, moments.len())?;
    let mix = |moment: &[u8]| {
        let sum: i32 = moment.chunks_exact(size).map(read).sum();
        (sum / channels as i32) as i16
    };
    Ok(Sound {
        rate: format.rate,
        samples: moments.map(mix).collect(),
    })
}

/// The format and the samples, among parts that say other things.
fn find(mut chunks: &[u8]) -> Result<(Format, &[u8]), Mistake> {
    let mut format = None;
    while let Some(([a, b, c, d, size @ ..], rest)) = chunks.split_first_chunk::<8>() {
        let size = u32::from_le_bytes(*size) as usize;
        let cut = || Mistake::with_fix("ends too early", "save it again");
        let (chunk, rest) = rest.split_at_checked(size).ok_or_else(cut)?;
        match &[*a, *b, *c, *d] {
            b"fmt " => format = Some(read_format(chunk)?),
            b"data" => return Ok((format.ok_or("has samples before their format")?, chunk)),
            _ => {}
        }
        // Each starts at an even place.
        chunks = rest.get(size % 2..).unwrap_or_default();
    }
    Err("has no samples".into())
}

fn read_format(chunk: &[u8]) -> Result<Format, Mistake> {
    let (numbers, more) = chunk
        .split_first_chunk::<16>()
        .ok_or("has a damaged format")?;
    let short = |at: usize| u16::from_le_bytes([numbers[at], numbers[at + 1]]);
    let kind = match short(0) {
        EXTENSIBLE => match more.get(8..10) {
            Some(kind) => u16::from_le_bytes([kind[0], kind[1]]),
            None => return Err("has a damaged format".into()),
        },
        kind => kind,
    };
    Ok(Format {
        kind,
        channels: short(2),
        rate: u32::from(short(4)) | u32::from(short(6)) << 16,
        bits: short(14),
    })
}
