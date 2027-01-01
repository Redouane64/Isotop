// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A convex shape as its corners and sides, whatever statement made it: read from the
//! map, changed, and written as a `hull`.

use crate::aim::{NO_PAINT, brushes};
use crate::line::{ShapeLine, number, tidy};
use glam::{DVec3, DVec4, Vec3};
use map_api::hull::{MAX_POINTS, faces};
use map_api::{Brush, MAX_FACES, Map, Paint, paint_axes};
use std::f64::consts::PI;

/// Corners this close to a plane are on it, in metres.
pub const NEAR: f64 = 1e-4;
/// No part is thinner than this.
pub const THIN: f64 = 1e-3;
/// A `hull` can't tell the sides at a shorter edge apart, because its corners are rounded.
pub const SHORT: f64 = 5e-3;
/// How far a direction in the text may be from that of its side, in radians.
const NEAR_SIDE: f64 = PI / 180.0;
const AXES: [(&str, DVec3); 6] = [
    ("+x", DVec3::X),
    ("-x", DVec3::NEG_X),
    ("+y", DVec3::Y),
    ("-y", DVec3::NEG_Y),
    ("+z", DVec3::Z),
    ("-z", DVec3::NEG_Z),
];

pub const INSIDE: &str =
    "A corner would end up inside the shape or on one of its sides, and be lost.";
pub const FLAT: &str = "The shape would get flat, or thinner than 1 mm.";
pub const MANY_SIDES: &str = "The shape would have more than 32 sides.";
pub const OUTSIDE: &str = "The shape can't reach that far.";

#[derive(Clone)]
pub struct Solid {
    pub corners: Vec<DVec3>,
    pub sides: Vec<Side>,
}

#[derive(Clone)]
pub struct Side {
    /// Counter-clockwise, seen from outside, by their numbers in `Solid::corners`.
    pub corners: Vec<usize>,
    /// None if it looks as the text of the shape says.
    pub look: Option<Look>,
}

/// How a side of a map is painted.
#[derive(Clone)]
pub struct Look {
    pub texture: String,
    /// As in `map_api::Paint`.
    pub u: DVec4,
    pub v: DVec4,
    /// What the text of the shape calls it, if it can say something about it alone.
    pub word: Option<String>,
}

/// The points `p` where `normal.dot(p) == distance`.
#[derive(Clone, Copy)]
pub struct Plane {
    /// 1 long.
    pub normal: DVec3,
    pub distance: f64,
}

impl Plane {
    fn height(&self, p: DVec3) -> f64 {
        self.normal.dot(p) - self.distance
    }
}

impl Solid {
    /// Everything that a line of the map makes. A sphere or an arch is several. Nothing if it
    /// follows a path, because other shapes in its place wouldn't any more.
    pub fn of(map: &Map, line: usize) -> Vec<Self> {
        if map.followed_by(line).is_some() {
            return Vec::new();
        }
        let same = brushes(map).filter(|brush| brush.line == Some(line));
        same.map(|brush| Self::new(brush, &map.textures)).collect()
    }

    fn new(brush: &Brush, textures: &[String]) -> Self {
        let mut points: Vec<Vec3> = Vec::new();
        let sides = brush.faces().iter().map(|face| {
            let corners = face.corners().iter().map(|&corner| {
                let known = points.iter().position(|p| *p == corner);
                known.unwrap_or_else(|| {
                    points.push(corner);
                    points.len() - 1
                })
            });
            let Paint { texture, u, v } = face.paint;
            Side {
                corners: corners.collect(),
                look: Some(Look {
                    texture: textures[texture].clone(),
                    u: u.as_dvec4(),
                    v: v.as_dvec4(),
                    word: face.side.clone().map(Into::into),
                }),
            }
        });
        let sides = sides.collect();
        let corners = points.into_iter().map(tidy_near).collect();
        Self { corners, sides }
    }

    /// The parts behind a plane and in front of it. The new side of each is its last
    /// one. None if one of them would be nothing.
    pub fn cut(&self, plane: &Plane) -> Option<[Self; 2]> {
        let back = Plane {
            normal: -plane.normal,
            distance: -plane.distance,
        };
        Some([self.behind(plane)?, self.behind(&back)?])
    }

    /// Whether all of it is in front of a plane, if that does not cut it.
    pub fn is_in_front(&self, plane: &Plane) -> bool {
        let heights = self.corners.iter().map(|p| plane.height(*p));
        heights.sum::<f64>() > 0.0
    }

    fn behind(&self, plane: &Plane) -> Option<Self> {
        let heights: Vec<f64> = self.corners.iter().map(|p| plane.height(*p)).collect();
        if heights.iter().all(|h| *h < THIN) || heights.iter().all(|h| *h > -THIN) {
            return None;
        }
        let mut all = self.corners.clone();
        // Where an edge is cut. Both sides at the edge share it.
        let mut crossings: Vec<([usize; 2], usize)> = Vec::new();
        let mut sides = Vec::new();
        for side in &self.sides {
            let next = side.corners.iter().cycle().skip(1);
            let mut corners = Vec::new();
            for (&a, &b) in side.corners.iter().zip(next) {
                if heights[a] <= NEAR {
                    corners.push(a);
                }
                if heights[a].min(heights[b]) >= -NEAR || heights[a].max(heights[b]) <= NEAR {
                    continue;
                }
                let edge = [a.min(b), a.max(b)];
                if let Some((_, known)) = crossings.iter().find(|(other, _)| *other == edge) {
                    corners.push(*known);
                    continue;
                }
                let [low, high] = edge.map(|i| heights[i]);
                let [from, to] = edge.map(|i| self.corners[i]);
                corners.push(all.len());
                crossings.push((edge, all.len()));
                all.push(from.lerp(to, low / (low - high)));
            }
            // Otherwise it only touches the part.
            if side.corners.iter().any(|&i| heights[i] < -NEAR) && corners.len() > 2 {
                let look = side.look.clone();
                sides.push(Side { corners, look });
            }
        }
        let mut used: Vec<usize> = sides.iter().flat_map(|s| s.corners.clone()).collect();
        used.sort_unstable();
        used.dedup();
        let is_on = |i: usize| i >= heights.len() || heights[i] >= -NEAR;
        let on = used.iter().copied().filter(|&i| is_on(i)).collect();
        sides.push(Side {
            corners: around(&all, on, plane.normal),
            look: None,
        });
        for corner in sides.iter_mut().flat_map(|side| &mut side.corners) {
            *corner = used.binary_search(corner).ok()?;
        }
        let corners = used.into_iter().map(|i| all[i]).collect();
        Some(Self { corners, sides })
    }

    fn points(&self, side: &Side) -> impl Iterator<Item = DVec3> + Clone {
        side.corners.iter().map(|&i| self.corners[i])
    }

    /// The edges of a side, all the way around.
    pub fn side_edges(&self, side: &Side) -> impl Iterator<Item = [Vec3; 2]> {
        let points = self.points(side).map(|p| p.as_vec3());
        let next = points.clone().cycle().skip(1);
        points.zip(next).map(|(a, b)| [a, b])
    }

    /// Where a side looks, 1 long.
    pub fn normal(&self, side: &Side) -> DVec3 {
        let Some(first) = self.points(side).next() else {
            return DVec3::ZERO;
        };
        let points = self.points(side).map(|p| p - first);
        let next = points.clone().skip(1);
        let twice_area: DVec3 = points.zip(next).map(|(a, b)| a.cross(b)).sum();
        twice_area.normalize_or_zero()
    }

    /// The `hull` that takes the place of a shape, without its comment, or why there
    /// is none. Sides look as they did, as far as a `hull` can say that.
    pub fn line(&self, shape: &ShapeLine) -> Result<String, &'static str> {
        if self.corners.len() > MAX_POINTS {
            return Err("A part would have more than 32 corners, and a hull can't.");
        }
        let new = self.sides.iter().filter(|side| side.look.is_none());
        let new: Vec<usize> = new.flat_map(|side| side.corners.clone()).collect();
        let is_short = |side: &Side| {
            let next = side.corners.iter().cycle().skip(1);
            let mut edges = side.corners.iter().zip(next);
            edges.any(|(a, b)| {
                let is_new = new.contains(a) || new.contains(b);
                is_new && self.corners[*a].distance(self.corners[*b]) < SHORT
            })
        };
        if self.sides.iter().any(is_short) {
            return Err(
                "Too close to a corner of the shape. Cut right through it, or further off.",
            );
        }
        let corners = self.corners.iter().map(|p| few_digits(*p)).collect();
        let numbers: Vec<usize> = (0..self.corners.len()).collect();
        let (new, normals) = self
            .with_corners(corners, &numbers)
            .map_err(|_| "A part would be too thin, or have too many sides. Cut elsewhere.")?;
        Ok(shape.as_hull(&new.corner_words(), &new.side_words(shape, &normals)))
    }

    /// The shape that the map format makes of other corners, and where its sides look.
    /// Each has the look of the side that it comes from. `numbers` are the new ones of
    /// the old corners.
    pub fn with_corners(
        &self,
        corners: Vec<DVec3>,
        numbers: &[usize],
    ) -> Result<(Self, Vec<DVec3>), &'static str> {
        // As the map format reads them.
        let read: Vec<DVec3> = corners.iter().map(|p| p.as_vec3().as_dvec3()).collect();
        let faces = faces(&read);
        if faces.is_empty() {
            return Err(FLAT);
        }
        if faces.len() > MAX_FACES {
            return Err(MANY_SIDES);
        }
        let (mut sides, mut normals) = (Vec::new(), Vec::new());
        for (normal, outline) in &faces {
            let heights = read.iter().map(|p| normal.dot(p - outline[0]));
            if heights.fold(0.0, f64::min) > -THIN {
                return Err(FLAT);
            }
            let corners = outline.iter();
            let corners = corners.filter_map(|p| read.iter().position(|other| other == p));
            let corners: Vec<usize> = corners.collect();
            let look = self.nearest_side(&corners, *normal, numbers).look.clone();
            sides.push(Side { corners, look });
            normals.push(*normal);
        }
        let is_lost = |i| sides.iter().all(|side| !side.corners.contains(&i));
        if (0..corners.len()).any(is_lost) {
            return Err(INSIDE);
        }
        let outlines = faces.into_iter().map(|(_, outline)| {
            let corners = outline.into_iter().map(|p| p.as_vec3());
            (corners.collect(), NO_PAINT)
        });
        Brush::from_outlines(outlines.collect()).map_err(|_| OUTSIDE)?;
        Ok((Self { corners, sides }, normals))
    }

    /// The side that one with these corners comes from: that with most of them, or else
    /// the one that looks most the same way. `numbers` are the new ones of the corners.
    fn nearest_side(&self, corners: &[usize], normal: DVec3, numbers: &[usize]) -> &Side {
        let alike = |side: &Side| {
            let is_shared = |new: &&usize| side.corners.iter().any(|&i| numbers[i] == **new);
            let shared = corners.iter().filter(is_shared).count();
            (shared, self.normal(side).dot(normal))
        };
        let more = |a: &&Side, b: &&Side| {
            let (a, b) = (alike(a), alike(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        };
        let side = self.sides.iter().max_by(more);
        side.expect("a shape has sides")
    }

    /// What a side is called now, once for each part that it broke into. `normals` are
    /// those of `with_corners`.
    pub fn names_again(&self, word: &str, normals: &[DVec3]) -> Vec<String> {
        let sides = self.sides.iter().enumerate();
        let same = sides.filter(|(_, side)| side.word() == Some(word));
        let names = same.filter_map(|(i, _)| name_again(word, i, normals));
        names.collect()
    }

    /// What the text has to say about the corners.
    pub fn corner_words(&self) -> String {
        let corners = self.corners.iter().map(|p| {
            let [x, y, z] = p.to_array().map(number);
            format!("  at {x} {y} {z}")
        });
        corners.collect()
    }

    /// What the text has to say about single sides, which look the way of `normals`.
    pub fn side_words(&self, shape: &ShapeLine, normals: &[DVec3]) -> String {
        let mut text = String::new();
        for (i, side) in self.sides.iter().enumerate() {
            let Some(look) = &side.look else {
                continue;
            };
            let Some(name) = side_name(i, normals) else {
                continue;
            };
            if shape.texture() != Some(&look.texture) {
                text += &format!("  on {name} {}", look.texture);
            }
            let Some((tile, shift)) = self.lined_up(side, normals[i], look, shape) else {
                continue;
            };
            if let Some(tile) = tile {
                text += &format!("  tile-on {name} {}", number(tile));
            }
            if let Some([u, v]) = shift {
                text += &format!("  shift-on {name} {} {}", number(u), number(v));
            }
        }
        text
    }

    /// The size and the shift with which a side of a `hull` looks as before, if they
    /// are not those of the shape. None if it can't, or the texture just fits.
    fn lined_up(
        &self,
        side: &Side,
        normal: DVec3,
        look: &Look,
        shape: &ShapeLine,
    ) -> Option<(Option<f64>, Option<[f64; 2]>)> {
        let (right, down) = paint_axes(normal.as_vec3());
        let ways = [right.as_dvec3(), down.as_dvec3()];
        let along_side = |way: DVec3| way - normal * way.dot(normal);
        // How many copies there are in a metre.
        let (mut scales, mut sizes) = ([0.0; 2], [0.0; 2]);
        for (i, old) in [look.u, look.v].into_iter().enumerate() {
            let (old, way) = (along_side(old.truncate()), along_side(ways[i]));
            scales[i] = old.dot(way) / way.length_squared();
            let is_same = old.distance(way * scales[i]) < 1e-4 * scales[i];
            is_same.then_some(())?;
            let places = self.points(side).map(|p| p.dot(ways[i]));
            let ends = places.fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p), b.max(p)));
            sizes[i] = ends.1 - ends.0;
        }
        let tiles = scales.map(|scale| 1.0 / scale);
        let is_near = |[a, b]: [f64; 2], [c, d]: [f64; 2]| {
            (a - c).abs() < 2e-4 * c.abs() && (b - d).abs() < 2e-4 * d.abs()
        };
        let own = shape.tiles();
        if own.is_none() && is_near(tiles, sizes) {
            return None;
        }
        let mut tile = None;
        if !own.is_some_and(|own| is_near(tiles, own)) {
            is_near(tiles, [tiles[1], tiles[0]]).then_some(())?;
            tile = Some((tiles[0] * 1e5).round() / 1e5);
        }
        let old = shape.shift()?;
        let at = self.points(side).next()?;
        let mut shift = [look.u, look.v].map(|axis| axis.dot(at.extend(1.0)));
        for i in 0..2 {
            shift[i] -= ways[i].dot(at) * scales[i];
            // Whole copies change nothing.
            shift[i] -= (shift[i] - old[i]).round();
            shift[i] = (shift[i] * 1e4).round() / 1e4;
        }
        let is_moved = (0..2).any(|i| (shift[i] - old[i]).abs() > 2e-4);
        Some((tile, is_moved.then_some(shift)))
    }
}

impl Side {
    pub fn word(&self) -> Option<&str> {
        self.look.as_ref()?.word.as_deref()
    }
}

/// Corners in one plane, counter-clockwise, seen from where `normal` points to.
fn around(all: &[DVec3], mut corners: Vec<usize>, normal: DVec3) -> Vec<usize> {
    let sum: DVec3 = corners.iter().map(|&i| all[i]).sum();
    let middle = sum / corners.len().max(1) as f64;
    let right = normal.any_orthonormal_vector();
    let up = normal.cross(right);
    let angle = |i: usize| {
        let way = all[i] - middle;
        way.dot(up).atan2(way.dot(right))
    };
    corners.sort_by(|&a, &b| angle(a).total_cmp(&angle(b)));
    corners
}

/// What a `hull` calls one of its sides: the shortest name that is clearly nearer to it
/// than to any other. None if another looks almost exactly the same way.
fn side_name(side: usize, normals: &[DVec3]) -> Option<String> {
    let normal = normals[side];
    let others = normals.iter().enumerate().filter(|(i, _)| *i != side);
    let nearest = others.map(|(_, other)| other.distance(normal));
    let reach = (nearest.fold(f64::MAX, f64::min) / 3.0).min(NEAR_SIDE);
    let axis = AXES.iter().find(|(_, axis)| axis.distance(normal) < reach);
    if let Some((name, _)) = axis {
        return Some((*name).into());
    }
    let rounded = |digits: i32| {
        let scale = 10f64.powi(digits);
        (normal * scale).round() / scale
    };
    let is_clear = |way: &DVec3| way.normalize_or_zero().distance(normal) < reach;
    // As many digits as `number` writes.
    let way = (1..=6).map(rounded).find(is_clear)?;
    Some(way.to_array().map(number).join(","))
}

/// The word that a side has already, if that still means it and no other. Otherwise
/// another one.
fn name_again(word: &str, side: usize, normals: &[DVec3]) -> Option<String> {
    let axis = AXES.iter().find(|(name, _)| *name == word);
    let numbers: Option<Vec<f64>> = word.split(',').map(|n| n.parse().ok()).collect();
    let way = match (axis, numbers.as_deref()) {
        (Some((_, axis)), _) => *axis,
        (_, Some([x, y, z])) => DVec3::new(*x, *y, *z).normalize_or_zero(),
        _ => return side_name(side, normals),
    };
    let off = way.distance(normals[side]);
    let mut others = normals.iter().enumerate().filter(|(i, _)| *i != side);
    let is_clear =
        off < 2.0 * NEAR_SIDE && others.all(|(_, other)| other.distance(way) > 2.0 * off + NEAR);
    match is_clear {
        true => Some(word.into()),
        false => side_name(side, normals),
    }
}

/// A corner of the map as it was probably written.
pub fn tidy_near(p: Vec3) -> DVec3 {
    let exact = p.as_dvec3();
    DVec3::select(tidy(p).as_vec3().cmpeq(p), tidy(p), exact)
}

/// As few digits as keep sides flat. What is almost a number with four becomes that.
pub fn few_digits(p: DVec3) -> DVec3 {
    let short = (p * 1e4).round() / 1e4;
    let long = (p * 1e5).round() / 1e5;
    let is_same = (short - p).abs().cmple(DVec3::splat(2e-6) + p.abs() * 1e-7);
    DVec3::select(is_same, short, long)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::split::{Cut, cut};
    use map_api::Face;

    fn parse(lines: &[String]) -> Map {
        let text = format!("isotope-map 1\nspawn at 0 0 0\n{}\n", lines.join("\n"));
        map_text::parse(text.as_bytes()).unwrap_or_else(|e| panic!("{e}\n{text}"))
    }

    fn through(point: DVec3, normal: DVec3) -> Plane {
        let normal = normal.normalize();
        let distance = normal.dot(point);
        Plane { normal, distance }
    }

    fn parts(line: &str, plane: Plane) -> [Result<Vec<String>, &'static str>; 2] {
        let map = parse(&[line.into()]);
        let shape = ShapeLine::new(line).unwrap();
        let place = Cut {
            plane,
            straight: None,
        };
        [0, 1].map(|part| cut(&shape, &Solid::of(&map, 3), &place, Some(part)))
    }

    fn volume(map: &Map) -> f64 {
        let of_face = |face: &Face| {
            let p: Vec<DVec3> = face.corners().iter().map(|p| p.as_dvec3()).collect();
            let triangles = p[1..].windows(2);
            triangles.map(|t| p[0].dot(t[0].cross(t[1]))).sum::<f64>() / 6.0
        };
        let faces = brushes(map).flat_map(Brush::faces);
        faces.map(of_face).sum()
    }

    /// The same numbers at every run, from -1 to 1.
    struct Random(u64);

    impl Random {
        fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
            (self.0 >> 33) as f64 / (1u64 << 30) as f64 - 1.0
        }

        fn vector(&mut self) -> DVec3 {
            DVec3::new(self.next(), self.next(), self.next())
        }
    }

    const SHAPES: [&str; 12] = [
        "box min -2 -1 0.1  max 2 1.3 3  texture a",
        "box min -2 -1 0  max 2 1 3  texture a  turn 33 pitch 12 roll -70",
        "wedge min -1 -1 0  max 1 1 2  rises +x  texture a  tile 0.7",
        "wedge min 101.1 -1 0  max 102.3 1 2  drops -y  texture a  turn 45",
        "cylinder min -1 -1 0  max 1 1 2.5  texture a",
        "cylinder min -1 -2 0  max 1 2 2  texture a  along y  sides 7  top 0",
        "hull at 0 0 0  at 2 0 0.3  at 0 2 0  at 0.33333 0.2 2  at 1.5 1.5 1  texture a",
        "hull at 900.1 0 0  at 902 0 0.3  at 900 2 0  at 900.4 0.2 2  texture a",
        "sphere min -1 -1 -1  max 1 1 2  texture a",
        "arch min -3 -3 0  max 3 3 1  texture a  from 10 to 200  thickness 0.4",
        "arch min -3 -3 0  max 3 3 6  texture a  along y  from 0 to 180  thickness 0.4  sides 5",
        // Walls that look almost the same way.
        "hull at 1 0 0 at 0.9909 0.0086 0.9973 at 0.6235 0.7818 0 at 0.6235 0.7818 1 \
         at -0.2225 0.9749 0 at -0.2213 0.9687 0.9924 at -0.901 0.4339 0 at -0.8865 0.4619 1.0293 \
         at -0.901 -0.4339 0 at -0.901 -0.4339 1 at 0.6235 -0.7818 0 at 0.6235 -0.7818 1  texture a  \
         on 0.903,0.429,0.005 b  on 0.901,0.434,0 c  on 0.223,0.975,0 d  on 0.216,0.976,0.006 e",
    ];

    #[test]
    fn two_parts_fill_the_whole_and_no_more() {
        let mut random = Random(1);
        for line in SHAPES {
            let whole = parse(&[line.into()]);
            let mut count = 0;
            for _ in 0..300 {
                let brushes = &whole.brushes;
                let pick = (random.next().abs() * brushes.len() as f64) as usize;
                let (min, max) = brushes[pick.min(brushes.len() - 1)].bounds();
                let (min, max) = (min.as_dvec3(), max.as_dvec3());
                let at = (min + max) / 2.0 + random.vector() * (max - min) / 2.0;
                // Half of them as in a 2D view, through places on the grid.
                let plane = match random.next() > 0.0 {
                    true => through((at * 4.0).round() / 4.0, {
                        let way = (random.vector() * 8.0).round();
                        way.with_z(0.0) + DVec3::X * f64::from(way.truncate() == glam::DVec2::ZERO)
                    }),
                    false => through(at, random.vector()),
                };
                let [Ok(behind), Ok(front)] = parts(line, plane) else {
                    continue;
                };
                count += 1;
                let halves = [parse(&behind), parse(&front)];
                let sum: f64 = halves.iter().map(volume).sum();
                let off = (sum - volume(&whole)).abs();
                assert!(off < 1e-3, "{off}: {line}\n{behind:#?}\n{front:#?}");
                // A whole shape can reach over the plane by as much as a part is thin.
                let reach = if brushes.len() > 1 { THIN } else { 1e-4 };
                for (half, side) in halves.iter().zip([1.0, -1.0]) {
                    let faces = half.brushes.iter().flat_map(Brush::faces);
                    for corner in faces.flat_map(Face::corners) {
                        let height = plane.height(corner.as_dvec3()) * side;
                        assert!(
                            height < reach + 1e-4,
                            "{height}: {line}\n{behind:#?}\n{front:#?}"
                        );
                    }
                }
                // The corners at the cut are written the same way in both.
                let on_cut = |lines: &[String]| {
                    let shapes = lines.iter().map(|line| ShapeLine::new(line).unwrap());
                    let points: Vec<_> = shapes
                        .flat_map(|s| s.hull_points().collect::<Vec<_>>())
                        .collect();
                    let on = points.into_iter().filter(|p| plane.height(*p).abs() < 5e-5);
                    let mut on: Vec<_> = on.map(|p| p.to_array().map(number)).collect();
                    on.sort();
                    on.dedup();
                    on
                };
                assert_eq!(on_cut(&behind), on_cut(&front), "{line}");
            }
            assert!(count > 50, "only {count}: {line}");
        }
    }

    /// Checks that every old side has the texture that it had, also where it is.
    fn goes_on(line: &str, plane: Plane) {
        let old = parse(&[line.into()]);
        let shape = ShapeLine::new(line).unwrap();
        for part in parts(line, plane) {
            let part = part.unwrap();
            let new = parse(&part);
            let mut new_sides = 0;
            for face in new.brushes.iter().flat_map(Brush::faces) {
                let texture = &new.textures[face.paint.texture];
                let corners = face.corners();
                let is_on = |other: &&Face| {
                    let off = |p: &Vec3| other.plane.normal.dot(*p) - other.plane.distance;
                    corners.iter().all(|p| off(p).abs() < 1e-3)
                };
                let Some(before) = old.brushes[0].faces().iter().find(is_on) else {
                    assert_eq!(Some(texture.as_str()), shape.texture());
                    new_sides += 1;
                    continue;
                };
                assert_eq!(*texture, old.textures[before.paint.texture], "{part:?}");
                // A hull can't turn a picture that is seen from above or below.
                if line.contains("turn") && face.plane.normal.z.abs() > 0.5 {
                    continue;
                }
                let copies =
                    |paint: &Paint, p: Vec3| [paint.u, paint.v].map(|axis| axis.dot(p.extend(1.0)));
                let first = copies(&face.paint, corners[0]);
                let first_before = copies(&before.paint, corners[0]);
                for i in 0..2 {
                    let whole = (first[i] - first_before[i]).round();
                    for &p in corners {
                        let off = copies(&face.paint, p)[i] - copies(&before.paint, p)[i] - whole;
                        assert!(off.abs() < 1e-3, "{off}: {line}\n{part:#?}");
                    }
                }
            }
            assert_eq!(new_sides, 1);
        }
    }

    #[test]
    fn textures_go_on_across_a_cut() {
        for line in [
            "box min -2 -1 0  max 2 1 3  texture a  tile 0.7  shift 0.3 -0.2",
            "box min -2 -1 0  max 2 1 3  texture a  tile 3  tile-v 0.5",
            "wedge min -1.1 -1 0  max 0.9 1 2  rises +x  texture a",
            "wedge min -1 -1.3 0.1  max 1 1 1.4  drops -y  texture a  shift 0 0.5",
        ] {
            goes_on(line, through(DVec3::splat(0.1), DVec3::new(1.0, 0.7, 0.2)));
            goes_on(line, through(DVec3::splat(0.5), DVec3::new(-1.0, 0.0, 1.0)));
        }
    }

    #[test]
    fn single_sides_and_right_angles_go_on_across_a_cut() {
        for line in [
            "box min -2 -1 0  max 2 1 3  texture a  on +x b  on -z c  on +y d",
            "box min -2 -1 0  max 1.5 1 3  texture a  turn 90  shift 0.3 0",
            "wedge min -1.1 -1 0  max 1 1 2  rises +x  texture a  on slope b  on +x c  turn 180",
            "hull at 0 0 0  at 2 0 0  at 0 2 0  at 0 0 1  at 1 0 1  at 0 1 1  texture a  on +z b  \
             on 1,1,1 c  shift-on 1,1,1 0.4 0  \
             tile-on +z 0.3  shift-on -z 0.2 0.1  tile 3  tile-v 1",
            "box min -2 -1 0  max 1.5 1 3  texture a  fit  tile-on +x 0.7  tile-on -x 0.7  \
             tile-on +y 1  tile-on -y 1  tile-on -z 0.3  tile-on +z 0.3  on +x b",
        ] {
            goes_on(line, through(DVec3::splat(0.5), DVec3::new(1.0, 0.7, 0.2)));
            goes_on(line, through(DVec3::splat(0.4), DVec3::new(-1.0, 0.0, 1.0)));
        }
    }

    #[test]
    fn a_side_has_a_short_name_that_means_no_other() {
        let name = |ways: &[[f64; 3]]| {
            let ways: Vec<_> = ways.iter().map(|w| DVec3::from(*w).normalize()).collect();
            side_name(0, &ways).unwrap()
        };
        assert_eq!(name(&[[0.0, 0.0001, -1.0], [1.0, 0.0, 0.0]]), "-z");
        assert_eq!(name(&[[1.0, 0.0, 1.0], [1.0, 0.0, 0.0]]), "0.7,0,0.7");
        assert_eq!(name(&[[1.0, -2.0, 3.0]]), "0.27,-0.53,0.8");
        // Two sides that are almost one.
        assert_eq!(name(&[[1.0, 0.0, 0.01], [1.0, 0.0, 0.0]]), "1,0,0.01");
    }
}
