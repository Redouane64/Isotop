// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Changes the points of a path, for the window and for commands. Points count from 0
//! here, and from 1 in messages, as those of `paths::Error` do.

use crate::group::{Kind, kind};
pub use crate::line::tidy;
use crate::line::{ShapeLine, number};
use glam::{DVec3, Vec3};
use map_api::Map;
use paths::{Path, Point};
use std::collections::{BTreeMap, BTreeSet};
use world::EntityTypes;

/// What happens to a path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bend {
    Move {
        point: usize,
        to: DVec3,
    },
    /// Without a radius, the bend is as large as fits.
    Radius {
        point: usize,
        radius: Option<f64>,
    },
    /// The new one gets this number.
    Add {
        point: usize,
        at: DVec3,
    },
    Remove {
        point: usize,
    },
}

/// The line of a path after a change, or why that makes no path.
pub fn bent(text: &str, bend: Bend) -> Result<String, String> {
    let shape = path_line(text).ok_or("this is no path")?;
    let count = shape.path_points().len();
    let (point, most) = match bend {
        Bend::Move { point, .. } | Bend::Radius { point, .. } | Bend::Remove { point } => {
            (point, count)
        }
        Bend::Add { point, .. } => (point, count + 1),
    };
    if point >= most {
        let point = point + 1;
        return Err(format!("there is no point {point}, the path has {count}"));
    }
    let new = match bend {
        Bend::Move { point, to } => shape.with_point_at(point, to),
        Bend::Radius { point, radius } => shape.with_radius_at(point, radius),
        Bend::Add { point, at } => shape.with_new_point(point, at),
        Bend::Remove { point } => shape.without_point(point),
    };
    let changed = path_line(&new).ok_or("this needs finite numbers")?;
    let path = Path::new(&changed.path_points(), changed.is_closed());
    path.map_err(|error| why(&error))?;
    Ok(new)
}

/// What is wrong with a path, and what to do about it.
pub fn why(error: &paths::Error) -> String {
    format!("{error}: {}", error.fix())
}

/// The line of a new path.
pub fn path_text(name: &str, points: &[Vec3], is_closed: bool) -> String {
    let mut text = format!("path {name}");
    for point in points {
        text += "  at ";
        text += &tidy(*point).to_array().map(number).join(" ");
    }
    text + if is_closed { "  closed" } else { "" }
}

pub fn path_line(text: &str) -> Option<ShapeLine<'_>> {
    ShapeLine::new(text).filter(|shape| shape.kind == "path")
}

/// Where a new point goes that is clicked at a place on the curve: its number, and where it
/// is on the straight way between its neighbors, so that the path hardly changes.
pub fn new_point(path: &Path, clicked: Vec3) -> (usize, DVec3) {
    let points = path.points();
    let next = points.iter().cycle().skip(1);
    let ways = points.iter().zip(next).enumerate();
    let ways = ways.take(points.len() - usize::from(!path.is_closed()));
    let on_way = ways.map(|(i, (a, b))| {
        let way = b.place - a.place;
        let share = (clicked - a.place).dot(way) / way.length_squared();
        // Not at another point.
        (i + 1, a.place + way * share.clamp(0.05, 0.95))
    });
    let nearest = on_way.min_by(|(_, a), (_, b)| {
        let [a, b] = [a, b].map(|at| at.distance_squared(clicked));
        a.total_cmp(&b)
    });
    nearest.map_or((0, DVec3::ZERO), |(point, at)| (point, tidy(at)))
}

/// What lines say after the path on this line got another name. What follows it does so by
/// the new one, and so do entities that name it, such as trains.
pub fn renamed_path(
    (map, text): (&Map, &str),
    line: usize,
    new: &str,
    types: &EntityTypes,
) -> Result<BTreeMap<usize, String>, String> {
    if map
        .paths
        .iter()
        .any(|other| other.name == new && other.line != Some(line))
    {
        return Err(format!("another path has the name {new:?}"));
    }
    let texts: Vec<&str> = text.lines().collect();
    let lines = with_followers(map, &BTreeSet::from([line]));
    let changed = lines.into_iter().filter_map(|line| {
        let shape = ShapeLine::new(texts.get(line.checked_sub(1)?)?)?;
        Some((line, shape.with_path_name(new)))
    });
    let mut changed: BTreeMap<usize, String> = changed.collect();
    let mut naming = BTreeMap::<usize, Vec<(usize, String)>>::new();
    let named = map.paths.iter().find(|path| path.line == Some(line));
    for (line, property) in named
        .iter()
        .flat_map(|named| naming_path(map, &named.name, types))
    {
        let values = naming.entry(line).or_default();
        values.push((property, new.to_owned()));
    }
    for (line, values) in naming {
        if let Some(shape) = texts.get(line - 1).and_then(|text| ShapeLine::new(text)) {
            changed.insert(line, shape.with_values(values));
        }
    }
    Ok(changed)
}

/// The lines of entities that name a path, with the number of the property that does.
fn naming_path<'a>(
    map: &'a Map,
    path: &'a str,
    types: &'a EntityTypes,
) -> impl Iterator<Item = (usize, usize)> + 'a {
    map.entities.iter().flat_map(move |entity| {
        let properties = entity.properties.iter().enumerate();
        let naming = properties.filter(move |(_, (name, value))| {
            value == path && matches!(kind(types, &entity.type_name, name), Some(Kind::Path))
        });
        naming.filter_map(|(i, _)| Some((entity.line?, i)))
    })
}

/// These lines, and everything that follows a path on one of them.
pub fn with_followers(map: &Map, lines: &BTreeSet<usize>) -> BTreeSet<usize> {
    let followers = map.followers.iter().filter(|follower| {
        let path = map.paths[follower.path].line;
        path.is_some_and(|line| lines.contains(&line))
    });
    let followers = followers.filter_map(|follower| follower.line);
    followers.chain(lines.iter().copied()).collect()
}

/// A name that no path of the map has.
pub fn new_path_name(map: &Map) -> String {
    let mut names = (1..).map(|i| format!("path-{i}"));
    let is_free = |name: &String| map.paths.iter().all(|path| path.name != *name);
    names.find(is_free).unwrap_or_default()
}

/// A path with one point somewhere else or with another radius there.
pub fn with_point(path: &Path, point: usize, new: Point) -> Result<Path, paths::Error> {
    let mut points = path.points().to_vec();
    points[point] = new;
    Path::new(&points, path.is_closed())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAILS: &str =
        "path at closed  at 0 0 0 at 20 0 0 radius 8  at 20.5 20 0 at 0 20 0 radius 2 # loop";

    #[test]
    fn a_change_of_one_point_leaves_the_rest_as_it_was_written() {
        let to = DVec3::new(21.0, 0.0, 1.5);
        for (bend, expected) in [
            (
                Bend::Move { point: 1, to },
                "path at closed  at 0 0 0 at 21 0 1.5 radius 8  at 20.5 20 0 at 0 20 0 radius 2 # loop",
            ),
            (
                Bend::Radius {
                    point: 1,
                    radius: Some(4.5),
                },
                "path at closed  at 0 0 0 at 20 0 0 radius 4.5  at 20.5 20 0 at 0 20 0 radius 2 # loop",
            ),
            (
                Bend::Radius {
                    point: 3,
                    radius: None,
                },
                "path at closed  at 0 0 0 at 20 0 0 radius 8  at 20.5 20 0 at 0 20 0 # loop",
            ),
            (
                Bend::Radius {
                    point: 2,
                    radius: Some(3.0),
                },
                "path at closed  at 0 0 0 at 20 0 0 radius 8  at 20.5 20 0 radius 3 at 0 20 0 radius 2 # loop",
            ),
            (
                Bend::Add {
                    point: 0,
                    at: DVec3::new(-5.0, 9.0, 0.0),
                },
                "path at closed  at -5 9 0  at 0 0 0 at 20 0 0 radius 8  at 20.5 20 0 at 0 20 0 radius 2 # loop",
            ),
            (
                Bend::Add {
                    point: 4,
                    at: DVec3::new(-5.0, 9.0, 0.0),
                },
                "path at closed  at 0 0 0 at 20 0 0 radius 8  at 20.5 20 0 at 0 20 0 radius 2  at -5 9 0 # loop",
            ),
            (
                Bend::Remove { point: 1 },
                "path at closed  at 0 0 0  at 20.5 20 0 at 0 20 0 radius 2 # loop",
            ),
        ] {
            assert_eq!(bent(RAILS, bend).as_deref(), Ok(expected), "{bend:?}");
        }
    }

    #[test]
    fn what_makes_no_path_is_refused_with_a_reason() {
        let radius = |point, radius| Bend::Radius {
            point,
            radius: Some(radius),
        };
        let to = DVec3::new(20.0, 0.0, 0.0);
        for (text, bend, expected) in [
            (RAILS, radius(1, 50.0), "the radius at point 2 is too large"),
            (RAILS, radius(4, 1.0), "there is no point 5"),
            (RAILS, Bend::Remove { point: 9 }, "there is no point 10"),
            (RAILS, Bend::Move { point: 0, to }, "at the same place"),
            (
                "path a at 0 0 0 at 1 0 0",
                Bend::Remove { point: 0 },
                "at least 2 points",
            ),
            (
                "box min 0 0 0 max 1 1 1 texture a",
                radius(0, 1.0),
                "no path",
            ),
        ] {
            let why = bent(text, bend).unwrap_err();
            assert!(why.contains(expected), "{why}");
        }
    }

    #[test]
    fn a_new_point_goes_between_its_neighbors() {
        let shape = path_line(RAILS).unwrap();
        let path = Path::new(&shape.path_points(), true).unwrap();
        let at = |x, y| new_point(&path, Vec3::new(x, y, 0.0));
        assert_eq!(at(10.0, 0.1), (1, DVec3::new(10.0, 0.0, 0.0)));
        // From the last one back to the first.
        assert_eq!(at(0.1, 10.0), (4, DVec3::new(0.0, 10.0, 0.0)));
    }
}
