// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{Asset, Mistake};

/// A short recording with one channel, because sounds in the world come from one
/// place.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    /// Samples per second.
    pub rate: u32,
    pub samples: Vec<i16>,
}

impl Sound {
    pub const MAX_RATE: u32 = 192_000;
    /// 87 seconds at 48,000 samples per second, in 8 MiB of memory.
    pub const MAX_SAMPLES: usize = 1 << 22;

    /// Importers call this before they make room for the samples.
    pub fn check(rate: u32, samples: usize) -> Result<(), Mistake> {
        if !(1..=Self::MAX_RATE).contains(&rate) {
            return Err(Mistake::with_fix(
                format!(
                    "has {rate} samples per second, but must have from 1 to {}",
                    Self::MAX_RATE
                ),
                "save it with 48000",
            ));
        }
        if samples == 0 {
            return Err("is empty".into());
        }
        if samples > Self::MAX_SAMPLES {
            return Err(Mistake::with_fix(
                format!(
                    "is {} seconds long, but at this rate {} are allowed",
                    samples / rate as usize,
                    Self::MAX_SAMPLES / rate as usize
                ),
                "cut it, or save it with fewer samples per second",
            ));
        }
        Ok(())
    }

    /// Nothing to hear.
    pub fn silence() -> Self {
        Self {
            rate: 48_000,
            samples: vec![0],
        }
    }
}

impl Asset for Sound {
    const KIND: &'static str = "sound";
    const FORMAT: u32 = 1;
    /// The longest sound with two channels of 32 bits.
    const MAX_FILE_BYTES: usize = 32 * 1024 * 1024;

    fn encode(&self) -> Vec<u8> {
        let samples = self.samples.iter().flat_map(|s| s.to_le_bytes());
        self.rate.to_le_bytes().into_iter().chain(samples).collect()
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let (rate, rest) = bytes.split_first_chunk().ok_or("has no rate")?;
        let rate = u32::from_le_bytes(*rate);
        let (samples, []) = rest.as_chunks() else {
            return Err("ends within a sample".into());
        };
        Self::check(rate, samples.len()).map_err(|mistake| mistake.message)?;
        Ok(Self {
            rate,
            samples: samples.iter().map(|s| i16::from_le_bytes(*s)).collect(),
        })
    }

    /// Two short beeps.
    fn placeholder() -> Self {
        const RATE: u32 = 8000;
        const BEEP: usize = 800;
        let sample = |i: usize| {
            // A triangle, 500 times a second.
            let wave = 4 - (i as i32 % 16 - 8).abs();
            let edge = (i % BEEP).min(BEEP - 1 - i % BEEP).min(80) as i32;
            let on = i32::from(i / BEEP != 1);
            (wave * edge * on * 20) as i16
        };
        Self {
            rate: RATE,
            samples: (0..3 * BEEP).map(sample).collect(),
        }
    }
}
