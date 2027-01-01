// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The rows that only paths have: the place and the radius of their points, which count
//! from 1 there.

use super::sheet::Cell;
use map_api::Map;
use paths::Point;
use shape_tools::ShapeLine;
use shape_tools::path::{Bend, bent, path_line, tidy};
use std::iter;
use world::{Allows, Meaning, Property, Role, Value, parse_vector};

pub const POINTS: &str = "Points";
/// Of a path without a chosen point. The others can be chosen in a view.
const MAX_POINTS: usize = 32;

/// Those of the chosen point, or else of all.
pub fn rows(text: &str, chosen: Option<usize>) -> Vec<Cell> {
    let Some(path) = path_line(text) else {
        return Vec::new();
    };
    let points = path.path_points();
    let has_bend = |i| path.is_closed() || (i > 0 && i + 1 < points.len());
    let wanted = (0..points.len()).filter(|i| chosen.is_none_or(|chosen| chosen == *i));
    let of_point = |i: usize| {
        let [place, radius] = of_point(i + 1, points[i]);
        let radius = (has_bend(i) || radius.value.is_some()).then_some(radius);
        iter::once(place).chain(radius)
    };
    wanted.take(MAX_POINTS).flat_map(of_point).collect()
}

fn of_point(number: usize, point: Point) -> [Cell; 2] {
    let property = |name: &str, description: &str, default, meaning| Property {
        name: format!("{name} {number}"),
        description: description.into(),
        default,
        role: Role::Setting,
        shared: false,
        allows: Allows {
            unit: Some("m".into()),
            meaning,
            ..Allows::default()
        },
    };
    let place = property(
        "point",
        "Where this point is. The path cuts the corner there.",
        Value::Vector(point.place),
        Some(Meaning::Place),
    );
    let radius = property(
        "radius",
        "Of the round bend at this point. Without it, the bend is as large as fits, which the row calls largest.",
        Value::Number(1.0),
        None,
    );
    [
        Cell {
            value: Some(written(point)),
            is_required: true,
            ..Cell::new(place, POINTS)
        },
        Cell {
            value: point.radius.map(|radius| radius.to_string()),
            automatic: Some("largest".into()),
            ..Cell::new(radius, POINTS)
        },
    ]
}

fn written(point: Point) -> String {
    let place = tidy(point.place).to_array();
    place.map(|n| n.to_string()).join(" ")
}

/// Whether a row is the one with the radius, and the point that it is about, from 0.
fn meant<'a>(line: &'a str, name: &str) -> Option<(ShapeLine<'a>, bool, usize)> {
    let (what, number) = name.split_once(' ')?;
    let point = number.parse::<usize>().ok()?.checked_sub(1)?;
    let is_radius = match what {
        "point" => false,
        "radius" => true,
        _ => return None,
    };
    Some((path_line(line)?, is_radius, point))
}

/// What a line says for the row with this name. None if that is no row of a point.
pub fn read(line: &str, name: &str) -> Option<Option<String>> {
    let (path, is_radius, point) = meant(line, name)?;
    let point = path.path_points().get(point).copied();
    Some(point.and_then(|point| match is_radius {
        true => point.radius.map(|radius| radius.to_string()),
        false => Some(written(point)),
    }))
}

/// The line with another value there.
pub fn with(line: &str, name: &str, value: Option<&str>) -> Option<Result<String, String>> {
    let (_, is_radius, point) = meant(line, name)?;
    let bend = match (is_radius, value) {
        (true, None) => Some(Bend::Radius {
            point,
            radius: None,
        }),
        (true, Some(text)) => text.trim().parse().ok().map(|radius| Bend::Radius {
            point,
            radius: Some(radius),
        }),
        (false, value) => value.and_then(parse_vector).map(|to| Bend::Move {
            point,
            to: tidy(to),
        }),
    };
    let bend = bend.ok_or_else(|| format!("{name} needs finite numbers"));
    Some(bend.and_then(|bend| bent(line, bend)))
}

/// How long the path on a line is, such as `12.5 m`.
pub fn length(map: &Map, line: usize) -> Option<String> {
    let path = map.paths.iter().find(|path| path.line == Some(line))?;
    Some(meters(path.path.length()))
}

pub fn meters(length: f64) -> String {
    format!("{} m", (length * 10.0).round() / 10.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = "path rails at 0 0 0 at 9 0 0.1 radius 2 at 9 9 0 # up";

    #[test]
    fn rows_of_points_read_and_write_their_part_of_the_line() {
        let names = |chosen| -> Vec<String> {
            let rows = rows(LINE, chosen).into_iter();
            rows.map(|cell| cell.property.name).collect()
        };
        assert_eq!(names(None), ["point 1", "point 2", "radius 2", "point 3"]);
        assert_eq!(names(Some(1)), ["point 2", "radius 2"]);
        assert_eq!(read(LINE, "point 2"), Some(Some("9 0 0.1".into())));
        assert_eq!(read(LINE, "radius 2"), Some(Some("2".into())));
        assert_eq!(read(LINE, "radius 3"), Some(None));
        assert_eq!(read(LINE, "closed"), None);

        let new = with(LINE, "point 3", Some("9 7.5 0")).unwrap();
        assert_eq!(new.unwrap(), LINE.replace("9 9 0", "9 7.5 0"));
        let new = with(LINE, "radius 2", None).unwrap();
        assert_eq!(new.unwrap(), LINE.replace(" radius 2", ""));
        let large = with(LINE, "radius 2", Some("50")).unwrap();
        assert!(large.unwrap_err().contains("use a radius of at most"));
        assert!(with(LINE, "point 9", Some("1 2 3")).unwrap().is_err());
    }
}
