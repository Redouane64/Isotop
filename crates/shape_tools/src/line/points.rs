// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The points of a path, as its line says them. They count from 0.

use super::{Edit, ShapeLine, number, other_numbers};
use glam::DVec3;
use paths::Point;
use std::ops::Range;

impl ShapeLine<'_> {
    /// Every point of a path, in its order.
    pub fn path_points(&self) -> Vec<Point> {
        let points = self.points.iter().enumerate();
        let points = points.map(|(i, (_, _, place))| Point {
            place: place.as_vec3(),
            radius: self
                .radius_of(i)
                .and_then(|place| self.text[place].parse().ok()),
        });
        points.collect()
    }

    /// Its own, or that of the path that it follows.
    pub fn path_name(&self) -> Option<&str> {
        Some(&self.text[self.path.clone()?])
    }

    pub fn is_closed(&self) -> bool {
        let words = self.without_comment().split_whitespace();
        // The name can be any word.
        words.skip(2).any(|word| word == "closed")
    }

    pub fn with_point_at(&self, point: usize, new: DVec3) -> String {
        let (_, places, old) = &self.points[point];
        self.replaced(other_numbers(places, *old, new))
    }

    /// None makes the bend as large as fits.
    pub fn with_radius_at(&self, point: usize, radius: Option<f64>) -> String {
        let edit = match (self.radius_of(point), radius) {
            (Some(place), Some(radius)) => (place, number(radius)),
            (Some(place), None) => (self.with_word("radius", place), String::new()),
            (None, Some(radius)) => {
                let end = self.points[point].1[2].end;
                (end..end, format!(" radius {}", number(radius)))
            }
            (None, None) => return self.text.into(),
        };
        self.replaced(vec![edit])
    }

    /// Adds one that gets this number. Those from there on come after it.
    pub fn with_new_point(&self, point: usize, at: DVec3) -> String {
        let place = match point.checked_sub(1) {
            None => self.point_word(0).start,
            Some(last) => {
                let radius = self.radius_of(last);
                radius.map_or(self.points[last].1[2].end, |radius| radius.end)
            }
        };
        let at = at.to_array().map(number).join(" ");
        self.replaced(vec![(place..place, format!("  at {at}"))])
    }

    pub fn without_point(&self, point: usize) -> String {
        let radius = self.radius_of(point);
        let radius = radius.map(|place| self.with_word("radius", place));
        let all: Vec<Edit> = [Some(self.point_word(point)), radius]
            .into_iter()
            .flatten()
            .map(|place| (place, String::new()))
            .collect();
        self.replaced(all)
    }

    /// How far to the left of its path each corner of what follows it is. Those to the right
    /// are below 0.
    pub fn sides_of_path(&self) -> Vec<f64> {
        let lefts = self.lefts.iter();
        lefts
            .filter_map(|place| self.text[place.clone()].parse().ok())
            .collect()
    }

    /// How far the top of a shape that follows a path is above that, if it gets closer to its
    /// middle than `side`, in metres.
    pub fn top_on_path(&self, side: f64) -> Option<f64> {
        let sides = self.sides_of_path().into_iter().map(f64::abs);
        // A road is on both sides of the middle.
        let lefts = self.sides_of_path();
        let is_around = lefts.iter().any(|n| *n < 0.0) && lefts.iter().any(|n| *n > 0.0);
        let is_near = is_around || sides.reduce(f64::min)? < side;
        let ups = self
            .ups
            .iter()
            .filter_map(|place| self.text[place.clone()].parse().ok());
        ups.reduce(f64::max)
            .filter(|_| is_near && self.kind != "repeat-model")
    }

    pub fn with_sides_of_path(&self, new: impl Fn(f64) -> f64) -> String {
        let edits = self.lefts.iter().filter_map(|place| {
            let old: f64 = self.text[place.clone()].parse().ok()?;
            Some((place.clone(), number(new(old))))
        });
        self.replaced(edits.collect())
    }

    /// The same for how far above the path its corners are.
    pub fn with_heights_on_path(&self, new: impl Fn(f64) -> f64) -> String {
        let edits = self.ups.iter().filter_map(|place| {
            let old: f64 = self.text[place.clone()].parse().ok()?;
            Some((place.clone(), number(new(old))))
        });
        self.replaced(edits.collect())
    }

    /// Without `from` and `to`, so that it follows all of its path.
    pub fn along_whole_path(&self) -> String {
        let parts = self.values.iter();
        let parts = parts.filter(|(name, _)| ["from", "to"].contains(name));
        let edits = parts.map(|(name, place)| (self.with_word(name, place.clone()), String::new()));
        self.replaced(edits.collect())
    }

    /// Where the radius of a point is written.
    fn radius_of(&self, point: usize) -> Option<Range<usize>> {
        let start = self.points[point].1[2].end;
        let next = self.points.get(point + 1);
        let end = next.map_or(self.end, |(_, places, _)| places[0].start);
        let mut radii = self.values.iter().filter(|(name, _)| *name == "radius");
        let (_, place) = radii.find(|(_, place)| (start..end).contains(&place.start))?;
        Some(place.clone())
    }

    /// All of a point without its radius, with the spaces before it.
    fn point_word(&self, point: usize) -> Range<usize> {
        let places = &self.points[point].1;
        self.with_word("at", places[0].start..places[2].end)
    }

    /// A value together with the word before it, and the spaces before that.
    fn with_word(&self, word: &str, value: Range<usize>) -> Range<usize> {
        let before = self.text[..value.start].trim_end();
        let before = before.strip_suffix(word).unwrap_or(before);
        before.trim_end().len()..value.end
    }
}
