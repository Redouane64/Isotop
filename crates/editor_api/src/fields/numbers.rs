// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! By how much numbers change, and how far they can go.

use world::{Meaning, Property};

const USUAL_STEP: f64 = 0.1;
/// Whole numbers from here on change by 1.
const LARGE: f64 = 10.0;
/// Steps leave what a number has beyond these digits.
const DIGITS: f64 = 1e6;

pub fn is_color(property: &Property) -> bool {
    property.allows.meaning == Some(Meaning::Color)
}

pub fn limits(property: &Property) -> [Option<f64>; 2] {
    let allows = &property.allows;
    let ends = is_color(property).then_some([0.0, 255.0]);
    [
        allows.min.or(ends.map(|ends| ends[0])),
        allows.max.or(ends.map(|ends| ends[1])),
    ]
}

/// Moves a number to the nearest one that the property allows.
pub fn within(property: &Property, number: f64) -> f64 {
    let [min, max] = limits(property);
    // Unlike `clamp`, this copes with limits in the wrong order.
    let number = max.map_or(number, |max| number.min(max));
    min.map_or(number, |min| number.max(min))
}

/// How much one step changes `text`, which is one or three numbers.
pub fn step(property: &Property, text: &str) -> f64 {
    if let Some(step) = property.allows.step.filter(|step| *step > 0.0) {
        return step;
    }
    if is_color(property) || property.allows.meaning == Some(Meaning::Facing) {
        return 1.0;
    }
    let default = property.default.written();
    let words = default.split_whitespace().chain(text.split_whitespace());
    let mut numbers = words.filter_map(|word| word.parse::<f64>().ok());
    let is_whole = numbers.clone().all(|number| number.fract() == 0.0);
    match is_whole && numbers.any(|number| number.abs() >= LARGE) {
        true => 1.0,
        false => USUAL_STEP,
    }
}

/// `number` after some steps, which can be a part of one.
pub fn stepped(property: &Property, number: f64, step: f64, steps: f64) -> f64 {
    let mut way = step * steps;
    if is_color(property) && way.abs() < 1.0 {
        way = way.signum();
    }
    let new = number + way;
    let tidy = (new * DIGITS).round() / DIGITS;
    // Without the difference between 0 and -0. A huge number has no digits to lose.
    within(property, if tidy.is_finite() { tidy } else { new }) + 0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use world::{Allows, Role, Value};

    fn property(default: impl Into<Value>, allows: Allows) -> Property {
        Property {
            name: "size".into(),
            description: String::new(),
            default: default.into(),
            role: Role::Setting,
            shared: false,
            allows,
        }
    }

    #[test]
    fn the_step_fits_the_number() {
        let usual = property(1.0, Allows::default());
        for (text, expected) in [("1", 0.1), ("40", 1.0), ("40.5", 0.1), ("x", 0.1)] {
            assert_eq!(step(&usual, text), expected, "{text}");
        }
        assert_eq!(step(&property(100.0, Allows::default()), "3"), 1.0);
        let own = Allows {
            step: Some(0.25),
            ..Allows::default()
        };
        assert_eq!(step(&property(100.0, own), "40"), 0.25);
    }

    #[test]
    fn steps_leave_tidy_numbers_within_the_limits() {
        let free = property(1.0, Allows::default());
        assert_eq!(stepped(&free, 0.1, 0.1, 2.0).to_string(), "0.3");
        assert_eq!(stepped(&free, 0.1, 0.1, -1.0).to_string(), "0");
        assert_eq!(stepped(&free, f64::MAX, 0.1, 1.0), f64::MAX);
        let wrong_order = Allows {
            min: Some(5.0),
            max: Some(2.0),
            ..Allows::default()
        };
        assert_eq!(stepped(&property(1.0, wrong_order), 9.0, 0.1, 1.0), 5.0);
        let color = Allows {
            meaning: Some(Meaning::Color),
            ..Allows::default()
        };
        let color = property(glam::Vec3::ZERO, color);
        assert_eq!(stepped(&color, 254.0, 1.0, 10.0), 255.0);
        assert_eq!(stepped(&color, 7.0, 1.0, -0.1), 6.0);
    }
}
