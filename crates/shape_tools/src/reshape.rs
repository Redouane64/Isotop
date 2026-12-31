// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What becomes of a shape when some of its corners move.

use crate::line::ShapeLine;
use crate::solid::{NEAR, SHORT, Side, Solid, THIN, few_digits, name_again};
use crate::split::with_comment;
use glam::{DVec3, Vec3, Vec4};
use map_api::hull::{MAX_POINTS, faces};
use map_api::{Brush, MAX_FACES, Paint};

const INSIDE: &str = "A corner would end up inside the shape or on one of its sides, and be lost.";
const FLAT: &str = "The shape would get flat, or thinner than 1 mm.";
const SAME: &str = "Two corners would be at the same place. To take one away, cut it off.";
const MANY_SIDES: &str = "The shape would have more than 32 sides.";
const OUTSIDE: &str = "The shape can't reach that far.";

/// Those of a shape that has only one part, which can move its corners.
pub fn only(mut solids: Vec<Solid>) -> Result<Solid, &'static str> {
    match (solids.pop(), solids.is_empty()) {
        (Some(solid), true) if solid.corners.len() <= MAX_POINTS => Ok(solid),
        (Some(_), true) => {
            Err("It has more than 32 corners, and a hull can't. Give it fewer sides first.")
        }
        (Some(_), false) => {
            Err("It is made of several parts, so its corners can't move. Click another shape.")
        }
        (None, _) => Err("Only solid shapes have corners that move. Click another one."),
    }
}

/// The shape and its line after some corners moved, or why they can't. No corner is
/// ever lost.
pub fn moved(
    shape: &ShapeLine,
    solid: &Solid,
    corners: &[usize],
    by: DVec3,
) -> Result<(Solid, String), &'static str> {
    // Others were calculated, so their digits don't mean anything.
    let is_written = !shape.is_turned() && ["box", "wedge", "hull"].contains(&shape.kind);
    let place = |(i, old): (usize, &DVec3)| {
        let by = if corners.contains(&i) {
            by
        } else {
            DVec3::ZERO
        };
        let stays = by.cmpeq(DVec3::ZERO) & glam::BVec3::splat(is_written);
        DVec3::select(stays, *old, few_digits(*old + by))
    };
    let points: Vec<DVec3> = solid.corners.iter().enumerate().map(place).collect();
    let is_same = |i: &usize| {
        let mut others = points.iter().enumerate().filter(|(j, _)| j != i);
        others.any(|(_, p)| p.distance(points[*i]) < SHORT)
    };
    if corners.iter().any(is_same) {
        return Err(SAME);
    }
    // As the map format reads them.
    let read: Vec<DVec3> = points.iter().map(|p| p.as_vec3().as_dvec3()).collect();
    let faces = faces(&read);
    if faces.is_empty() {
        return Err(FLAT);
    }
    let mut sides = Vec::new();
    let mut normals = Vec::new();
    for (normal, outline) in &faces {
        let corners = outline.iter();
        let corners = corners.filter_map(|p| read.iter().position(|other| other == p));
        let corners: Vec<usize> = corners.collect();
        let heights = read.iter().map(|p| normal.dot(p - outline[0]));
        if heights.fold(0.0, f64::min) > -THIN {
            return Err(FLAT);
        }
        let look = solid.nearest_side(&corners, *normal).look.clone();
        sides.push(Side { corners, look });
        normals.push(*normal);
    }
    if (0..points.len()).any(|i| sides.iter().all(|side| !side.corners.contains(&i))) {
        return Err(INSIDE);
    }
    if faces.len() > MAX_FACES {
        return Err(MANY_SIDES);
    }
    let paint = Paint {
        texture: 0,
        u: Vec4::ZERO,
        v: Vec4::ZERO,
    };
    let outlines = faces.into_iter().map(|(_, outline)| {
        let corners = outline.into_iter().map(|p| p.as_vec3());
        (corners.collect(), paint)
    });
    Brush::from_outlines(outlines.collect()).map_err(|_| OUTSIDE)?;
    let new = Solid {
        corners: points,
        sides,
    };
    // What a side is called now, once for each part that it broke into.
    let names = |word: &str| {
        let sides = new.sides.iter().enumerate();
        let same = sides.filter(|(_, side)| side.word() == Some(word));
        let names = same.map(|(i, _)| name_again(word, i, &normals));
        names.collect::<Vec<_>>()
    };
    let text = if let Some((min, max)) = new.as_box().filter(|_| is_written && shape.kind == "box")
    {
        let mut edits = shape.with_corners(min, max);
        edits.extend(shape.with_sides(names));
        shape.replaced(edits)
    } else if shape.kind == "hull" && shape.hull_points().count() == new.corners.len() {
        let place = |old: DVec3| {
            let known = solid.corners.iter();
            let known = known.map(|p| p.as_vec3());
            let at = known.into_iter().position(|p| p == old.as_vec3());
            at.map_or(old, |i| new.corners[i])
        };
        let mut edits = shape.with_hull_points(place);
        edits.extend(shape.with_sides(names));
        shape.replaced(edits)
    } else {
        let words = match shape.is_turned() && !shape.is_fit() {
            // A hull is never turned, so its textures need other words to stay in place.
            true => new.side_words(shape),
            false => {
                let words = shape.with_sides(names).into_iter();
                words.map(|(_, text)| text).collect()
            }
        };
        let line = shape.as_hull(&new.corner_words(), &words);
        with_comment(shape, vec![line]).concat()
    };
    Ok((new, text))
}

impl Solid {
    /// The side that one with these corners comes from: that with most of them, or else
    /// the one that looks most the same way.
    fn nearest_side(&self, corners: &[usize], normal: DVec3) -> &Side {
        let alike = |side: &Side| {
            let shared = corners.iter().filter(|i| side.corners.contains(i)).count();
            (shared, self.normal(side).dot(normal))
        };
        let more = |a: &&Side, b: &&Side| {
            let (a, b) = (alike(a), alike(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        };
        let side = self.sides.iter().max_by(more);
        side.expect("a shape has sides")
    }

    /// Its lower and its upper corner, if it is a box along the axes.
    fn as_box(&self) -> Option<(DVec3, DVec3)> {
        let min = self.corners.iter().copied().fold(DVec3::MAX, DVec3::min);
        let max = self.corners.iter().copied().fold(DVec3::MIN, DVec3::max);
        let is_corner = |p: &DVec3| (p.cmpeq(min) | p.cmpeq(max)).all();
        // No two of them are at the same place.
        let is_box = self.corners.len() == 8 && self.corners.iter().all(is_corner);
        is_box.then_some((min, max))
    }

    /// Every corner that a 2D view along this axis shows at the same place as one of
    /// these.
    pub fn behind_each_other(&self, corners: &[usize], along: usize) -> Vec<usize> {
        let is_same = |p: DVec3, i: usize| {
            let mut way = p - self.corners[i];
            way[along] = 0.0;
            way.length() < 2.0 * NEAR
        };
        let all = self.corners.iter().enumerate();
        let same = all.filter(|(_, p)| corners.iter().any(|&i| is_same(**p, i)));
        same.map(|(i, _)| i).collect()
    }

    /// The ends of each edge, by their numbers. An edge is there once.
    pub fn edges(&self) -> impl Iterator<Item = [usize; 2]> {
        let all = self.sides.iter().flat_map(|side| {
            let next = side.corners.iter().cycle().skip(1);
            side.corners.iter().zip(next).map(|(&a, &b)| [a, b])
        });
        all.filter(|[a, b]| a < b)
    }

    /// The same as lines.
    pub fn outline(&self) -> impl Iterator<Item = [Vec3; 2]> {
        let edges = self.edges();
        edges.map(|ends| ends.map(|i| self.corners[i].as_vec3()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use map_api::Map;

    fn parse(line: &str) -> Result<Map, map_api::MapError> {
        let text = format!("isotope-map 1\nspawn at 0 0 0\nentity x name hall\n{line}\n");
        map_text::parse(text.as_bytes())
    }

    fn solid(line: &str) -> Solid {
        let map = parse(line).unwrap_or_else(|e| panic!("{e}\n{line}"));
        only(Solid::of(&map, 4)).unwrap()
    }

    /// Moves the corners at these places.
    fn move_all(line: &str, at: &[[f64; 3]], by: [f64; 3]) -> Result<String, &'static str> {
        let solid = solid(line);
        let corners = at.iter().map(|at| {
            let at = DVec3::from(*at);
            let mut all = solid.corners.iter();
            all.position(|p| p.distance(at) < 1e-3).expect("a corner")
        });
        let corners: Vec<usize> = corners.collect();
        let shape = ShapeLine::new(line).unwrap();
        moved(&shape, &solid, &corners, by.into()).map(|(_, text)| text)
    }

    /// The texture of each side by where it looks, rounded.
    fn textures(line: &str) -> Vec<([i32; 3], String)> {
        let solid = solid(line);
        let sides = solid.sides.iter().map(|side| {
            let way = (solid.normal(side) * 10.0).round().as_ivec3().to_array();
            (way, side.look.clone().unwrap().texture)
        });
        let mut sides: Vec<_> = sides.collect();
        sides.sort();
        sides
    }

    #[test]
    fn a_box_stays_one_while_it_can() {
        let line = "  box min 0 0.0 0\tmax 2 0.33333 1.123456 on +x b texture a tile-on +y 3 # c";
        let right = [
            [2.0, 0.0, 0.0],
            [2.0, 0.33333, 0.0],
            [2.0, 0.0, 1.123456],
            [2.0, 0.33333, 1.123456],
        ];
        let wider = move_all(line, &right, [0.5, 0.0, 0.0]).unwrap();
        assert_eq!(wider, line.replace("max 2", "max 2.5"));
        // Through the opposite side, the same corners look the other way.
        let over = move_all(line, &right, [-3.0, 0.0, 0.0]).unwrap();
        let expected = line.replace("min 0", "min -1").replace("max 2", "max 0");
        assert_eq!(over, expected.replace("on +x", "on -x"));
        // One edge makes a ramp of it.
        let ramp = move_all(line, &[right[2], right[3]], [0.0, 0.0, -0.5]).unwrap();
        assert!(ramp.starts_with("  hull  at "), "{ramp}");
        assert!(ramp.ends_with(" on +x b tile-on +y 3 # c"), "{ramp}");
        assert!(ramp.contains("  at 2 0.33333 0.62346  "), "{ramp}");
        assert!(ramp.contains("  at 0 0.33333 1.123456  "), "{ramp}");
    }

    #[test]
    fn everything_else_in_a_line_stays() {
        let hull = " hull at 0 0 0 at 2 0 0.0  texture a entity hall at 0 2 0\tat 2 2 0 at 0 0 1 \
                    tile-on -x 3  on 0,1,0 b at 2 0 1 at 0 2 1 fit at 2 2 1e0# at 2 2 1";
        let moved = move_all(hull, &[[2.0, 0.0, 1.0]], [0.5, 0.0, 0.0]).unwrap();
        assert_eq!(moved, hull.replace("at 2 0 1 ", "at 2.5 0 1 "));
        // One that has more points than corners is written anew.
        let more = hull.replace("fit", "at 1 1 0 fit");
        let moved = move_all(&more, &[[2.0, 0.0, 1.0]], [0.5, 0.0, 0.0]).unwrap();
        let end = "  texture a  fit tile-on -x 3  on 0,1,0 b  entity hall# at 2 2 1";
        let corners = moved.strip_suffix(end).expect(&moved);
        assert_eq!(corners.matches("  at ").count(), 8, "{moved}");
        let wedge = "wedge min 0 0 0 max 2 2 2 rises +x tile 3 texture a on slope b shift 0.5 0 \
                     shift-on +x 0 0.25 entity hall";
        let moved = move_all(wedge, &[[2.0, 0.0, 2.0], [2.0, 2.0, 2.0]], [0.0, 0.0, -1.0]);
        let moved = moved.unwrap();
        let end = "  texture a  tile 3  shift 0.5 0 on -0.45,0,0.89 b shift-on +x 0 0.25  \
                   entity hall";
        assert!(moved.ends_with(end), "{moved}");
    }

    #[test]
    fn a_side_that_breaks_gives_what_it_has_to_both_parts() {
        let line = "box min 0 0 0  max 2 2 2  texture a  on +x b  tile-on +x 0.5  on +z c";
        let up = move_all(line, &[[2.0, 2.0, 2.0]], [0.0, 0.0, 1.0]).unwrap();
        let sides = textures(&up);
        let of = |texture: &str| sides.iter().filter(|(_, t)| t == texture).count();
        assert_eq!((of("a"), of("b"), of("c")), (4, 1, 2), "{up}");
        let out = move_all(line, &[[2.0, 2.0, 2.0]], [1.0, 0.0, 0.0]).unwrap();
        assert_eq!(out.matches(" b").count(), 2, "{out}");
        assert_eq!(out.matches("tile-on").count(), 2, "{out}");
        assert_eq!(out.matches(" c").count(), 1, "{out}");
        // Put back, both parts are one side again, and still a hull.
        let back = move_all(&out, &[[3.0, 2.0, 2.0]], [-1.0, 0.0, 0.0]).unwrap();
        assert_eq!(textures(&back), textures(line), "{back}");
        assert_eq!(back.matches("tile-on +x 0.5").count(), 1, "{back}");
    }

    #[test]
    fn a_shape_that_is_turned_stays_in_its_place() {
        let line = "box min 0 0 0  max 2 2 2  texture a  turn 90  on +x b  shift 0.25 0";
        let moved = move_all(line, &[[2.0, 2.0, 2.0]], [0.0, 0.0, 1.0]).unwrap();
        // What was +X looks to +Y now.
        assert!(moved.contains("  on +y b"), "{moved}");
        let pipe = "cylinder min -1 -1 0  max 1 1 2  texture a  tile 3  wrap 2  sides 8  smooth";
        let moved = move_all(pipe, &[solid(pipe).corners[0].to_array()], [0.0, 0.0, 0.5]);
        assert!(moved.unwrap().contains("  texture a  tile 3"));
    }

    #[test]
    fn a_move_that_loses_a_corner_or_the_shape_is_refused() {
        let line = "box min 0 0 0  max 2 2 2  texture a";
        let top = [
            [2.0, 2.0, 2.0],
            [2.0, 0.0, 2.0],
            [0.0, 2.0, 2.0],
            [0.0, 0.0, 2.0],
        ];
        for (corners, by, why) in [
            (&top[..1], [-1.5, -1.5, -1.5], INSIDE),
            // On the edge that is left of the top.
            (&top[..1], [-1.0, -1.0, 0.0], INSIDE),
            (&top[..], [0.0, 0.0, -1.9995], SAME),
            (&top[..], [0.5, 0.0, -2.0], FLAT),
            (&top[..], [0.5, 0.5, -1.9995], FLAT),
            (&top[..2], [-2.0, 0.0, 0.0], SAME),
            (&top[..1], [2000.0, 0.0, 0.0], OUTSIDE),
        ] {
            assert_eq!(move_all(line, corners, by), Err(why), "{corners:?} {by:?}");
        }
        for (line, why) in [
            ("sphere min 0 0 0  max 2 2 2  texture a", "several parts"),
            (
                "arch min 0 0 0  max 2 2 2  from 0 to 180  thickness 0.2  texture a",
                "several parts",
            ),
            (
                "cylinder min 0 0 0  max 2 2 2  sides 17  texture a",
                "32 corners",
            ),
        ] {
            let map = parse(line).unwrap();
            let refusal = only(Solid::of(&map, 4)).err().unwrap();
            assert!(refusal.contains(why), "{refusal}");
        }
        assert!(only(Vec::new()).is_err());
    }

    /// The same numbers at every run, below `end`.
    struct Random(u64);

    impl Random {
        fn below(&mut self, end: usize) -> usize {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
            (self.0 >> 33) as usize % end
        }
    }

    const SHAPES: [&str; 8] = [
        "box min -2 -1 0.1  max 2 1.3 3  texture a  on +x b  on -z c  tile-on +y 0.7  fit",
        "box min -2 -1 0  max 2 1 3  texture a  turn 33 pitch 12 roll -70  on +x b",
        "wedge min -1 -1 0  max 1 1 2  rises +x  texture a  on slope b  shift-on slope 0.2 0",
        "wedge min 101.1 -1 0  max 102.3 1 2  drops -y  texture a  turn 45",
        "cylinder min -1 -1 0  max 1 1 2.5  texture a",
        "cylinder min -1 -2 0  max 1 2 2  texture a  along y  sides 7  top 0",
        "hull at 0 0 0 at 2 0 0.3 at 0 2 0 at 0.33333 0.2 2 at 1.5 1.5 1 texture a on 0.15,0,-1 b # c",
        "hull at 900.1 0 0  at 902 0 0.3  at 900 2 0  at 900.4 0.2 2  texture a",
    ];

    #[test]
    fn every_move_gives_the_expected_corners_or_is_refused() {
        let mut random = Random(1);
        let near = |a: &DVec3, b: &DVec3| a.distance(*b) < 2e-4;
        for start in SHAPES {
            let (mut done, mut refused) = (0, 0);
            for _ in 0..40 {
                let mut line = start.to_owned();
                for _ in 0..12 {
                    let old = solid(&line);
                    let mut corners = vec![random.below(old.corners.len())];
                    if random.below(3) == 0 {
                        let edges: Vec<_> = old.edges().collect();
                        corners = edges[random.below(edges.len())].to_vec();
                    }
                    if random.below(2) == 0 {
                        corners = old.behind_each_other(&corners, random.below(3));
                    }
                    let mut by = DVec3::ZERO;
                    for _ in 0..2 {
                        by[random.below(3)] = (random.below(9) as f64 - 4.0) * 0.25;
                    }
                    let mut expected = old.corners.clone();
                    corners.iter().for_each(|&i| expected[i] += by);
                    // What the map format makes of the same corners.
                    let points = expected
                        .iter()
                        .map(|p| format!(" at {} {} {}", p.x, p.y, p.z));
                    let points: String = points.collect();
                    let plain = parse(&format!("hull{points} texture a"));
                    let plain = plain.ok().map(|map| Solid::of(&map, 4).remove(0));
                    let is_whole = |solid: &Solid| {
                        let has = |p: &DVec3| solid.corners.iter().any(|other| near(p, other));
                        solid.corners.len() == expected.len() && expected.iter().all(has)
                    };
                    let shape = ShapeLine::new(&line).unwrap();
                    match moved(&shape, &old, &corners, by) {
                        Ok((shown, text)) => {
                            done += 1;
                            assert!(is_whole(&shown), "{line}\n{text}");
                            let new = solid(&text);
                            assert!(is_whole(&new), "{line}\n{text}");
                            assert_eq!(new.sides.len(), shown.sides.len(), "{line}\n{text}");
                            same_looks(&old, &shown, &new, &text);
                            line = text;
                        }
                        Err(why) => {
                            refused += 1;
                            let is_fine =
                                |solid: &Solid| is_whole(solid) && depth(solid) > 2.0 * THIN;
                            let is_fine = plain.as_ref().is_some_and(is_fine);
                            assert!(!is_fine, "{why}: {line}\n{corners:?} {by}");
                        }
                    }
                }
            }
            assert!(done > 100 && refused > 0, "{done} {refused}: {start}");
        }
    }

    /// How thick a shape is where it is thinnest.
    fn depth(solid: &Solid) -> f64 {
        let depths = solid.sides.iter().map(|side| {
            let normal = solid.normal(side);
            let on = solid.corners[side.corners[0]];
            let heights = solid.corners.iter().map(|p| normal.dot(on - p));
            heights.fold(0.0, f64::max)
        });
        depths.fold(f64::MAX, f64::min)
    }

    /// Whatever is left of a side has its texture.
    fn same_looks(old: &Solid, shown: &Solid, new: &Solid, text: &str) {
        for side in &shown.sides {
            let is_part = |other: &&Side| side.corners.iter().all(|i| other.corners.contains(i));
            let Some(before) = old.sides.iter().find(is_part) else {
                continue;
            };
            let normal = shown.normal(side);
            let ways = new.sides.iter();
            let same = ways.min_by(|a, b| {
                let off = |side: &Side| new.normal(side).distance(normal);
                off(a).total_cmp(&off(b))
            });
            let texture = |side: &Side| side.look.as_ref().unwrap().texture.clone();
            assert_eq!(texture(same.unwrap()), texture(before), "{text}");
        }
    }
}
