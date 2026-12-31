// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Replaces a box by several, which fill the same place or a part of it.

use crate::line::ShapeLine;
use glam::Vec3;

const NO_BOX: &str = "Only a box without turn, pitch or roll can do this";

type Bounds = (Vec3, Vec3);

/// A floor, a ceiling and four walls inside a box, which don't overlap.
pub fn hollowed(shape: &ShapeLine, wall: f32) -> Result<Vec<String>, String> {
    let (mut min, mut max) = plain_box(shape).ok_or(NO_BOX)?;
    if (max - min).min_element() < 2.0 * wall + 0.001 {
        return Err(format!(
            "Too small for walls of {wall} m. Choose a smaller grid."
        ));
    }
    let mut parts = Vec::new();
    for axis in [2, 1, 0] {
        let (mut low, mut high) = (max, min);
        low[axis] = min[axis] + wall;
        high[axis] = max[axis] - wall;
        parts.extend([(min, low), (high, max)]);
        (min[axis], max[axis]) = (low[axis], high[axis]);
    }
    Ok(lines(shape, &parts))
}

/// The two parts of a box on both sides of a place on an axis. None if it is not
/// inside.
pub fn cut(shape: &ShapeLine, axis: usize, at: f32) -> Option<Vec<String>> {
    let (min, max) = plain_box(shape)?;
    let (mut low, mut high) = (max, min);
    (low[axis], high[axis]) = (at, at);
    let is_inside = at > min[axis] + 0.001 && at < max[axis] - 0.001;
    is_inside.then(|| lines(shape, &[(min, low), (high, max)]))
}

pub fn plain_box(shape: &ShapeLine) -> Option<Bounds> {
    shape.bounds().filter(|_| shape.kind == "box")
}

/// Everything else that the line says counts for all parts. Its comment stays only
/// in the first.
fn lines(shape: &ShapeLine, parts: &[Bounds]) -> Vec<String> {
    let mut lines: Vec<_> = parts
        .iter()
        .map(|(min, max)| shape.part(*min, *max))
        .collect();
    let comment = shape.text.len() - shape.without_comment().len();
    for line in &mut lines[1..] {
        line.truncate(line.len() - comment);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    const HALL: &str = "  box min -4 0 0.0  max 4 6 3  texture tiles entity hall  # the hall";

    #[test]
    fn a_hollow_box_is_a_room_with_the_same_outside() {
        let shape = ShapeLine::new(HALL).unwrap();
        let room = hollowed(&shape, 0.1).unwrap();
        let expected = [
            "  box min -4 0 0.0  max 4 6 0.1  texture tiles entity hall  # the hall",
            "  box min -4 0 2.9  max 4 6 3  texture tiles entity hall",
            "  box min -4 0 0.1  max 4 0.1 2.9  texture tiles entity hall",
            "  box min -4 5.9 0.1  max 4 6 2.9  texture tiles entity hall",
            "  box min -4 0.1 0.1  max -3.9 5.9 2.9  texture tiles entity hall",
            "  box min 3.9 0.1 0.1  max 4 5.9 2.9  texture tiles entity hall",
        ];
        assert_eq!(room, expected);
    }

    #[test]
    fn only_the_outside_keeps_the_textures_of_single_sides() {
        let text = "box min 0 0 0 max 4 4 4 texture a on +x b on +z c # d";
        let shape = ShapeLine::new(text).unwrap();
        let parts = cut(&shape, 0, 1.0).unwrap();
        let expected = [
            "box min 0 0 0 max 1 4 4 texture a on +z c # d",
            "box min 1 0 0 max 4 4 4 texture a on +x b on +z c",
        ];
        assert_eq!(parts, expected);
        let text = "box min 0 0 0 max 4 4 4 tile-on +x 3 texture a shift-on -x 0.5 0 # d";
        let parts = cut(&ShapeLine::new(text).unwrap(), 0, 1.0).unwrap();
        let expected = [
            "box min 0 0 0 max 1 4 4 texture a shift-on -x 0.5 0 # d",
            "box min 1 0 0 max 4 4 4 tile-on +x 3 texture a",
        ];
        assert_eq!(parts, expected);
        // The wall at the left, seen from inside.
        let walls = hollowed(&shape, 1.0).unwrap();
        assert_eq!(walls[4], "box min 0 1 1 max 1 3 3 texture a");
    }

    #[test]
    fn only_a_box_with_room_inside_gets_hollow() {
        let hollow = |text, wall| hollowed(&ShapeLine::new(text).unwrap(), wall);
        assert!(hollow(HALL, 1.0).is_ok());
        assert!(hollow(HALL, 1.5).unwrap_err().contains("1.5 m"));
        for text in [
            "box min 0 0 0 max 9 9 9 turn 5 texture a",
            "sphere min 0 0 0 max 9 9 9 texture a",
        ] {
            assert_eq!(hollow(text, 0.5).unwrap_err(), NO_BOX);
        }
    }

    #[test]
    fn a_cut_box_has_two_parts_that_touch() {
        let shape = ShapeLine::new(HALL).unwrap();
        let expected = [
            "  box min -4 0 0.0  max 1.5 6 3  texture tiles entity hall  # the hall",
            "  box min 1.5 0 0.0  max 4 6 3  texture tiles entity hall",
        ];
        assert_eq!(cut(&shape, 0, 1.5).unwrap(), expected);
        for outside in [-5.0, -4.0, 4.0, 5.0] {
            assert_eq!(cut(&shape, 0, outside), None);
        }
        let wedge = "wedge min 0 0 0 max 2 2 2 rises +x texture a";
        assert_eq!(cut(&ShapeLine::new(wedge).unwrap(), 0, 1.0), None);
    }
}
