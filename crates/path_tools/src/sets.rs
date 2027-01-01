// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Ready sets of lines to lay along a path, such as rails with sleepers. Each is the text
//! of a group with one path and what follows it, so any group like that of a project is a
//! set too.

use shape_tools::ShapeLine;
use std::collections::BTreeMap;

/// Those that every project can use.
pub const SETS: [(&str, &str); 3] = [
    ("rails", include_str!("../sets/rails.group")),
    ("road", include_str!("../sets/road.group")),
    ("tunnel", include_str!("../sets/tunnel.group")),
];

/// From 1 cm to this, in metres.
pub const MAX_WIDTH: f64 = 100.0;

/// How to lay a set.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    /// From its left to its right side, in metres.
    pub width: Option<f64>,
    /// Others for those of the set, by their names there.
    pub materials: BTreeMap<String, String>,
}

pub struct Set {
    lines: Vec<String>,
}

impl Set {
    /// Reads the text of a group that the map format accepts.
    pub fn new(group: &str) -> Result<Self, String> {
        let (mut path_count, mut lines) = (0, Vec::new());
        // The first line says what the file is.
        let all = group.lines().filter_map(|line| ShapeLine::new(line.trim()));
        for shape in all.skip(1) {
            if shape.kind == "path" {
                path_count += 1;
            } else if !shape.follows_path() {
                let kind = shape.kind;
                return Err(format!(
                    "the group has a {kind}, which can't follow a path. Use a group with only \
                     one path and what follows it"
                ));
            } else if shape.has_owner() {
                return Err("what follows the path in this group belongs to an entity".into());
            } else {
                lines.push(shape.without_comment().to_owned());
            }
        }
        match (path_count, lines.is_empty()) {
            (1, false) => Ok(Self { lines }),
            _ => Err("the group must have exactly one path, and something that follows it".into()),
        }
    }

    fn shapes(&self) -> impl Iterator<Item = ShapeLine<'_>> {
        self.lines.iter().filter_map(|line| ShapeLine::new(line))
    }

    /// The names of its materials, each once.
    pub fn materials(&self) -> Vec<String> {
        let mut names = Vec::new();
        for name in self.shapes().flat_map(|shape| shape.textures()) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    /// From its left to its right side, in metres. 0 if it has only models.
    pub fn width(&self) -> f64 {
        let sides = self.shapes().filter(|shape| shape.kind != "repeat-model");
        let sides: Vec<f64> = sides.flat_map(|shape| shape.sides_of_path()).collect();
        let low = sides.iter().copied().reduce(f64::min);
        low.map_or(0.0, |low| sides.into_iter().fold(low, f64::max) - low)
    }

    /// Its lines for the path with this name. With another width, what is on one side only
    /// moves, such as a rail, and what is on both gets wider, such as a road.
    pub fn along(&self, path: &str, options: &Options) -> Result<Vec<String>, String> {
        if let Some(name) = options.materials.values().find(|name| !is_word(name)) {
            return Err(format!("{name:?} can't be the name of a material"));
        }
        let known = self.materials();
        if let Some(name) = options.materials.keys().find(|name| !known.contains(name)) {
            let known = known.join(", ");
            return Err(format!("the set has no material {name:?}. It has {known}"));
        }
        let more = match options.width {
            None => 0.0,
            Some(width) if !(0.01..=MAX_WIDTH).contains(&width) => {
                return Err(format!("the width must be from 0.01 to {MAX_WIDTH} m"));
            }
            Some(width) => (width - self.width()) / 2.0,
        };
        let too_narrow = || {
            let least = (self.width() - 2.0 * self.room()).max(0.0);
            format!(
                "the width must be more than {} m",
                (least * 1e3).round() / 1e3
            )
        };
        if more < 0.0 && -more >= self.room() {
            return Err(too_narrow());
        }
        let moved = |left: f64| match left {
            0.0 => 0.0,
            _ => left + more * left.signum(),
        };
        let lines = self.shapes().map(|shape| {
            let text = shape.with_path_name(path);
            let text = ShapeLine::new(&text)?.with_sides_of_path(moved);
            let new = |name: &str| options.materials.get(name).cloned();
            Some(ShapeLine::new(&text)?.with_textures(new))
        });
        let lines: Option<Vec<String>> = lines.collect();
        lines.ok_or_else(|| "this set can't be read".into())
    }

    /// How close to the middle its nearest side is that is not on it.
    fn room(&self) -> f64 {
        let sides = self.shapes().flat_map(|shape| shape.sides_of_path());
        let sides = sides.map(f64::abs).filter(|side| *side > 0.0);
        sides.fold(f64::INFINITY, f64::min)
    }
}

fn is_word(name: &str) -> bool {
    !name.is_empty() && !name.contains(|c: char| c.is_whitespace() || c == '#' || c == '"')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(name: &str) -> Set {
        let (_, text) = SETS.iter().find(|(other, _)| *other == name).unwrap();
        Set::new(text).unwrap()
    }

    #[test]
    fn every_set_is_a_group_that_works_around_a_bend() {
        for (name, text) in SETS {
            shape_tools::Group::read(text.as_bytes(), map_text::FORMAT).unwrap();
            let lines = set(name).along("a", &Options::default()).unwrap();
            let map = format!(
                "isotope-map 1\nspawn at 0 0 0\n{}\npath a at 0 0 0 at 20 0 0 radius 8 at 20 20 0",
                lines.join("\n")
            );
            let map = map_text::parse(map.as_bytes()).unwrap();
            assert_eq!(map.followers.len(), lines.len(), "{name}");
        }
    }

    #[test]
    fn a_wider_set_moves_its_sides_apart_and_keeps_their_thickness() {
        let materials = [("metal", "steel"), ("planks", "concrete")];
        let materials = materials.map(|(old, new)| (old.to_owned(), new.to_owned()));
        let options = Options {
            width: Some(3.2),
            materials: materials.into(),
        };
        assert!((set("rails").width() - 2.2).abs() < 1e-9);
        assert_eq!(
            set("rails").along("main", &options).unwrap(),
            [
                "sweep main  min -1.3 0.1  max -1.2 0.2  texture steel",
                "sweep main  min 1.2 0.1  max 1.3 0.2  texture steel",
                "repeat main  every 0.6  min -0.1 -1.6 0  max 0.1 1.6 0.1  texture concrete",
            ]
        );
    }

    #[test]
    fn what_does_not_fit_is_refused() {
        let refused = |options: Options| set("rails").along("a", &options).unwrap_err();
        let width = |width| Options {
            width: Some(width),
            ..Options::default()
        };
        // The rails would meet.
        assert!(refused(width(0.8)).contains("more than 0.8 m"));
        assert!(refused(width(f64::NAN)).contains("from 0.01"));
        let options = |old: &str, new: &str| Options {
            materials: BTreeMap::from([(old.into(), new.into())]),
            ..Options::default()
        };
        assert!(refused(options("gold", "metal")).contains("It has metal, planks"));
        assert!(refused(options("metal", "a b")).contains("can't be the name"));
        for (lines, expected) in [
            ("box min 0 0 0 max 1 1 1 texture a", "a box"),
            ("path a at 0 0 0 at 1 0 0", "exactly one path"),
        ] {
            let why = Set::new(&format!("isotope-group 1\n{lines}"))
                .err()
                .unwrap();
            assert!(why.contains(expected), "{why}");
        }
    }
}
