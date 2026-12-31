// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Plays animations, and lets one fade into the next.

use crate::{Pose, Skeleton};

/// Which animations play, and since when. It has no clock of its own: the same
/// calls with the same times always give the same poses, however often someone
/// looks. All times are in seconds, from any start.
///
/// An animation that starts slowly covers what played before, which goes on
/// below it. So a fade that is interrupted by another one doesn't jump.
#[derive(Clone, Debug, PartialEq)]
pub struct Playback {
    /// Each covers those before it. Never empty.
    layers: Vec<Layer>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Layer {
    clip: Clip,
    /// When it starts to fade in, and how long that takes.
    start: f64,
    fade: f64,
    /// The second of the animation at the time `since`.
    second: f64,
    since: f64,
    speed: f64,
}

/// An animation, and how to play it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clip {
    /// As in `Animation::name`.
    pub name: &'static str,
    /// Whether it starts again after its end, instead of standing still.
    pub repeats: bool,
}

/// An animation at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Playing {
    pub clip: Clip,
    /// Since its start. Can be less than 0 or more than the animation takes.
    pub seconds: f64,
    /// How much it covers what plays below it, from 0 to 1.
    pub share: f32,
}

impl Playback {
    /// Starts at a second of an animation, at normal speed and without a fade.
    pub fn new(clip: Clip, second: f64, time: f64) -> Self {
        let mut new = Self { layers: Vec::new() };
        new.play(clip, second, 0.0, time);
        new
    }

    /// Fades into another animation from `time` on, and plays it at normal speed.
    /// Times must not go back from one call to the next.
    pub fn play(&mut self, clip: Clip, second: f64, fade: f64, time: f64) {
        self.layers.drain(..self.first_visible(time));
        self.layers.push(Layer {
            clip,
            start: time,
            fade,
            second,
            since: time,
            speed: 1.0,
        });
    }

    /// How fast each animation goes from `time` on: 1 is normal, and less than 0
    /// is backwards. This includes those that something else covers more and more.
    pub fn set_speeds(&mut self, time: f64, speed: impl Fn(&Clip) -> f64) {
        for layer in &mut self.layers {
            layer.second = layer.second(time);
            layer.since = time;
            layer.speed = speed(&layer.clip);
        }
    }

    /// What started last.
    pub fn clip(&self) -> Clip {
        self.layers[self.layers.len() - 1].clip
    }

    /// What can be seen at a time, each covering those before it. The time must
    /// not be before the latest change.
    pub fn at(&self, time: f64) -> impl Iterator<Item = Playing> {
        let visible = self.layers[self.first_visible(time)..].iter();
        visible.map(move |layer| Playing {
            clip: layer.clip,
            seconds: layer.second(time),
            share: layer.share(time),
        })
    }

    /// The seconds of each animation at two times, and whether it is what can be seen
    /// best at a share of the way between them.
    pub fn ways(
        &self,
        from: f64,
        to: f64,
    ) -> impl Iterator<Item = (Clip, [f64; 2], impl Fn(f64) -> bool)> {
        self.layers.iter().enumerate().map(move |(i, layer)| {
            let seconds = [layer.second(from), layer.second(to)];
            let is_best = move |share: f64| self.best(from + (to - from) * share) == i;
            (layer.clip, seconds, is_best)
        })
    }

    /// The position in `layers` of what covers the others most.
    fn best(&self, time: f64) -> usize {
        let (mut best, mut most, mut left) = (0, 0.0, 1.0);
        for (i, layer) in self.layers.iter().enumerate().rev() {
            // The first one is there even before it starts.
            let share = if i == 0 { 1.0 } else { layer.share(time) };
            if share * left > most {
                (best, most) = (i, share * left);
            }
            left *= 1.0 - share;
        }
        best
    }

    /// The last one that covers everything before it.
    fn first_visible(&self, time: f64) -> usize {
        let covers = |layer: &Layer| layer.share(time) >= 1.0;
        self.layers.iter().rposition(covers).unwrap_or(0)
    }
}

impl Layer {
    fn second(&self, time: f64) -> f64 {
        self.second + (time - self.since) * self.speed
    }

    /// Starts and ends slowly.
    fn share(&self, time: f64) -> f32 {
        let passed = time - self.start;
        if passed >= self.fade {
            return 1.0;
        }
        let share = (passed / self.fade).max(0.0) as f32;
        share * share * (3.0 - 2.0 * share)
    }
}

impl Playing {
    /// The second to show of an animation that takes `length`.
    pub fn second(&self, length: f32) -> f32 {
        let length = f64::from(length);
        match self.clip.repeats && length > 0.0 {
            true => self.seconds.rem_euclid(length) as f32,
            false => self.seconds as f32,
        }
    }
}

impl Skeleton {
    /// The pose while several animations play, each covering those before it. One
    /// that this skeleton doesn't have shows it at rest. The lowest bone stays as
    /// far from the ground as in the animations.
    pub fn mixed_pose(&self, playing: &[Playing]) -> Pose {
        self.mixed_pose_of(playing, |name| name)
    }

    /// The same if the animations have other names here.
    pub fn mixed_pose_of<'a>(
        &self,
        playing: &[Playing],
        name_of: impl Fn(&'static str) -> &'a str,
    ) -> Pose {
        let mut poses = playing.iter().map(|playing| {
            let mut animations = self.animations.iter();
            let animation = animations.find(|a| a.name == name_of(playing.clip.name));
            let second = animation.map_or(0.0, |a| playing.second(a.seconds()));
            (self.pose(animation, second), playing.share)
        });
        let Some((mut pose, _)) = poses.next() else {
            return self.pose(None, 0.0);
        };
        let mut lowest = None;
        for (next, share) in poses {
            // Bent and straight legs are not as long in between as the hips are
            // high, so someone who ducks would sink into the ground.
            let from = lowest.unwrap_or_else(|| pose.lowest(self));
            let low = from + (next.lowest(self) - from) * share;
            pose.mix(&next, share);
            pose.lift(self, low - pose.lowest(self));
            lowest = Some(low);
        }
        pose
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn clip(name: &'static str) -> Clip {
        Clip {
            name,
            repeats: true,
        }
    }

    fn shown(playback: &Playback, time: f64) -> Vec<(&'static str, f64, f32)> {
        let playing = playback.at(time);
        playing.map(|p| (p.clip.name, p.seconds, p.share)).collect()
    }

    #[test]
    fn an_animation_fades_into_the_next_one() {
        let mut playback = Playback::new(clip("a"), 5.0, 10.0);
        assert_eq!(shown(&playback, 11.0), [("a", 6.0, 1.0)]);
        playback.play(clip("b"), 0.0, 2.0, 11.0);
        assert_eq!(playback.clip(), clip("b"));
        assert_eq!(shown(&playback, 11.0), [("a", 6.0, 1.0), ("b", 0.0, 0.0)]);
        assert_eq!(shown(&playback, 12.0), [("a", 7.0, 1.0), ("b", 1.0, 0.5)]);
        assert_eq!(shown(&playback, 13.0), [("b", 2.0, 1.0)]);
    }

    #[test]
    fn a_new_speed_goes_on_from_the_same_moment() {
        let mut playback = Playback::new(clip("a"), 0.0, 0.0);
        playback.play(clip("b"), 0.0, 8.0, 0.0);
        playback.set_speeds(2.0, |clip| if clip.name == "a" { -1.0 } else { 0.5 });
        let seconds = |time| playback.at(time).map(|p| p.seconds).collect();
        let (at_once, later): (Vec<_>, Vec<_>) = (seconds(2.0), seconds(4.0));
        assert_eq!((at_once, later), (vec![2.0, 2.0], vec![0.0, 3.0]));
    }

    #[test]
    fn an_interrupted_fade_goes_on_below_the_next_one() {
        let mut playback = Playback::new(clip("a"), 0.0, 0.0);
        playback.play(clip("b"), 0.0, 2.0, 0.0);
        let before = shown(&playback, 1.0);
        playback.play(clip("a"), 0.5, 2.0, 1.0);
        assert_eq!(shown(&playback, 1.0)[..2], before);
        assert_eq!(shown(&playback, 1.0)[2], ("a", 0.5, 0.0));
        let names = |time| shown(&playback, time).iter().map(|s| s.0).collect();
        let (middle, end): (Vec<_>, Vec<_>) = (names(2.5), names(3.0));
        assert_eq!((middle, end), (vec!["b", "a"], vec!["a"]));
        // What can't be seen any more takes no memory.
        for time in 4..100 {
            playback.play(clip("b"), 0.0, 2.0, time.into());
            assert!(playback.layers.len() <= 4);
        }
    }

    #[test]
    fn only_what_repeats_starts_again() {
        let mut playing = Playing {
            clip: clip("a"),
            seconds: -0.1,
            share: 1.0,
        };
        assert!((playing.second(0.9) - 0.8).abs() < 1e-6);
        assert_eq!(playing.second(0.0), -0.1);
        playing.clip.repeats = false;
        assert_eq!(playing.second(0.9), -0.1);
    }
}
