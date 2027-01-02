// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Ready sets of lines to lay along a path, such as rails with sleepers. Each is the text
//! of a group with one path and what follows it, so any group like that of a project is a
//! set too.

use paths::Path;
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

/// As far above the path as this, or below it, in metres.
pub const MAX_HEIGHT: f64 = 100.0;

/// How far apart a path is looked at to find where it is the same as another, in metres. A
/// shorter part that they share can be missed.
const STEP: f64 = 0.25;
/// On a very long path, it is looked at this often, further apart.
const MAX_STEPS: usize = 4000;
/// A part of a path that is shorter than this, in metres, is none.
const SHORT: f64 = 1e-3;

/// How to lay a set.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    /// From its left to its right side, in metres.
    pub width: Option<f64>,
    /// Others for those of the set, by their names there.
    pub materials: BTreeMap<String, String>,
    /// How far above the path it lies, in metres. Below it if negative.
    pub height: f64,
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
        if !(-MAX_HEIGHT..=MAX_HEIGHT).contains(&options.height) {
            return Err(format!(
                "the height must be from -{MAX_HEIGHT} to {MAX_HEIGHT} m"
            ));
        }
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
            let text = ShapeLine::new(&text)?.with_heights_on_path(|up| up + options.height);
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

/// A line of a set for a path, without the parts that are already there: where the path is
/// the same as another one that leads the same way, and a line of `others` puts the same
/// thing along that. So the rails of two paths that share a track lie there only once, and
/// don't flicker. Several lines if it is left out in the middle, and none if everywhere.
pub fn only_new(line: &str, path: &Path, others: &[(&Path, &str)]) -> Vec<String> {
    let whole = || vec![line.to_owned()];
    let (Some(shape), Some(place)) = (ShapeLine::new(line), place(line)) else {
        return whole();
    };
    let ends = |shape: &ShapeLine, path: &Path| {
        let from = shape.number("from", 0.0)?.max(0.0);
        Some((from, shape.number("to", path.length())?.min(path.length())))
    };
    let Some((start, end)) = ends(&shape, path) else {
        return whole();
    };
    let mut taken = Vec::new();
    for (other, text) in others {
        let same = ShapeLine::new(text).filter(|_| self::place(text).as_ref() == Some(&place));
        let Some((from, to)) = same.and_then(|shape| ends(&shape, other)) else {
            continue;
        };
        let rounds: &[f64] = match other.is_closed() {
            true => &[-1.0, 0.0, 1.0],
            false => &[0.0],
        };
        for (first, last, further) in shared(path, other) {
            // The other path counts from its own start, and a closed one from 0 again.
            let further = |round: &f64| round * other.length() - further;
            let parts = rounds.iter().map(further);
            let parts =
                parts.map(|further| ((from + further).max(first), (to + further).min(last)));
            taken.extend(parts.filter(|(from, to)| to - from > SHORT));
        }
    }
    if taken.is_empty() {
        return whole();
    }
    taken.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut new, mut at) = (Vec::new(), start);
    let ends = taken.into_iter().chain([(end, end)]);
    for (from, to) in ends {
        let (from, to) = (from.min(end), to.min(end));
        if from - at > SHORT {
            new.push(part(&shape, path, at, from));
        }
        at = at.max(to);
    }
    new.into_iter().flatten().collect()
}

/// What a line puts along its path and where beside it, whatever the path is called and
/// whichever textures it has.
fn place(line: &str) -> Option<Vec<String>> {
    let text = ShapeLine::new(line)?.along_whole_path();
    let text = ShapeLine::new(&text)?.with_path_name("-");
    let text = ShapeLine::new(&text)?.with_textures(|_| Some("-".into()));
    let words = ShapeLine::new(&text)?.without_comment().split_whitespace();
    Some(words.map(String::from).collect())
}

/// The line for a part of its path only, in metres from its start.
fn part(shape: &ShapeLine, path: &Path, from: f64, to: f64) -> Option<String> {
    let rounded = |metres: f64| ((metres * 1e3).round() / 1e3).to_string();
    let mut text = shape.text.to_owned();
    if from > SHORT {
        text = shape.replaced(shape.set("from", &rounded(from)));
    }
    if to < path.length() - SHORT {
        let shape = ShapeLine::new(&text)?;
        text = shape.replaced(shape.set("to", &rounded(to)));
    }
    Some(text)
}

/// Where a path is the same as another one: from where to where on it, in metres, and how
/// much further along the other one that is.
fn shared(path: &Path, other: &Path) -> Vec<(f64, f64, f64)> {
    let length = path.length();
    let count = ((length / STEP).ceil() as usize).clamp(1, MAX_STEPS);
    let at = |step: usize| length * step as f64 / count as f64;
    let is_same = |distance: f64| path.shared(other, distance, (distance, distance)).is_some();
    let same: Vec<bool> = (0..=count).map(|step| is_same(at(step))).collect();
    // Between a place where they are the same and one where they are not.
    let edge = |mut same: f64, mut apart: f64| {
        while (same - apart).abs() > SHORT / 10.0 {
            let middle = (same + apart) / 2.0;
            match is_same(middle) {
                true => same = middle,
                false => apart = middle,
            }
        }
        same
    };
    let mut parts = Vec::new();
    let mut step = 0;
    while step <= count {
        let first = step;
        while step <= count && same[step] {
            step += 1;
        }
        if step > first {
            let from = first
                .checked_sub(1)
                .map_or(0.0, |before| edge(at(first), at(before)));
            let to = match step > count {
                true => length,
                false => edge(at(step - 1), at(step)),
            };
            // How much further is exact in the middle. Near its ends, a path is still as
            // close to the end of the other one.
            let middle = (from + to) / 2.0;
            let further = path.shared(other, middle, (middle, middle));
            let ends = further.map(|there| match other.is_closed() {
                true => (from, to, there - middle),
                false => {
                    let further = there - middle;
                    (
                        from.max(-further),
                        to.min(other.length() - further),
                        further,
                    )
                }
            });
            // Only what is the same everywhere between the two.
            let is_same = |(from, to, _): &(f64, f64, f64)| {
                let inside = (from + SHORT, to - SHORT);
                inside.0 < inside.1 && path.shared(other, middle, inside).is_some()
            };
            parts.extend(ends.filter(is_same));
        }
        step += 1;
    }
    parts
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
            height: 0.0,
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
    fn a_height_moves_a_set_up_or_down_from_its_path() {
        let options = Options {
            height: -0.2,
            ..Options::default()
        };
        assert_eq!(
            set("rails").along("main", &options).unwrap(),
            [
                "sweep main  min -0.8 -0.1  max -0.7 0  texture metal",
                "sweep main  min 0.7 -0.1  max 0.8 0  texture metal",
                "repeat main  every 0.6  min -0.1 -1.1 -0.2  max 0.1 1.1 -0.1  texture planks",
            ]
        );
        for height in [100.5, f64::NAN, f64::NEG_INFINITY] {
            let options = Options {
                height,
                ..Options::default()
            };
            let why = set("rails").along("main", &options).unwrap_err();
            assert!(why.contains("from -100 to 100"), "{why}");
        }
    }

    fn path(points: &[([f32; 3], Option<f32>)], is_closed: bool) -> Path {
        let points = points.iter().map(|(place, radius)| paths::Point {
            place: (*place).into(),
            radius: *radius,
        });
        Path::new(&points.collect::<Vec<_>>(), is_closed).unwrap()
    }

    /// The numbers after `from` and `to` in a line, and the rest of it.
    fn part_of(line: &str) -> (Option<f64>, Option<f64>, String) {
        let shape = ShapeLine::new(line).unwrap();
        let number = |name| shape.value(name).map(|text| text.parse().unwrap());
        (number("from"), number("to"), shape.along_whole_path())
    }

    #[test]
    fn rails_are_left_out_where_another_path_has_the_same_ones() {
        let main = path(&[([0.0; 3], None), ([90.0, 0.0, 0.0], None)], false);
        // It leaves the main one where its bend begins, 10 m before the corner.
        let corner = ([50.0, 0.0, 0.0], Some(10.0));
        let side = path(
            &[([0.0; 3], None), corner, ([50.0, -40.0, 0.0], None)],
            false,
        );
        let rail = "sweep main  min 0.7 0.1  max 0.8 0.2  texture metal";
        let new = "sweep side  min 0.7 0.1  max 0.8 0.2  texture steel";
        let parts = only_new(new, &side, &[(&main, rail)]);
        let [part] = &parts[..] else {
            panic!("{parts:?}");
        };
        let (from, to, rest) = part_of(part);
        // Where the two are a centimetre apart, they are no longer the same.
        let from = from.unwrap();
        assert!((40.0..40.5).contains(&from), "{part}");
        assert!(side.at(from).place.y.abs() < 0.0101, "{part}");
        assert_eq!((to, rest.as_str()), (None, new));

        // The other way round, the first part of the main path has them already.
        let parts = only_new(rail, &main, &[(&side, new)]);
        let (again, to, _) = part_of(&parts[0]);
        assert_eq!((parts.len(), again, to), (1, Some(from), None));

        // Only as far as the other ones go, and only what is in the same place.
        let short = format!("{rail}  from 10  to 20");
        let parts = only_new(new, &side, &[(&main, &short)]);
        let parts: Vec<_> = parts.iter().map(|part| part_of(part)).collect();
        let expected = [
            (None, Some(10.0), new.to_owned()),
            (Some(20.0), None, new.to_owned()),
        ];
        assert_eq!(parts, expected);
        for other in [
            "sweep main  min 0.7 0.11  max 0.8 0.2  texture metal",
            "sweep main  min -0.8 0.1  max -0.7 0.2  texture metal",
            "repeat main  every 0.6  min -0.1 -1.1 0  max 0.1 1.1 0.1  texture planks",
            "sweep main  min 0.7 0.1  max 0.8 0.2  texture metal  entity tram",
        ] {
            assert_eq!(only_new(new, &side, &[(&main, other)]), [new], "{other}");
        }
    }

    #[test]
    fn nothing_is_left_out_along_paths_that_only_cross_or_lead_back() {
        let main = path(&[([0.0; 3], None), ([90.0, 0.0, 0.0], None)], false);
        let rail = "sweep main  min 0.7 0.1  max 0.8 0.2  texture metal";
        let new = "sweep other  min 0.7 0.1  max 0.8 0.2  texture metal";
        let across = path(
            &[([40.0, -20.0, 0.0], None), ([40.0, 20.0, 0.0], None)],
            false,
        );
        let beside = path(
            &[([0.0, 0.02, 0.0], None), ([90.0, 0.02, 0.0], None)],
            false,
        );
        let back = path(&[([90.0, 0.0, 0.0], None), ([0.0; 3], None)], false);
        let above = path(&[([0.0, 0.0, 0.5], None), ([90.0, 0.0, 0.5], None)], false);
        for other in [across, beside, back, above] {
            assert_eq!(only_new(new, &other, &[(&main, rail)]), [new]);
        }
    }

    #[test]
    fn a_round_and_a_way_into_it_share_rails_once() {
        let corners = [[0.0, 0.0], [40.0, 0.0], [40.0, 40.0], [0.0, 40.0]];
        let corners = corners.map(|[x, y]| ([x, y, 0.0], Some(5.0)));
        let round = path(&corners, true);
        // It comes from outside and goes on along the first side of the round.
        let way = path(
            &[
                ([-30.0, -20.0, 0.0], None),
                ([10.0, 0.0, 0.0], Some(5.0)),
                ([30.0, 0.0, 0.0], None),
            ],
            false,
        );
        let rail = "sweep round  min 0.7 0.1  max 0.8 0.2  texture metal";
        let new = "sweep way  min 0.7 0.1  max 0.8 0.2  texture metal";
        let parts = only_new(new, &way, &[(&round, rail)]);
        let (from, to, _) = part_of(&parts[0]);
        let to = to.unwrap();
        assert_eq!((parts.len(), from), (1, None));
        let end = way.at(to).place;
        assert!(
            (10.0..13.0).contains(&end.x) && end.y.abs() < 0.0101,
            "{end}"
        );
        // All of it is there already.
        let whole = path(&[([10.0, 0.0, 0.0], None), ([30.0, 0.0, 0.0], None)], false);
        assert_eq!(only_new(new, &whole, &[(&round, rail)]), [""; 0]);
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
