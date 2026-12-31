// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes one controller of all that there are.

use crate::{Change, Report};
use platform_api::{ControllerButton, ControllerStick, Event};
use std::collections::{HashMap, HashSet};

/// Sticks that nobody touches rarely come back to the exact middle.
const DEAD_ZONE: f32 = 0.2;
/// Worn ones don't get to the edge any more.
const EDGE: f32 = 0.95;

/// Left and right of the left stick, up and down, and the same of the right one.
type Sticks = [f32; 4];

#[derive(Default)]
struct Controller {
    held: HashSet<ControllerButton>,
    sticks: Sticks,
}

#[derive(Default)]
pub struct Together {
    controllers: HashMap<usize, Controller>,
    /// What the program knows.
    sticks: Sticks,
}

impl Together {
    pub fn take(&mut self, reports: impl Iterator<Item = Report>, has_focus: bool) -> Vec<Event> {
        let mut events = Vec::new();
        for Report { controller, change } in reports {
            match change {
                Change::Button(button, pressed) => {
                    let held = &mut self.controllers.entry(controller).or_default().held;
                    let changed = match pressed {
                        true => held.insert(button),
                        false => held.remove(&button),
                    };
                    if changed {
                        self.tell(button, pressed, &mut events);
                    }
                }
                Change::Axis(axis, value) => {
                    let controller = self.controllers.entry(controller).or_default();
                    controller.sticks[axis as usize] = value;
                }
                Change::Removed => {
                    let removed = self.controllers.remove(&controller).unwrap_or_default();
                    for button in removed.held {
                        self.tell(button, false, &mut events);
                    }
                }
            }
        }
        if !has_focus {
            // The program forgot them with the focus. Buttons wait for the next press, but
            // nothing tells again where a stick is that stays there.
            self.sticks = Sticks::default();
            return Vec::new();
        }
        let sticks = [ControllerStick::Left, ControllerStick::Right];
        for (i, stick) in sticks.into_iter().enumerate() {
            let [x, y] = self.furthest(2 * i);
            let known = &mut self.sticks[2 * i..][..2];
            if *known != [x, y] {
                known.copy_from_slice(&[x, y]);
                events.push(Event::ControllerStick { stick, x, y });
            }
        }
        events
    }

    /// Unless the same button is held on another one.
    fn tell(&self, button: ControllerButton, pressed: bool, events: &mut Vec<Event>) {
        let holding = self.controllers.values();
        let holding = holding.filter(|c| c.held.contains(&button)).count();
        if holding == usize::from(pressed) {
            events.push(Event::Controller { button, pressed });
        }
    }

    /// The stick that is pushed the most, by the place of its first axis.
    fn furthest(&self, at: usize) -> [f32; 2] {
        let sticks = self.controllers.values();
        let sticks = sticks.map(|c| [c.sticks[at], c.sticks[at + 1]]);
        let [x, y] = sticks
            .max_by(|a, b| length(*a).total_cmp(&length(*b)))
            .unwrap_or_default();
        let length = length([x, y]);
        if length <= DEAD_ZONE {
            return [0.0; 2];
        }
        let wanted = ((length - DEAD_ZONE) / (EDGE - DEAD_ZONE)).min(1.0);
        [x / length * wanted, y / length * wanted]
    }
}

fn length([x, y]: [f32; 2]) -> f32 {
    x.hypot(y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Axis;
    use ControllerButton::{East, South};

    fn button(controller: usize, button: ControllerButton, pressed: bool) -> Report {
        let change = Change::Button(button, pressed);
        Report { controller, change }
    }

    fn axis(controller: usize, axis: Axis, value: f32) -> Report {
        let change = Change::Axis(axis, value);
        Report { controller, change }
    }

    fn removed(controller: usize) -> Report {
        let change = Change::Removed;
        Report { controller, change }
    }

    fn told(button: ControllerButton, pressed: bool) -> Event {
        Event::Controller { button, pressed }
    }

    fn stick(events: &[Event]) -> [f32; 2] {
        match events {
            [Event::ControllerStick { x, y, .. }] => [*x, *y],
            _ => panic!("{events:?}"),
        }
    }

    #[test]
    fn several_controllers_act_as_one() {
        let mut all = Together::default();
        let mut take = |reports: &[Report]| all.take(reports.iter().copied(), true);
        let short = [button(1, South, true), button(1, South, false)];
        assert_eq!(take(&short), [told(South, true), told(South, false)]);
        assert_eq!(take(&[button(1, South, true)]), [told(South, true)]);
        // Some systems say it twice.
        assert_eq!(take(&[button(1, South, true)]), []);
        assert_eq!(take(&[button(2, South, true)]), []);
        assert_eq!(take(&[button(1, South, false)]), []);
        assert_eq!(take(&[button(2, South, false)]), [told(South, false)]);
        assert_eq!(take(&[button(2, South, false)]), []);

        assert_eq!(stick(&take(&[axis(1, Axis::LeftX, -1.0)])), [-1.0, 0.0]);
        assert_eq!(take(&[axis(2, Axis::LeftX, 0.5)]), []);
        assert_eq!(
            stick(&take(&[axis(2, Axis::LeftX, 1.0), removed(1)])),
            [1.0, 0.0]
        );
    }

    #[test]
    fn a_controller_that_is_removed_lets_go_of_everything() {
        let mut all = Together::default();
        let mut take = |reports: &[Report]| all.take(reports.iter().copied(), true);
        take(&[button(1, East, true), axis(1, Axis::RightY, 1.0)]);
        let events = take(&[removed(1)]);
        assert_eq!(events[0], told(East, false));
        assert_eq!(stick(&events[1..]), [0.0; 2]);
        assert_eq!(take(&[removed(1), removed(7)]), []);
    }

    #[test]
    fn a_stick_near_the_middle_does_nothing_and_never_goes_too_far() {
        let mut all = Together::default();
        let mut take = |x, y| {
            let reports = [axis(1, Axis::LeftX, x), axis(1, Axis::LeftY, y)];
            all.take(reports.into_iter(), true)
        };
        assert_eq!(take(0.1, -0.15), []);
        // It starts slowly behind the dead zone.
        let [x, y] = stick(&take(0.0, 0.21));
        assert!(x == 0.0 && y > 0.0 && y < 0.02, "{x} {y}");
        let [x, y] = stick(&take(1.0, -1.0));
        assert!((x + y).abs() < 1e-6 && (length([x, y]) - 1.0).abs() < 1e-6);
        assert_eq!(stick(&take(0.05, 0.05)), [0.0; 2]);
    }

    #[test]
    fn nothing_happens_without_the_focus() {
        let mut all = Together::default();
        let mut take = |reports: &[Report], has_focus| all.take(reports.iter().copied(), has_focus);
        take(&[axis(1, Axis::LeftX, 1.0)], true);
        assert_eq!(take(&[button(1, South, true)], false), []);
        // What was pressed for another window stays with it, but a stick that is still held
        // goes on.
        assert_eq!(stick(&take(&[], true)), [1.0, 0.0]);
        take(&[axis(1, Axis::LeftX, 0.0)], false);
        assert_eq!(take(&[], true), []);
        take(&[button(1, South, false)], true);
        assert_eq!(take(&[button(1, South, true)], true), [told(South, true)]);
    }
}
