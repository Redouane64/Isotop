// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Replaces a shape by several, which fill the same place or a part of it.

use crate::line::{ShapeLine, without_comment};
use crate::solid::{Plane, Solid};
use glam::Vec3;

pub const NO_BOX: &str = "Only a box without turn, pitch or roll can do this";
/// How walls get thinner in the window.
pub const SMALLER_GRID: &str = "Choose a smaller grid.";
pub const BESIDE: &str = "The line doesn't go through the shape. Drag it across.";
/// Lines in the place of one.
const MAX_PARTS: usize = 20;

type Bounds = (Vec3, Vec3);

/// A floor, a ceiling and four walls inside a box, which don't overlap.
pub fn hollowed(shape: &ShapeLine, wall: f32) -> Result<Vec<String>, String> {
    let (mut min, mut max) = plain_box(shape).ok_or(NO_BOX)?;
    if (max - min).min_element() < 2.0 * wall + 0.001 {
        return Err(format!("Too small for walls of {wall} m. {SMALLER_GRID}"));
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

/// Where a shape is cut in two.
pub struct Cut {
    pub plane: Plane,
    /// The axis that it cuts straight across, and where.
    pub straight: Option<(usize, f32)>,
}

/// The lines in the place of a shape that is cut, or why it can't be cut there. `keep`
/// is 0 for only the part behind the plane, and 1 for only the one in front of it.
pub fn cut(
    shape: &ShapeLine,
    solids: &[Solid],
    cut: &Cut,
    keep: Option<usize>,
) -> Result<Vec<String>, &'static str> {
    // The lower one first.
    let is_turned = |(axis, _): (usize, f32)| cut.plane.normal[axis] < 0.0;
    let mut order = [0, 1];
    if cut.straight.is_some_and(is_turned) {
        order.reverse();
    }
    let kept = |part: &usize| keep.is_none_or(|keep| keep == *part);
    if let (Some((min, max)), Some((axis, at))) = (plain_box(shape), cut.straight) {
        let (mut low, mut high) = (max, min);
        (low[axis], high[axis]) = (at, at);
        if at <= min[axis] + 0.001 || at >= max[axis] - 0.001 {
            return Err(BESIDE);
        }
        let parts = order.into_iter().zip([(min, low), (high, max)]);
        let parts = parts.filter(|(part, _)| kept(part)).map(|(_, part)| part);
        return Ok(lines(shape, &parts.collect::<Vec<_>>()));
    }
    let mut parts = [Vec::new(), Vec::new()];
    for solid in solids {
        if let Some([behind, front]) = solid.cut(&cut.plane) {
            parts[0].push(behind);
            parts[1].push(front);
        } else {
            let part = usize::from(solid.is_in_front(&cut.plane));
            parts[part].push(solid.clone());
        }
    }
    if parts.iter().any(Vec::is_empty) {
        return Err(BESIDE);
    }
    let order = order.iter().filter(|part| kept(part));
    let parts: Vec<_> = order.flat_map(|part| &parts[*part]).collect();
    if parts.len() > MAX_PARTS {
        return Err("That would make more than 20 shapes. Give it fewer sides first.");
    }
    let lines: Result<_, _> = parts.iter().map(|solid| solid.line(shape)).collect();
    Ok(with_comment(shape, lines?))
}

pub fn plain_box(shape: &ShapeLine) -> Option<Bounds> {
    shape.bounds().filter(|_| shape.kind == "box")
}

/// Everything else that the line says counts for all parts.
fn lines(shape: &ShapeLine, parts: &[Bounds]) -> Vec<String> {
    let lines = parts.iter().map(|(min, max)| shape.part(*min, *max));
    let lines = lines.map(|line| without_comment(&line).trim_end().into());
    with_comment(shape, lines.collect())
}

/// The comment of a shape stays only in the first of its parts.
pub fn with_comment(shape: &ShapeLine, mut lines: Vec<String>) -> Vec<String> {
    if let Some(first) = lines.first_mut() {
        *first += &shape.text[shape.without_comment().len()..];
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;

    const HALL: &str = "  box min -4 0 0.0  max 4 6 3  texture tiles entity hall  # the hall";

    /// Cuts straight across an axis. The plane looks along it if `way` is 1, and the
    /// other way if it is -1.
    fn cut_at(
        text: &str,
        axis: usize,
        at: f32,
        way: f64,
        keep: Option<usize>,
    ) -> Result<Vec<String>, &'static str> {
        let map = format!(
            "isotope-map 1\nspawn at 0 0 0\nentity x name hall\nentity x name \"b c\"\n{text}"
        );
        let map = map_text::parse(map.as_bytes()).unwrap();
        let normal = DVec3::AXES[axis] * way;
        let distance = f64::from(at) * way;
        let place = Cut {
            plane: Plane { normal, distance },
            straight: Some((axis, at)),
        };
        let shape = ShapeLine::new(text).unwrap();
        cut(&shape, &Solid::of(&map, 5), &place, keep)
    }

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
        let parts = cut_at(text, 0, 1.0, 1.0, None).unwrap();
        let expected = [
            "box min 0 0 0 max 1 4 4 texture a on +z c # d",
            "box min 1 0 0 max 4 4 4 texture a on +x b on +z c",
        ];
        assert_eq!(parts, expected);
        let text = "box min 0 0 0 max 4 4 4 tile-on +x 3 texture a shift-on -x 0.5 0 # d";
        let parts = cut_at(text, 0, 1.0, 1.0, None).unwrap();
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
    fn a_box_that_is_cut_straight_stays_two_boxes() {
        let expected = [
            "  box min -4 0 0.0  max 1.5 6 3  texture tiles entity hall  # the hall",
            "  box min 1.5 0 0.0  max 4 6 3  texture tiles entity hall",
        ];
        for way in [1.0, -1.0] {
            assert_eq!(cut_at(HALL, 0, 1.5, way, None).unwrap(), expected);
        }
        for outside in [-5.0, -4.0, 4.0, 5.0] {
            assert_eq!(cut_at(HALL, 0, outside, 1.0, None), Err(BESIDE));
        }
        // Behind a plane that looks along -X.
        let right = "  box min 1.5 0 0.0  max 4 6 3  texture tiles entity hall  # the hall";
        assert_eq!(cut_at(HALL, 0, 1.5, -1.0, Some(0)).unwrap(), [right]);
        assert_eq!(cut_at(HALL, 0, 1.5, 1.0, Some(1)).unwrap(), [right]);
    }

    #[test]
    fn what_is_cut_still_blocks_light() {
        let shape = ShapeLine::new("box min 0 0 0 max 1 1 1 texture a entity hall shadow");
        let hull = shape.unwrap().as_hull(" at 0 0 0", "");
        assert!(hull.ends_with("  entity hall  shadow"), "{hull}");
    }

    #[test]
    fn other_shapes_become_hulls() {
        let wedge =
            "\twedge min 0 0 0 max 2 2 2 rises +x smooth texture a tile 3 entity \"b c\"# d";
        let expected = [
            "\thull  at 0 0 0  at 1 0 0  at 1 2 0  at 0 2 0  at 1 0 1  at 1 2 1  texture a  tile 3  \
             entity \"b c\"# d",
            "\thull  at 2 0 0  at 2 2 0  at 2 2 2  at 2 0 2  at 1 2 0  at 1 0 0  at 1 0 1  at 1 2 1  \
             texture a  tile 3  entity \"b c\"",
        ];
        let sorted = |line: &str| {
            let mut points: Vec<_> = line.split("  ").map(String::from).collect();
            points.sort();
            points
        };
        let parts = cut_at(wedge, 0, 1.0, 1.0, None).unwrap();
        assert_eq!(parts.len(), 2);
        for (part, expected) in parts.iter().zip(expected) {
            assert_eq!(sorted(part), sorted(expected), "{part}");
        }
        let fits = "box min 0 0 0 max 2 2 2 turn 5 texture a tile 3 fit shift 0 1";
        for part in cut_at(fits, 0, 1.0, 1.0, None).unwrap() {
            assert!(part.ends_with("  texture a  fit  shift 0 1"), "{part}");
        }
    }

    #[test]
    fn a_cut_with_too_many_corners_or_shapes_is_refused() {
        let pipe = "cylinder min -1 -1 0 max 1 1 2 sides 20 texture a";
        assert!(
            cut_at(pipe, 2, 1.0, 1.0, None)
                .unwrap_err()
                .contains("32 corners")
        );
        assert_eq!(cut_at(pipe, 0, 0.0, 1.0, None).unwrap().len(), 2);
        let ring = "arch min -3 -3 0 max 3 3 1 from 0 to 360 sides 20 thickness 0.5 texture a";
        assert!(
            cut_at(ring, 0, 0.1, 1.0, None)
                .unwrap_err()
                .contains("20 shapes")
        );
        // What is cut away does not count.
        assert_eq!(cut_at(ring, 0, 0.1, 1.0, Some(1)).unwrap().len(), 10);
    }

    #[test]
    fn a_sphere_becomes_a_hull_for_each_of_its_shapes() {
        let ball = "sphere min -1 -1 -1 max 1 1 1 texture a  # ball";
        let parts = cut_at(ball, 0, 0.1, 1.0, None).unwrap();
        assert_eq!(parts.len(), 12);
        let comments = parts.iter().map(|line| line.contains("# ball"));
        assert_eq!(
            comments.collect::<Vec<_>>(),
            [&[true][..], &[false; 11]].concat()
        );
        // Where two of them meet, none is cut.
        assert_eq!(cut_at(ball, 2, 0.0, 1.0, None).unwrap().len(), 6);
        assert_eq!(cut_at(ball, 2, 1.0, 1.0, None), Err(BESIDE));
    }
}
