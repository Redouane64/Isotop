// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{Frame, Recorder, Unit};
use schemars::JsonSchema;
use serde::Serialize;
use std::collections::BTreeMap;
use std::time::Duration;

/// How many of the slowest frames a report has.
const SLOW_FRAMES: usize = 10;

/// What a [`Recorder`] has measured, for files and coding agents. Times are milliseconds.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Report {
    /// How many frames were measured.
    pub frames: usize,
    /// How long all of them took together, in seconds.
    pub seconds: f64,
    /// How long a whole frame took, with the time in which the program waited.
    pub frame: Spread,
    /// How long each module needed in a frame, most on average first. What a module lets
    /// another one do counts for that one. `waiting` is the time until the next frame, or
    /// until the screen took the picture.
    pub times: Vec<TimeReport>,
    /// What else modules reported, by name.
    pub counts: Vec<CountReport>,
    /// The slowest frames, the slowest first.
    pub slowest: Vec<SlowFrame>,
}

/// In milliseconds.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
pub struct Spread {
    /// Of all frames.
    pub average: f64,
    /// Only one frame in a hundred took longer.
    pub percentile_99: f64,
    /// The frame that took the longest.
    pub slowest: f64,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct TimeReport {
    /// The module.
    pub name: &'static str,
    #[serde(flatten)]
    pub time: Spread,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct CountReport {
    /// What was counted.
    pub name: &'static str,
    /// Whether it is a number of things or of bytes.
    pub unit: Unit,
    /// Of the frames that counted it.
    pub average: f64,
    /// The highest in one frame.
    pub most: u64,
    /// In the last frame that counted it.
    pub last: u64,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SlowFrame {
    /// When it began, in seconds after the first frame.
    pub at: f64,
    /// How long all of it took, in milliseconds.
    pub took: f64,
    /// How long each module needed in it.
    pub times: BTreeMap<&'static str, f64>,
}

fn milliseconds(time: Duration) -> f64 {
    // Billionths of a second are as exact as it gets.
    (time.as_secs_f64() * 1e6).round() / 1e3
}

/// `times` has one for each of at least one frame.
fn spread(mut times: Vec<Duration>) -> Spread {
    times.sort();
    let sum: Duration = times.iter().sum();
    let last = times.len() - 1;
    Spread {
        average: milliseconds(sum / times.len() as u32),
        percentile_99: milliseconds(times[last - last / 100]),
        slowest: milliseconds(times[last]),
    }
}

/// Every name once, in the order in which they came up first.
fn names<'a>(all: impl Iterator<Item = &'a &'static str>) -> Vec<&'static str> {
    let mut names = Vec::new();
    for name in all {
        if !names.contains(name) {
            names.push(*name);
        }
    }
    names
}

impl Recorder {
    /// `None` until a frame has ended.
    pub fn report(&self) -> Option<Report> {
        self.report_last(usize::MAX)
    }

    /// Only of so many frames before now.
    pub fn report_last(&self, count: usize) -> Option<Report> {
        let start = self.frames().len().saturating_sub(count);
        let frames: Vec<&Frame> = self.frames().range(start..).collect();
        if frames.is_empty() {
            return None;
        }
        let of = |frame: &Frame, name| {
            let found = frame.times.iter().find(|(known, _)| *known == name);
            found.map_or(Duration::ZERO, |(_, time)| *time)
        };
        let all = frames.iter().flat_map(|frame| &frame.times);
        let mut times: Vec<_> = names(all.map(|(name, _)| name))
            .into_iter()
            .map(|name| TimeReport {
                name,
                time: spread(frames.iter().map(|frame| of(frame, name)).collect()),
            })
            .collect();
        times.sort_by(|a, b| b.time.average.total_cmp(&a.time.average));

        let all = || frames.iter().flat_map(|frame| &frame.counts);
        let mut names = names(all().map(|count| &count.name));
        names.sort_unstable();
        let counts = names.into_iter().filter_map(|name| {
            let same = || all().filter(|count| count.name == name);
            let last = same().next_back()?;
            let sum: f64 = same().map(|count| count.value as f64).sum();
            let average = sum / same().count() as f64;
            Some(CountReport {
                name,
                unit: last.unit,
                average: (average * 100.0).round() / 100.0,
                most: same().map(|count| count.value).max()?,
                last: last.value,
            })
        });

        let mut slowest = frames.clone();
        slowest.sort_by_key(|frame| std::cmp::Reverse(frame.took));
        slowest.truncate(SLOW_FRAMES);
        let slowest = slowest.into_iter().map(|frame| SlowFrame {
            at: frame.at.as_secs_f64(),
            took: milliseconds(frame.took),
            times: (frame.times.iter())
                .map(|&(name, time)| (name, milliseconds(time)))
                .collect(),
        });
        Some(Report {
            frames: frames.len(),
            seconds: frames
                .iter()
                .map(|frame| frame.took)
                .sum::<Duration>()
                .as_secs_f64(),
            frame: spread(frames.iter().map(|frame| frame.took).collect()),
            times,
            counts: counts.collect(),
            slowest: slowest.collect(),
        })
    }
}
