// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Turns shapes around the vertical axis, and player starts. If it is by 90 degrees, the
//! numbers of a shape are swapped where that gives the same shape, so that they stay easy
//! to read.

use crate::line::{Edit, ShapeLine, number};
use glam::{DVec2, DVec3};

impl ShapeLine<'_> {
    /// Turns the shape to the left or to the right, seen from above. It stays as far
    /// off the grid as it was. None if something in the line is no number, or it
    /// follows a path.
    pub fn turned(&self, to_left: bool, grid: f32) -> Option<String> {
        if self.follows_path() {
            return None;
        }
        let has_sides = self.kind != "model";
        let edits = if self.is_turned() || !has_sides || !self.can_swap(to_left)? {
            let turn = within_a_circle([self.number("turn", 0.0)? + quarter(to_left)]);
            self.set("turn", &number(turn[0]))
        } else {
            let mut edits = self.with_swapped_sides(to_left, grid)?;
            edits.extend(self.with_other_directions(to_left)?);
            edits
        };
        Some(self.replaced(edits))
    }

    /// In degrees to the left, seen from above. None for what has no such angle.
    pub fn angle(&self) -> Option<f64> {
        self.number(self.name_of_angle()?, 0.0)
    }

    pub fn with_angle(&self, angle: f64) -> String {
        let name = self.name_of_angle().into_iter();
        self.replaced(
            name.flat_map(|name| self.set(name, &number(angle)))
                .collect(),
        )
    }

    fn name_of_angle(&self) -> Option<&'static str> {
        match self.kind {
            "spawn" => Some("facing"),
            "box" | "wedge" | "cylinder" | "arch" | "sphere" | "model" => Some("turn"),
            _ => None,
        }
    }

    pub fn along(&self) -> &str {
        self.value("along").unwrap_or("z")
    }

    /// Whether what lies along X or Y then has its right side on the left, as the map
    /// format looks at it.
    fn is_mirrored(&self, to_left: bool) -> bool {
        match self.kind {
            "arch" => (self.along() == "x") == to_left,
            _ => (self.along() == "x") != to_left,
        }
    }

    /// Whether other numbers, and other directions, can say the same.
    pub fn can_swap(&self, to_left: bool) -> Option<bool> {
        let sides = self.number("sides", 12.0)?;
        Some(match self.kind {
            "sphere" => sides % 4.0 == 0.0,
            "cylinder" if self.along() == "z" => sides % 4.0 == 0.0,
            "cylinder" if self.is_mirrored(to_left) => {
                sides % 2.0 == 0.0 && self.number("top", 1.0)? == 1.0
            }
            _ => true,
        })
    }

    fn with_swapped_sides(&self, to_left: bool, grid: f32) -> Option<Vec<Edit>> {
        let is_hull = self.kind == "hull";
        let (min, max) = match is_hull {
            true => {
                let points = self.hull_points().map(|p| (p, p));
                points.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?
            }
            false => self.corners()?,
        };
        let size = (max - min).truncate();
        // From one corner to where it is if the middle stays. Turning it four times
        // must bring it back, so small errors must not decide which way this rounds.
        let grid = (f64::from(grid) * 1e4).round() / 1e4;
        let steps = (size.x - size.y) / 2.0 / grid;
        let shift = ((steps * 1e6).round() / 1e6).round() * grid;
        let corner = min.truncate() + DVec2::new(shift, -shift);
        if !is_hull {
            let end = corner + DVec2::new(size.y, size.x);
            return Some(self.with_corners(corner.extend(min.z), end.extend(max.z)));
        }
        Some(self.with_hull_points(|p| {
            let DVec3 { x, y, z } = p - min;
            let new = match to_left {
                true => DVec2::new(size.y - y, x),
                false => DVec2::new(y, size.x - x),
            };
            (corner + new).extend(min.z + z)
        }))
    }

    /// Which way it rises or lies, and where a curve starts and ends.
    pub fn with_other_directions(&self, to_left: bool) -> Option<Vec<Edit>> {
        let next = |way: &str| {
            const WAYS: [&str; 4] = ["+x", "+y", "-x", "-y"];
            if let [x, y, z] = way.split(',').collect::<Vec<_>>()[..] {
                return Some(match to_left {
                    true => format!("{},{x},{z}", negated(y)?),
                    false => format!("{y},{},{z}", negated(x)?),
                });
            }
            let i = WAYS.iter().position(|other| *other == way)?;
            Some(WAYS[(if to_left { i + 1 } else { i + 3 }) % 4].into())
        };
        let mut edits = self.with_side_names(next);
        for name in ["rises", "drops"] {
            if let Some(way) = self.value(name) {
                edits.extend(self.set(name, &next(way)?));
            }
        }
        let along = self.along();
        if self.kind == "arch" {
            let (from, to) = (self.number("from", 0.0)?, self.number("to", 0.0)?);
            let ends = match along {
                "z" => [from, to].map(|angle| angle + quarter(to_left)),
                _ if self.is_mirrored(to_left) => [180.0 - to, 180.0 - from],
                _ => [from, to],
            };
            let [from, to] = within_a_circle(ends);
            edits.extend(self.set("from", &number(from)));
            edits.extend(self.set("to", &number(to)));
        }
        if let Some(other) = match along {
            "x" => Some("y"),
            "y" => Some("x"),
            _ => None,
        } {
            edits.extend(self.set("along", other));
        }
        if self.kind == "ladder" {
            let facing = self.number("facing", 0.0)? + quarter(to_left);
            let [facing] = within_a_circle([facing]);
            edits.extend(self.set("facing", &number(facing)));
        }
        for [x, y, _] in self.ways() {
            let [old_x, old_y] = [x, y].map(|place| &self.text[place.clone()]);
            let (new_x, new_y) = match to_left {
                true => (negated(old_y)?, old_x.into()),
                false => (old_y.into(), negated(old_x)?),
            };
            edits.extend([(x.clone(), new_x), (y.clone(), new_y)]);
        }
        Some(edits)
    }
}

fn quarter(to_left: bool) -> f64 {
    if to_left { 90.0 } else { -90.0 }
}

/// With all of its digits. None if it is no number.
fn negated(number: &str) -> Option<String> {
    if number.parse::<f64>().ok()? == 0.0 {
        return Some(number.into());
    }
    Some(match number.strip_prefix('-') {
        Some(rest) => rest.into(),
        None => format!("-{}", number.trim_start_matches('+')),
    })
}

/// The same angles, which a map can have only from -360 to 360.
pub fn within_a_circle<const N: usize>(angles: [f64; N]) -> [f64; N] {
    let by = if angles.iter().any(|angle| *angle >= 360.0) {
        -360.0
    } else if angles.iter().any(|angle| *angle <= -360.0) {
        360.0
    } else {
        0.0
    };
    angles.map(|angle| angle + by)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aim::brushes;
    use glam::Vec3;

    fn turned(text: &str, to_left: bool) -> String {
        let shape = ShapeLine::new(text).unwrap();
        shape.turned(to_left, 0.5).unwrap()
    }

    /// Every corner that the map format makes of a line.
    fn corners(line: &str) -> Vec<Vec3> {
        let text = format!("isotope-map 1\nspawn at 0 0 0\n{line}\n");
        let map = map_text::parse(text.as_bytes()).expect(line);
        let faces = brushes(&map).flat_map(|brush| brush.faces());
        faces.flat_map(|face| face.corners().to_vec()).collect()
    }

    fn middle(corners: &[Vec3]) -> Vec3 {
        let min = corners.iter().copied().reduce(Vec3::min).unwrap();
        let max = corners.iter().copied().reduce(Vec3::max).unwrap();
        (min + max) / 2.0
    }

    /// Whether the new line is the same shape, turned and moved.
    fn check(old: &str, to_left: bool) -> String {
        let new = turned(old, to_left);
        let (before, after) = (corners(old), corners(&new));
        let (from, to) = (middle(&before), middle(&after));
        assert_eq!(before.len(), after.len(), "{new}");
        for p in before {
            let p = p - from;
            let p = match to_left {
                true => Vec3::new(-p.y, p.x, p.z),
                false => Vec3::new(p.y, -p.x, p.z),
            };
            let is_there = after.iter().any(|q| q.abs_diff_eq(to + p, 0.002));
            assert!(is_there, "{old} became {new}, without {}", to + p);
        }
        new
    }

    #[test]
    fn every_shape_turns_as_a_whole() {
        const BOX: &str = "min 1 2 0 max 5 3 2 texture a";
        let mut lines = vec![
            format!("box {BOX}"),
            format!("box {BOX} turn 20 pitch 30 roll 5"),
            format!("box {BOX} turn 300"),
            format!("box {BOX} turn -300"),
            "hull at 0 0 0 at 2 0 0 at 0 1 0 at 0.3 0.3 3 at 1 1 1 texture a".into(),
        ];
        for way in ["+x", "-x", "+y", "-y"] {
            lines.push(format!("wedge {BOX} rises {way}"));
            lines.push(format!("wedge {BOX} drops {way}"));
        }
        for sides in 3..=12 {
            lines.push(format!("sphere {BOX} sides {sides}"));
            for along in ["x", "y", "z"] {
                for top in ["", "top 0.5"] {
                    lines.push(format!("cylinder {BOX} sides {sides} along {along} {top}"));
                }
            }
        }
        for along in ["x", "y", "z"] {
            for ends in ["from 0 to 360", "from -360 to -250", "from 200 to 360"] {
                lines.push(format!("arch {BOX} along {along} {ends} thickness 0.2"));
            }
        }
        for line in &lines {
            for to_left in [true, false] {
                let mut new = line.clone();
                for _ in 0..4 {
                    new = check(&new, to_left);
                }
                let (old, new) = (corners(line), corners(&new));
                let is_near = middle(&old).abs_diff_eq(middle(&new), 0.002);
                assert!(is_near, "{line} went away");
            }
        }
    }

    #[test]
    fn only_shapes_with_a_box_and_player_starts_have_an_angle() {
        for (old, angle, new) in [
            (
                "box min 0 0 0 max 1 1 1 texture turn # a",
                0.0,
                "box min 0 0 0 max 1 1 1 texture turn  turn -12.5 # a",
            ),
            (
                "arch min 0 0 0 max 1 1 1 turn 5 texture a",
                5.0,
                "arch min 0 0 0 max 1 1 1 turn -12.5 texture a",
            ),
            ("spawn at 0 0 0", 0.0, "spawn at 0 0 0  facing -12.5"),
            (
                "model turn at 0 0 0",
                0.0,
                "model turn at 0 0 0  turn -12.5",
            ),
        ] {
            let shape = ShapeLine::new(old).unwrap();
            assert_eq!(shape.angle(), Some(angle));
            assert_eq!(shape.with_angle(-12.5), new);
        }
        for other in [
            "hull at 0 0 0 at 1 1 1 texture a",
            "ladder min 0 0 0 max 1 1 1 facing 90",
            "light at 0 0 0",
            "entity turn name facing",
        ] {
            assert_eq!(ShapeLine::new(other).unwrap().angle(), None);
        }
    }

    #[test]
    fn numbers_are_swapped_where_that_is_enough() {
        for (old, left, right) in [
            (
                "box min 0 0 0  max 2 1 3.0  texture a fit # wide",
                "box min 0.5 -0.5 0  max 1.5 1.5 3.0  texture a fit # wide",
                "box min 0.5 -0.5 0  max 1.5 1.5 3.0  texture a fit # wide",
            ),
            (
                "box min 0 0 0 max 1 1 1 texture a on +x b on -y c on +z d",
                "box min 0 0 0 max 1 1 1 texture a on +y b on +x c on +z d",
                "box min 0 0 0 max 1 1 1 texture a on -y b on -x c on +z d",
            ),
            (
                "box min 0 0 0 max 1 1 1 texture a tile-on +x 3 shift-on -y 0 1 tile-on +z 4",
                "box min 0 0 0 max 1 1 1 texture a tile-on +y 3 shift-on +x 0 1 tile-on +z 4",
                "box min 0 0 0 max 1 1 1 texture a tile-on -y 3 shift-on -x 0 1 tile-on +z 4",
            ),
            (
                "hull at 0 0 0 at 1 0 0 at 0 1 0 at 0 0 1 texture a on +1,.5,0 b tile-on -x 3",
                "hull at 1 0 0 at 1 1 0 at 0 0 0 at 1 0 1 texture a on -.5,+1,0 b tile-on -y 3",
                "hull at 0 1 0 at 0 0 0 at 1 1 0 at 0 1 1 texture a on .5,-1,0 b tile-on +y 3",
            ),
            // It stays on the grid, though its middle was not.
            (
                "wedge min 0 0 0 max 1.5 1 1 rises +x texture a",
                "wedge min 0.5 -0.5 0 max 1.5 1 1 rises +y texture a",
                "wedge min 0.5 -0.5 0 max 1.5 1 1 rises -y texture a",
            ),
            (
                "cylinder min 0 0 0 max 1 1 1 along x top 0 texture a # cone",
                "cylinder min 0 0 0 max 1 1 1 along y top 0 texture a # cone",
                "cylinder min 0 0 0 max 1 1 1 along x top 0 texture a  turn -90 # cone",
            ),
            (
                "arch min 0 0 0 max 1 1 1 from 0 to 180 thickness 0.1 texture a",
                "arch min 0 0 0 max 1 1 1 from 90 to 270 thickness 0.1 texture a",
                "arch min 0 0 0 max 1 1 1 from -90 to 90 thickness 0.1 texture a",
            ),
            (
                "ladder min 0 0 0 max 2 1 3 facing 270 # up",
                "ladder min 0.5 -0.5 0 max 1.5 1.5 3 facing 0 # up",
                "ladder min 0.5 -0.5 0 max 1.5 1.5 3 facing 180 # up",
            ),
            (
                "water min 0 0 0 max 1 1 1 current 1.50 -0.25 2 texture current",
                "water min 0 0 0 max 1 1 1 current 0.25 1.50 2 texture current",
                "water min 0 0 0 max 1 1 1 current -0.25 -1.50 2 texture current",
            ),
            (
                "force min 0 0 0 max 1 1 1 push 1 0 2 throw 0 -3 9 carry +2 0.5 0 gravity 0",
                "force min 0 0 0 max 1 1 1 push 0 1 2 throw 3 0 9 carry -0.5 +2 0 gravity 0",
                "force min 0 0 0 max 1 1 1 push 0 -1 2 throw -3 0 9 carry 0.5 -2 0 gravity 0",
            ),
            (
                "box min 0 0 0 max 2 1 1 texture turn turn 270 entity \"turn 1\"",
                "box min 0 0 0 max 2 1 1 texture turn turn 0 entity \"turn 1\"",
                "box min 0 0 0 max 2 1 1 texture turn turn 180 entity \"turn 1\"",
            ),
        ] {
            assert_eq!(turned(old, true), left);
            assert_eq!(turned(old, false), right);
        }
    }
}
