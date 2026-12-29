// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The default sound device, through ALSA on Linux, WASAPI on Windows and Core
//! Audio on macOS.

use crate::{Feed, Player};
use audio_api::Audio;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, I24, SampleFormat, SizedSample, StreamConfig};
use modules::{Module, Provides, RegisterError, Registry};
use std::any::Any;
use std::error::Error;
use std::time::Duration;

/// How long to wait before looking for a device again.
const RETRY: Duration = Duration::from_secs(2);

pub struct MixerModule;

impl Module for MixerModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "audio_mixer",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Only("audio")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let player = Player::start(Box::new(open), RETRY)?;
        registry.provide::<Box<dyn Audio>>(Box::new(player))
    }
}

fn open(feed: Feed) -> Result<Box<dyn Any>, Box<dyn Error>> {
    // ALSA would write to the console at every attempt.
    #[cfg(target_os = "linux")]
    let _kept_quiet = alsa::Output::local_error_handler()?;

    let device = cpal::default_host().default_output_device();
    let device = device.ok_or("there is no sound device")?;
    let config = device.default_output_config()?;
    feed.set_rate(config.sample_rate())?;
    let start = match config.sample_format() {
        SampleFormat::F32 => start::<f32>,
        SampleFormat::F64 => start::<f64>,
        SampleFormat::I32 => start::<i32>,
        SampleFormat::I24 => start::<I24>,
        SampleFormat::I16 => start::<i16>,
        SampleFormat::U8 => start::<u8>,
        other => return Err(format!("the sound device wants samples as {other}").into()),
    };
    let stream = start(&device, config.config(), feed)?;
    stream.play()?;
    Ok(Box::new(stream))
}

fn start<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: StreamConfig,
    feed: Feed,
) -> Result<cpal::Stream, cpal::Error> {
    let channels = usize::from(config.channels);
    let errors = feed.clone();
    device.build_output_stream(
        config,
        move |out: &mut [T], _| {
            let mut mixed = [[0.0; 2]; 256];
            for out in out.chunks_mut(mixed.len() * channels) {
                let mixed = &mut mixed[..out.len() / channels];
                feed.fill(mixed);
                for (out, sample) in out.chunks_mut(channels).zip(mixed) {
                    spread(*sample, out);
                }
            }
        },
        move |error| match error.kind() {
            // It goes on playing after these. They can come so often that they
            // would fill the log.
            ErrorKind::Xrun | ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied => {
                tracing::trace!(%error, "sound device");
            }
            _ => errors.fail(error),
        },
        None,
    )
}

/// Every device with several channels has left and right first.
fn spread<T: SizedSample + FromSample<f32>>([left, right]: [f32; 2], out: &mut [T]) {
    match out {
        [only] => *only = T::from_sample((left + right) / 2.0),
        [to_left, to_right, others @ ..] => {
            *to_left = T::from_sample(left);
            *to_right = T::from_sample(right);
            others.fill(T::EQUILIBRIUM);
        }
        [] => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_fit_every_number_of_channels() {
        let mut mono = [9.0];
        spread([0.5, -0.25], &mut mono);
        assert_eq!(mono, [0.125]);
        let mut stereo = [9_i16; 2];
        spread([0.5, -0.5], &mut stereo);
        assert_eq!(stereo, [16384, -16384]);
        // Silence is 128 in this format.
        let mut four = [9_u8; 4];
        spread([0.5, -0.5], &mut four);
        assert_eq!(four, [192, 64, 128, 128]);
    }
}
