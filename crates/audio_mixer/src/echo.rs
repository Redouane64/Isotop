// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the walls around the listener send back.
//!
//! In each ear, four combs repeat what they hear, each after another time, and two
//! all-pass filters make many dense echoes of these few. While nothing is in the air,
//! all of this rests.

use crate::{STEPS_PER_SECOND, unit};
use std::f32::consts::{FRAC_1_SQRT_2, TAU};

/// Seconds until an echo has lost 60 dB, where there is almost none and in a huge hall.
const SHORTEST: f32 = 0.3;
const LONGEST: f32 = 2.5;

/// Of the loudest echo, compared to the sound itself.
const LOUDEST: f32 = 0.4;

/// Seconds. They have no common divisor, so that the repetitions don't ring as one tone.
const COMBS: [f32; 4] = [0.0297, 0.0371, 0.0411, 0.0437];
const ALL_PASSES: [f32; 2] = [0.005, 0.0017];
/// How much longer they are on the right, so that the echo sounds wide.
const RIGHT: f32 = 0.0006;

/// How much the all-pass filters repeat.
const SPREAD: f32 = 0.7;

/// Walls swallow tones above about this many a second sooner.
const DAMPED_HERTZ: f32 = 4000.0;

/// What is quieter becomes silence. So an echo does end, and never gets so small that
/// calculating becomes slow.
const SILENCE: f32 = 1e-7;

pub struct Echo {
    rate: u32,
    amount: f32,
    /// How much of the sounds gets into the combs.
    gain: Sliding,
    ears: [Ear; 2],
    /// How much of each new sample comes through the walls.
    damping: f32,
    /// What echoes, for one step.
    input: Vec<[f32; 2]>,
    /// For how many samples only silence went into the delays. After `longest`, they
    /// hold nothing else.
    silent: usize,
    longest: usize,
    is_resting: bool,
}

impl Echo {
    pub fn new(rate: u32, amount: f32) -> Self {
        let ears = [0.0, RIGHT].map(|longer| Ear::new(rate, longer));
        let longest = ears.iter().flat_map(|ear| &ear.combs);
        let longest = longest.map(|comb| comb.delay.samples.len()).max();
        let longest = longest.unwrap_or(0);
        Self {
            rate,
            amount: unit(amount),
            gain: Sliding::default(),
            ears,
            damping: 1.0 - (-TAU * DAMPED_HERTZ / rate as f32).exp(),
            input: vec![[0.0; 2]; (rate / STEPS_PER_SECOND) as usize],
            silent: longest,
            longest,
            is_resting: true,
        }
    }

    pub fn amount(&self) -> f32 {
        self.amount
    }

    /// Counts from the next step on.
    pub fn set(&mut self, amount: f32) {
        self.amount = unit(amount);
    }

    /// `is_fed` is whether anything plays that echoes.
    pub fn begin_step(&mut self, is_fed: bool) {
        let is_silent = self.silent >= self.longest;
        if self.amount == 0.0 && self.gain.target == 0.0 && is_silent {
            self.is_resting = true;
            return;
        }
        let length = self.input.len() as f32;
        let seconds = SHORTEST + (LONGEST - SHORTEST) * self.amount;
        // What is left after a second.
        let left = |seconds: f32| 10.0_f32.powf(-3.0 * seconds);
        for comb in self.ears.iter_mut().flat_map(|ear| &mut ear.combs) {
            let delay = comb.delay.samples.len() as f32 / self.rate as f32;
            comb.feedback.slide_to(left(delay / seconds), length);
        }
        // Long echoes add up to more. This makes `amount` alone decide how loud they are.
        let usual = left(COMBS[1] / seconds);
        let even = (1.0 - usual * usual).sqrt() / (COMBS.len() as f32).sqrt();
        let gain = self.amount * LOUDEST * even;
        self.gain.slide_to(gain, length);
        let is_heard = self.gain.now > 0.0 || self.gain.target > 0.0;
        self.is_resting = is_silent && !(is_fed && is_heard);
    }

    /// Where to add the next samples of what echoes. `None` while this rests.
    pub fn input(&mut self, count: usize) -> Option<&mut [[f32; 2]]> {
        if self.is_resting {
            return None;
        }
        let input = &mut self.input[..count];
        input.fill([0.0; 2]);
        Some(input)
    }

    /// Adds the input to `out`, together with its echo.
    pub fn add_to(&mut self, out: &mut [[f32; 2]]) {
        if self.is_resting {
            return;
        }
        for (out, [left, right]) in out.iter_mut().zip(&self.input) {
            // As loud as the sound was before it was shared between the ears.
            let sample = (left + right) * FRAC_1_SQRT_2 * self.gain.next();
            let mut is_silent = true;
            for (ear, (out, sound)) in self.ears.iter_mut().zip(out.iter_mut().zip([left, right])) {
                *out += sound + ear.next(sample, self.damping, &mut is_silent);
            }
            self.silent = if is_silent { self.silent + 1 } else { 0 };
        }
    }
}

/// Goes from one value to another within a step.
#[derive(Default)]
struct Sliding {
    now: f32,
    target: f32,
    slope: f32,
}

impl Sliding {
    fn slide_to(&mut self, target: f32, length: f32) {
        self.now = self.target;
        self.target = target;
        self.slope = (target - self.now) / length;
    }

    fn next(&mut self) -> f32 {
        let now = self.now;
        self.now += self.slope;
        now
    }
}

/// Gives back each sample after a while.
struct Delay {
    samples: Box<[f32]>,
    at: usize,
}

impl Delay {
    fn new(rate: u32, seconds: f32) -> Self {
        let length = (rate as f32 * seconds).round().max(1.0) as usize;
        Self {
            samples: vec![0.0; length].into(),
            at: 0,
        }
    }

    fn oldest(&self) -> f32 {
        self.samples[self.at]
    }

    /// Replaces the oldest.
    fn push(&mut self, sample: f32, is_silent: &mut bool) {
        let sample = audible(sample);
        *is_silent &= sample == 0.0;
        self.samples[self.at] = sample;
        self.at += 1;
        if self.at == self.samples.len() {
            self.at = 0;
        }
    }
}

struct Comb {
    delay: Delay,
    /// Always below 1, so it dies away.
    feedback: Sliding,
    /// What came through the walls last.
    damped: f32,
}

struct Ear {
    combs: [Comb; 4],
    all_passes: [Delay; 2],
}

impl Ear {
    fn new(rate: u32, longer: f32) -> Self {
        Self {
            combs: COMBS.map(|seconds| Comb {
                delay: Delay::new(rate, seconds + longer),
                feedback: Sliding::default(),
                damped: 0.0,
            }),
            all_passes: ALL_PASSES.map(|seconds| Delay::new(rate, seconds + longer)),
        }
    }

    fn next(&mut self, sample: f32, damping: f32, is_silent: &mut bool) -> f32 {
        let mut sum = 0.0;
        // Every other one is turned around, or the deepest tones would add up in all.
        for (comb, sign) in self.combs.iter_mut().zip([1.0, -1.0, 1.0, -1.0]) {
            let oldest = comb.delay.oldest();
            sum += oldest * sign;
            comb.damped = audible(comb.damped + (oldest - comb.damped) * damping);
            let again = comb.damped * comb.feedback.next();
            comb.delay.push(sample + again, is_silent);
        }
        for delay in &mut self.all_passes {
            let oldest = delay.oldest();
            let new = sum + oldest * SPREAD;
            delay.push(new, is_silent);
            sum = oldest - new * SPREAD;
        }
        sum
    }
}

fn audible(sample: f32) -> f32 {
    if sample.abs() < SILENCE { 0.0 } else { sample }
}
