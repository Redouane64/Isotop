// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::AnimationSet;

/// What someone began to do, as the server says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Act {
    /// As in [`AnimationSet::action`]. 0 if they stopped.
    pub action: u8,
    /// Differs from that of the one before, so that doing the same twice can be told
    /// from doing it once.
    pub number: u8,
}

/// An action at one moment, or none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Acting {
    pub action: u8,
    /// Since its start.
    pub seconds: f64,
    /// How much it covers what plays below it, from 0 to 1.
    pub share: f32,
}

/// What someone did lately. All times are in seconds, from any start.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Acts(Vec<(Act, f64)>);

/// More would be fades within fades, which nobody sees.
const REMEMBERED: usize = 4;

impl Acts {
    /// Someone began this. Hearing of the same again changes nothing.
    pub fn begin(&mut self, act: Act, time: f64) {
        let last = self.0.last().map(|(act, _)| *act).unwrap_or_default();
        if act != last {
            // Packets can say it a little early or late.
            let time = self.0.last().map_or(time, |(_, last)| time.max(*last));
            self.0.push((act, time));
            if self.0.len() > REMEMBERED {
                self.0.remove(0);
            }
        }
    }

    /// Gives the last one the number that the server chose for it.
    pub fn renumber(&mut self, number: u8) {
        if let Some((act, _)) = self.0.last_mut() {
            act.number = number;
        }
    }

    /// Nothing is done any more, because from now on the numbers mean other actions.
    /// What begins next still differs from what did before.
    pub fn forget(&mut self) {
        if let Some((Act { number, .. }, begun)) = self.last() {
            let stop = Act {
                action: 0,
                number: number.wrapping_add(1),
            };
            self.0 = vec![(stop, begun)];
        }
    }

    pub fn last(&self) -> Option<(Act, f64)> {
        self.0.last().copied()
    }

    /// What can be seen at a time, each covering those before it.
    pub fn at(&self, set: &AnimationSet, time: f64) -> Vec<Acting> {
        let mut shown: Vec<Acting> = Vec::new();
        let mut before = 0;
        for (act, begun) in &self.0 {
            // What ends fades out as it faded in.
            let fades = set.action(act.action).or_else(|| set.action(before));
            before = act.action;
            let (Some(action), true) = (fades, time >= *begun) else {
                continue;
            };
            let passed = time - begun;
            let share = match passed < action.fade {
                true => (passed / action.fade) as f32,
                false => 1.0,
            };
            if share >= 1.0 {
                shown.clear();
            }
            shown.push(Acting {
                action: act.action,
                seconds: passed,
                share: share * share * (3.0 - 2.0 * share),
            });
        }
        if shown.iter().all(|acting| acting.action == 0) {
            shown.clear();
        }
        shown
    }

    /// The sounds of what happened after `from` and until `to`.
    pub fn events<'a>(&self, set: &'a AnimationSet, from: f64, to: f64) -> Vec<&'a str> {
        let mut found = Vec::new();
        for (i, (act, begun)) in self.0.iter().enumerate() {
            let Some(action) = set.action(act.action) else {
                continue;
            };
            // What happens right at its start belongs to it.
            let start = from.max(begun - 1e-6);
            let end = self.0.get(i + 1).map_or(to, |(_, next)| next.min(to));
            if end <= start {
                continue;
            }
            let length = if action.repeats() {
                action.seconds
            } else {
                0.0
            };
            for event in action.events() {
                let count = crate::times(event.at, length, start - begun, end - begun).count();
                found.extend(std::iter::repeat_n(event.sound.as_str(), count));
            }
        }
        found
    }
}
