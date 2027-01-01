// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Finds faces that flicker. Where the faces of two shapes lie in the same plane,
//! none of them hides the other. Both are drawn, and which one shows at a pixel
//! changes with every step of the player.

use crate::pieces::{self, Cuts, TOUCH};
use crate::rays::Rays;
use glam::{Vec3, Vec4};
use map_api::{Brush, Face, Map, Paint};
use map_visibility::{Areas, Visibility, hides};
use std::collections::HashSet;

/// Smaller overlaps, in square metres, hardly show.
const MIN_AREA: f32 = 5e-4;
/// Narrower ones are only rounding.
const MIN_SIZE: f32 = 1e-3;
/// Pictures that are shifted by less than this part of them look the same.
const SAME_PLACE: f32 = 0.01;
/// How many pairs of faces are looked at.
const MAX_WORK: usize = 100_000_000;
/// The work for two faces that may overlap, compared to that for any two.
const FACE_WORK: usize = 1000;

/// Two shapes that never move, with faces in the same place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flicker {
    /// Indices into `Map::brushes`.
    pub brushes: [usize; 2],
    /// The middle of the largest part that can be seen.
    pub place: Vec3,
    /// In square metres.
    pub area: f32,
}

/// The faces that can be seen in the same place with different pictures, from the
/// largest. Two statements of the map come only once, with their largest overlap.
/// A map with very crowded shapes is not searched everywhere. `see_through` is as
/// for [`hides`], and `visibility` that of the map.
pub fn flickers(map: &Map, see_through: &[bool], visibility: &Visibility) -> Vec<Flicker> {
    let all = Rays::new(&map.brushes);
    let brushes = map.brushes.iter().enumerate();
    let solid: Vec<(usize, &Brush)> = brushes.filter(|(_, b)| hides(b, see_through)).collect();
    let rays = Rays::new(solid.iter().map(|(_, brush)| *brush));
    let seen = seen(map, visibility);
    let mut cuts = Cuts::default();
    let mut work = 0;
    let mut found = Vec::new();
    'search: for (i, first) in map.brushes.iter().enumerate() {
        if first.unseen {
            continue;
        }
        let (min, max) = first.bounds();
        let near = all.near(min - TOUCH, max + TOUCH);
        work += near.len();
        for j in near
            .into_iter()
            .filter(|j| *j > i && !map.brushes[*j].unseen)
        {
            for (a, b) in same_planes(first, &map.brushes[j], &mut work) {
                if work >= MAX_WORK {
                    break 'search;
                }
                work += FACE_WORK;
                let shared = shared(a, b);
                let normal = a.plane.normal;
                if pieces::area(&shared, normal) < MIN_AREA || same(&a.paint, &b.paint, &shared) {
                    continue;
                }
                let mut open = pieces::open_parts(&shared, normal, i, &solid, &rays, &mut cuts);
                open.retain(|part| {
                    let middle = part.iter().sum::<Vec3>() / part.len() as f32;
                    let area = visibility.area(middle + normal * TOUCH);
                    seen.is_none_or(|seen| area.is_some_and(|area| seen.has(area)))
                });
                let area = |part: &Vec<Vec3>| pieces::area(part, normal);
                let total = open.iter().map(area).sum();
                let largest = open.iter().max_by(|a, b| area(a).total_cmp(&area(b)));
                if let Some(part) = largest.filter(|_| total >= MIN_AREA) {
                    found.push(Flicker {
                        brushes: [i, j],
                        place: part.iter().sum::<Vec3>() / part.len() as f32,
                        area: total,
                    });
                }
            }
            if work >= MAX_WORK {
                break 'search;
            }
        }
    }
    found.sort_by(|a, b| b.area.total_cmp(&a.area));
    let mut known = HashSet::new();
    // Without a line, every shape stands for itself.
    let statement = |i: usize| map.brushes[i].line.ok_or(i);
    found.retain(|flicker| known.insert(flicker.brushes.map(statement)));
    found
}

/// The areas that can be seen on some way that starts at a spawn. `None` if one is
/// above everything, on a map that is only a floor, and sees it from outside.
fn seen(map: &Map, visibility: &Visibility) -> Option<Areas> {
    let mut seen = Areas::default();
    for spawn in &map.spawns {
        let area = visibility.area(spawn.position + Vec3::Z)?;
        seen = seen.or(visibility.visible(area));
    }
    loop {
        let reached = (0..visibility.areas()).filter(|&area| seen.has(area));
        let next = reached.fold(seen, |all, area| all.or(visibility.visible(area)));
        if next == seen {
            return Some(seen);
        }
        seen = next;
    }
}

/// Faces in about the same plane that face the same way and may overlap. Counts all
/// that it compares.
fn same_planes<'a>(
    a: &'a Brush,
    b: &'a Brush,
    work: &mut usize,
) -> impl Iterator<Item = (&'a Face, &'a Face)> + use<'a> {
    *work += a.faces().len() * b.faces().len();
    let pairs = a
        .faces()
        .iter()
        .flat_map(|a| b.faces().iter().map(move |b| (a, b)));
    pairs.filter(|(a, b)| {
        let is_parallel = a.plane.normal.dot(b.plane.normal) > 0.9999;
        is_parallel && (a.paint != b.paint) && {
            let ((low, high), (min, max)) =
                (pieces::bounds(a.corners()), pieces::bounds(b.corners()));
            let size = high.min(max) - low.max(min);
            // Those that only touch at an edge share a line, not an area.
            size.cmpgt(Vec3::splat(-TOUCH)).all()
                && size.to_array().iter().filter(|n| **n > MIN_SIZE).count() >= 2
        }
    })
}

/// The part of a face that another one covers too. Empty if they are too far apart
/// for flickering.
fn shared(a: &Face, b: &Face) -> Vec<Vec3> {
    let corners = b.corners();
    let next = corners.iter().cycle().skip(1);
    let sides = corners.iter().zip(next).map(|(&from, &to)| {
        let outward = (to - from).cross(b.plane.normal).normalize_or_zero();
        (outward, outward.dot(from))
    });
    let mut shared = pieces::inside(a.corners(), &sides.collect::<Vec<_>>());
    let is_far = |p: &Vec3| (b.plane.normal.dot(*p) - b.plane.distance).abs() >= TOUCH;
    if shared.iter().any(is_far) {
        shared.clear();
    }
    shared
}

/// Whether two paints show the same at each of these places, which are the corners
/// of a flat shape. Pictures repeat, so whole copies make no difference.
fn same(a: &Paint, b: &Paint, corners: &[Vec3]) -> bool {
    let is_same = |a: Vec4, b: Vec4| {
        let mut apart = corners.iter().map(|p| (a - b).dot(p.extend(1.0)));
        let copies = apart.clone().next().unwrap_or_default().round();
        apart.all(|n| (n - copies).abs() < SAME_PLACE)
    };
    a.texture == b.texture && is_same(a.u, b.u) && is_same(a.v, b.v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(shapes: &str) -> Vec<(Flicker, [Option<usize>; 2])> {
        let text = format!("isotope-map 1\nspawn at 0 0 0\nsky brightness 1\n{shapes}");
        let map = map_text::parse(text.as_bytes()).unwrap();
        let see_through: Vec<bool> = map.textures.iter().map(|name| name == "glass").collect();
        let visibility = Visibility::new(&map, &see_through);
        let found = flickers(&map, &see_through, &visibility).into_iter();
        let lines = |f: Flicker| (f, f.brushes.map(|i| map.brushes[i].line));
        found.map(lines).collect()
    }

    const FLOOR: &str = "box min -8 -8 -1 max 8 8 0 texture a\n";

    #[test]
    fn different_pictures_in_the_same_plane_flicker() {
        let found = find(&format!(
            "{FLOOR}box min 1 1 -1 max 3 2 0 texture b\nbox min 5 5 -0.5 max 6 6 0.001 texture b"
        ));
        let [(large, lines), (small, _)] = found[..] else {
            panic!("{found:?}");
        };
        // Both also share the lower side of the floor, but that is no larger.
        assert!((large.area - 2.0).abs() < 1e-3, "{large:?}");
        assert!(
            (large.place - Vec3::new(2.0, 1.5, 0.0))
                .with_z(0.0)
                .length()
                < 1e-3
        );
        assert_eq!(lines, [Some(4), Some(5)]);
        assert!((small.area - 1.0).abs() < 1e-3, "{small:?}");
        let turned = find(&format!(
            "{FLOOR}box min 1 1 -0.5 max 3 2 0 texture a turn 90"
        ));
        assert_eq!(turned.len(), 1);
    }

    #[test]
    fn curves_and_free_shapes_count_too() {
        let arch =
            "arch min -2 0 0 max 2 1 2 texture a along y from 0 to 180 thickness 0.3 sides 8\n";
        let found = find(&format!(
            "{FLOOR}{arch}box min -3 0 1.8 max 3 1 3 texture b"
        ));
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].1, [Some(5), Some(6)]);
        let hull = "hull at 1 1 -1 at 3 1 0 at 1 3 0 at 1 1 0 texture b";
        assert_eq!(find(&format!("{FLOOR}{hull}")).len(), 1);
    }

    #[test]
    fn what_looks_right_is_no_mistake() {
        for shape in [
            // Side by side, above, back to back, and only just higher.
            "box min 8 -8 -1 max 9 8 0 texture b",
            "box min 1 1 0 max 2 2 1 texture b",
            "box min 1 1 -0.5 max 2 2 0.01 texture b",
            // The same picture, also a whole copy of it further.
            "box min 1 1 -0.5 max 2 2 0 texture a",
            "box min 1 1 -0.5 max 2 2 0 texture a shift 1 -2",
            // Too small to see.
            "box min 1 1 -0.5 max 1.02 1.02 0 texture b",
            // Something stands on it.
            "box min 1 1 -0.5 max 2 2 0 texture b\nbox min 0 0 0 max 3 3 1 texture a",
            // It moves.
            "box min 1 1 -0.5 max 2 2 0 texture b entity door\nentity door name door",
        ] {
            let found = find(&format!("{FLOOR}{shape}"));
            assert!(found.is_empty(), "{shape}: {found:?}");
        }
    }

    /// Walls often end in the same plane outside, where nobody gets.
    #[test]
    fn the_outside_of_a_closed_map_does_not_matter() {
        let room = "box min -4 -4 -1 max 4 4 0 texture a\nbox min -4 -4 3 max 4 4 4 texture a\n\
            box min -4 -4 -1 max -3 4 4 texture b\nbox min 3 -4 -1 max 4 4 4 texture b\n\
            box min -4 -4 -1 max 4 -3 4 texture c\nbox min -4 3 -1 max 4 4 4 texture c";
        // Something further out, so that there is an outside.
        let room = format!("{room}\nbox min 9 9 9 max 10 10 10 texture a");
        assert_eq!(find(&room), []);
        let open = room.replace("box min -4 -4 3 max 4 4 4 texture a\n", "");
        assert!(!find(&open).is_empty());
    }

    #[test]
    fn every_pair_of_faces_is_work() {
        let round = "cylinder min 0 0 0 max 1 1 1 sides 30 texture a\n";
        let text = format!("isotope-map 1\nspawn at 0 0 0\n{round}{round}");
        let map = map_text::parse(text.as_bytes()).unwrap();
        let mut work = 0;
        let pairs = same_planes(&map.brushes[0], &map.brushes[1], &mut work);
        assert_eq!(pairs.count(), 0);
        assert_eq!(work, 32 * 32);
    }

    #[test]
    fn a_crowded_map_does_not_take_forever() {
        let shapes: String = (1..map_api::MAX_BRUSHES)
            .map(|i| format!("box min -1 -1 -1 max 1 1 1 texture t{}\n", i % 200))
            .collect();
        assert!(!find(&format!("{FLOOR}{shapes}")).is_empty());
    }
}
