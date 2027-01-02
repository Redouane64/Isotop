// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The line of a map that makes a shape, or something else with a place. Whatever does not change in it stays as
//! it was written, also spaces and comments.

mod points;

use glam::{DVec3, Vec3};
use map_api::MAX_COORDINATE;
use std::ops::Range;

type Point = (Name, [Range<usize>; 3], DVec3);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Name {
    Min,
    Max,
    At,
    /// Where a light shines.
    Toward,
}

/// What has one word after it, and matters to a tool.
const VALUES: [&str; 20] = [
    "turn",
    "pitch",
    "roll",
    "along",
    "sides",
    "top",
    "from",
    "to",
    "rises",
    "drops",
    "tile",
    "tile-v",
    "wrap",
    "facing",
    "radius",
    "cone",
    "thickness",
    "scale",
    "size",
    "height",
];

/// What follows a path. Its points are seen from there, so they stay when it moves.
pub const FOLLOWERS: [&str; 3] = ["sweep", "repeat", "repeat-model"];

pub struct ShapeLine<'a> {
    pub text: &'a str,
    /// Such as `box`.
    pub kind: &'a str,
    /// Where each point of the shape is written.
    points: Vec<Point>,
    /// Those of `VALUES` that are there, and where the word after each is.
    values: Vec<(&'a str, Range<usize>)>,
    /// Where the last word ends, before a comment.
    end: usize,
    /// Where the name of its texture is written.
    texture: Option<Range<usize>>,
    sides: Vec<OnSide>,
    /// Where the name of a path is written, its own or that of the one it follows.
    path: Option<Range<usize>>,
    /// Each number of what follows a path that says how far to the left of it something is.
    lefts: Vec<Range<usize>>,
    /// The same for how far above it its corners are.
    ups: Vec<Range<usize>>,
    /// The last one counts.
    owners: Vec<Owner>,
    /// Who switches a force or water, written in the same way.
    switches: Vec<Owner>,
    /// Whether it blocks light where it is, although it belongs to an entity.
    has_shadow: bool,
    /// Each `fit`, with the spaces before it.
    fits: Vec<Range<usize>>,
    /// Both numbers after each `shift`.
    shifts: Vec<[Range<usize>; 2]>,
    /// The three numbers after each `current`, `push`, `throw` and `carry`, and after the
    /// `facing` of a mark.
    ways: Vec<[Range<usize>; 3]>,
    /// The same for the value of each property of an entity.
    properties: Vec<Range<usize>>,
}

/// Something like `entity hall`.
struct Owner {
    /// All of it, with the spaces before it.
    whole: Range<usize>,
    /// With quotes.
    name: Range<usize>,
}

/// Something like `on +x bricks`, `tile-on +x 3` or `shift-on +x 0.5 0`.
struct OnSide {
    /// All of it, with the spaces before it.
    whole: Range<usize>,
    side: Range<usize>,
    own: Own,
}

/// Where that is written, after the side.
enum Own {
    Texture(Range<usize>),
    Size(Range<usize>),
    Shift([Range<usize>; 2]),
}

impl Own {
    fn size(&self) -> Option<&Range<usize>> {
        match self {
            Self::Size(place) => Some(place),
            _ => None,
        }
    }

    fn shift(&self) -> Option<&[Range<usize>; 2]> {
        match self {
            Self::Shift(places) => Some(places),
            _ => None,
        }
    }
}

/// Other text for a part of the line.
pub type Edit = (Range<usize>, String);

impl<'a> ShapeLine<'a> {
    /// None if a point has no three numbers. Checks nothing else, because only a
    /// line that the map format accepted belongs to a shape.
    pub fn new(text: &'a str) -> Option<Self> {
        let mut words = Words {
            text: without_comment(text),
            at: 0,
        };
        let kind = &text[words.next()?];
        if kind == "entity" {
            words.next()?;
            let properties = properties(&mut words);
            return Some(Self {
                text,
                kind,
                points: entity_points(text, &properties),
                values: Vec::new(),
                end: words.text.trim_end().len(),
                texture: None,
                sides: Vec::new(),
                path: None,
                lefts: Vec::new(),
                ups: Vec::new(),
                owners: Vec::new(),
                switches: Vec::new(),
                has_shadow: false,
                fits: Vec::new(),
                shifts: Vec::new(),
                ways: Vec::new(),
                properties: properties.into_iter().map(|(_, value)| value).collect(),
            });
        }
        let follows = FOLLOWERS.contains(&kind);
        // The name of a model, picture or path can be any word, also `at`.
        let name = match kind {
            "model" | "sprite" | "mark" | "path" => Some(words.next()?),
            _ if follows => Some(words.next()?),
            _ => None,
        };
        let (mut points, mut values) = (Vec::new(), Vec::new());
        let (mut texture, mut sides, mut owners) = (None, Vec::new(), Vec::new());
        let mut has_shadow = false;
        let mut switches = Vec::new();
        let (mut lefts, mut ups) = (Vec::new(), Vec::new());
        let (mut fits, mut shifts, mut ways) = (Vec::new(), Vec::new(), Vec::new());
        loop {
            let start = words.at;
            let Some(word) = words.next() else {
                break;
            };
            let name = match &text[word] {
                "min" | "max" | "at" if follows => {
                    if kind != "sweep" {
                        words.next()?;
                    }
                    lefts.push(words.next()?);
                    ups.push(words.next()?);
                    continue;
                }
                "model" if follows => {
                    words.next()?;
                    continue;
                }
                "min" => Name::Min,
                "max" => Name::Max,
                "at" => Name::At,
                "toward" => Name::Toward,
                other => {
                    match other {
                        // Their names can be any word, also `min`.
                        "texture" => texture = words.next(),
                        "on" | "tile-on" | "shift-on" => {
                            let (side, first) = (words.next()?, words.next()?);
                            let own = match other {
                                "on" => Own::Texture(first),
                                "tile-on" => Own::Size(first),
                                _ => Own::Shift([first, words.next()?]),
                            };
                            let whole = start..words.at;
                            sides.push(OnSide { whole, side, own });
                        }
                        "entity" | "switch" => {
                            let name = words.name();
                            let whole = start..name.end;
                            let named = Owner { whole, name };
                            match other {
                                "entity" => owners.push(named),
                                _ => switches.push(named),
                            }
                        }
                        // Any name, also `at`.
                        "animation" => drop(words.name()),
                        "shadow" => has_shadow = true,
                        "fit" => fits.push(start..words.at),
                        "shift" => shifts.push([words.next()?, words.next()?]),
                        "current" | "push" | "throw" | "carry" => {
                            ways.push([words.next()?, words.next()?, words.next()?]);
                        }
                        "facing" if kind == "mark" => {
                            ways.push([words.next()?, words.next()?, words.next()?]);
                        }
                        _ if VALUES.contains(&other) => values.push((other, words.next()?)),
                        _ => {}
                    }
                    continue;
                }
            };
            let places = [words.next()?, words.next()?, words.next()?];
            let mut point = DVec3::ZERO;
            for (axis, place) in places.iter().enumerate() {
                let number = text[place.clone()].parse().ok();
                point[axis] = number.filter(|n: &f64| n.is_finite())?;
            }
            points.push((name, places, point));
        }
        Some(Self {
            text,
            kind,
            points,
            end: words.text.trim_end().len(),
            values,
            texture,
            sides,
            path: name.filter(|_| follows || kind == "path"),
            lefts,
            ups,
            owners,
            switches,
            has_shadow,
            fits,
            shifts,
            ways,
            properties: Vec::new(),
        })
    }

    pub fn without_comment(&self) -> &'a str {
        &self.text[..self.end]
    }

    /// The word after a name. The last one counts.
    pub fn value(&self, name: &str) -> Option<&'a str> {
        let mut values = self.values.iter().rev();
        let (_, place) = values.find(|(other, _)| *other == name)?;
        Some(&self.text[place.clone()])
    }

    /// The same as a number. None if it is something else.
    pub fn number(&self, name: &str, default: f64) -> Option<f64> {
        let number = self.value(name).map_or(Some(default), |n| n.parse().ok());
        number.filter(|n| n.is_finite())
    }

    /// Changes the number after each `radius` of a path. None if one is no number.
    pub fn with_radii(&self, new: impl Fn(f64) -> f64) -> Option<Vec<Edit>> {
        let radii = self.values.iter().filter(|(name, _)| *name == "radius");
        let edits = radii.map(|(_, place)| {
            let old = self.text[place.clone()].parse().ok()?;
            Some((place.clone(), number(new(old))))
        });
        edits.collect()
    }

    /// Whether it has another angle than its box.
    pub fn is_turned(&self) -> bool {
        let is_turned = |name| self.number(name, 0.0) != Some(0.0);
        ["turn", "pitch", "roll"].into_iter().any(is_turned)
    }

    /// Adds the value if it is not there yet.
    pub fn set(&self, name: &str, value: &str) -> Vec<Edit> {
        let same = self.values.iter().filter(|(other, _)| *other == name);
        let edits: Vec<_> = same
            .map(|(_, place)| (place.clone(), value.into()))
            .collect();
        match edits.is_empty() {
            true => vec![(self.end..self.end, format!("  {name} {value}"))],
            false => edits,
        }
    }

    /// The box given by `min` and `max`. None if the shape has none, or is turned
    /// in it.
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let (min, max) = self.corners().filter(|_| !self.is_turned())?;
        Some((min.as_vec3(), max.as_vec3()))
    }

    /// What `min` and `max` say.
    pub fn corners(&self) -> Option<(DVec3, DVec3)> {
        self.point(Name::Min).zip(self.point(Name::Max))
    }

    /// The last one counts.
    fn point(&self, name: Name) -> Option<DVec3> {
        let mut points = self.points.iter().rev();
        let (_, _, point) = points.find(|(other, ..)| *other == name)?;
        Some(*point)
    }

    /// Where a light, a player start, a sprite, a mark or the origin of a model is.
    pub fn at(&self) -> Option<DVec3> {
        self.point(Name::At)
    }

    /// Where a spotlight is, and the place that it points to.
    pub fn spot(&self) -> Option<(Vec3, Vec3)> {
        let (at, toward) = self.point(Name::At).zip(self.point(Name::Toward))?;
        Some((at.as_vec3(), toward.as_vec3()))
    }

    /// Lets a spotlight point at another place.
    pub fn pointed_at(&self, place: Vec3) -> String {
        self.replaced(self.with_points(|name, point| match name {
            Name::Toward => tidy(place),
            _ => point,
        }))
    }

    /// Every point of a `hull`.
    pub fn hull_points(&self) -> impl Iterator<Item = DVec3> {
        let points = self.points.iter().filter(|(name, ..)| *name == Name::At);
        points.map(|(_, _, point)| *point)
    }

    /// A spotlight still shines at the same place.
    pub fn moved(&self, by: Vec3) -> String {
        self.replaced(self.with_points(|name, point| match name {
            Name::Toward => point,
            _ => point + tidy(by),
        }))
    }

    /// The same if what is around it moves too. A spotlight then keeps its direction.
    pub fn moved_with_others(&self, by: Vec3) -> String {
        self.replaced(self.with_points(|_, point| point + tidy(by)))
    }

    pub fn has_owner(&self) -> bool {
        !self.owners.is_empty()
    }

    /// Says that the shape belongs to the entity with this name, or to none.
    pub fn with_owner(&self, name: Option<&str>) -> String {
        let edits = match (self.owners.last(), name) {
            (Some(owner), Some(name)) => vec![(owner.name.clone(), quoted(name))],
            (None, Some(name)) => vec![(self.end..self.end, format!("  entity {}", quoted(name)))],
            (_, None) => {
                let all = self.owners.iter();
                all.map(|owner| (owner.whole.clone(), String::new()))
                    .collect()
            }
        };
        self.replaced(edits)
    }

    /// Gives the entity that switches a force or water another name, if there is one.
    pub fn with_switch(&self, name: &str) -> String {
        let last = self.switches.last();
        let edit = last.map(|switch| (switch.name.clone(), quoted(name)));
        self.replaced(edit.into_iter().collect())
    }

    /// Lets a force or water always be as strong as it says.
    pub fn without_switch(&self) -> String {
        let all = self.switches.iter();
        let edits = all.map(|switch| (switch.whole.clone(), String::new()));
        self.replaced(edits.collect())
    }

    /// Whether it follows a path, and so has no place of its own.
    pub fn follows_path(&self) -> bool {
        FOLLOWERS.contains(&self.kind)
    }

    /// Gives a path another name, or lets something follow the one with this name.
    pub fn with_path_name(&self, name: &str) -> String {
        let edit = self.path.clone().map(|place| (place, name.into()));
        self.replaced(edit.into_iter().collect())
    }

    /// Gives properties of the entity, by their numbers, other values.
    pub fn with_values(&self, new: Vec<(usize, String)>) -> String {
        let place = |i: usize| self.properties.get(i).cloned();
        let edits = new
            .into_iter()
            .filter_map(|(i, value)| Some((place(i)?, quoted(&value))));
        self.replaced(edits.collect())
    }

    pub fn resized(&self, min: Vec3, max: Vec3) -> String {
        let (min, max) = self.tidy_corners(min, max);
        self.replaced(self.with_corners(min, max))
    }

    /// New corners. What is as it was keeps all of its digits.
    fn tidy_corners(&self, min: Vec3, max: Vec3) -> (DVec3, DVec3) {
        let Some((low, high)) = self.corners() else {
            return (tidy(min), tidy(max));
        };
        let keep = |new: Vec3, old: DVec3| DVec3::select(new.cmpeq(old.as_vec3()), old, tidy(new));
        (keep(min, low), keep(max, high))
    }

    pub fn with_corners(&self, min: DVec3, max: DVec3) -> Vec<Edit> {
        self.with_points(|name, point| match name {
            Name::Min => min,
            Name::Max => max,
            Name::At | Name::Toward => point,
        })
    }

    pub fn with_hull_points(&self, new: impl Fn(DVec3) -> DVec3) -> Vec<Edit> {
        self.with_points(|_, point| new(point))
    }

    /// Gives one side another texture, or the whole shape without a side. None if
    /// the shape has none yet, or `texture` is no word.
    pub fn painted(&self, side: Option<&str>, texture: &str) -> Option<String> {
        if texture.is_empty() || texture.contains(char::is_whitespace) {
            return None;
        }
        let old = self.texture.clone()?;
        let painted = self.sides.iter().filter_map(|on| match &on.own {
            Own::Texture(place) => Some((on, place.clone())),
            _ => None,
        });
        let mut same =
            painted.filter(|(on, _)| side.is_none_or(|side| self.text[on.side.clone()] == *side));
        let mut edits = Vec::new();
        if side.is_none() || self.text[old.clone()] == *texture {
            // The texture of the whole shape is enough.
            edits.extend(same.map(|(on, _)| (on.whole.clone(), String::new())));
            edits.push((old, texture.into()));
        } else if let Some((_, last)) = same.next_back() {
            edits.push((last, texture.into()));
        } else if let Some(side) = side {
            edits.push((old.end..old.end, format!("  on {side} {texture}")));
        }
        Some(self.replaced(edits))
    }

    /// Of the whole shape. Single sides can have others.
    pub fn texture(&self) -> Option<&'a str> {
        Some(&self.text[self.texture.clone()?])
    }

    /// That of the whole shape, and those of single sides.
    pub fn textures(&self) -> Vec<String> {
        let places = self.texture_places();
        places.map(|place| self.text[place].into()).collect()
    }

    /// Puts others in their places, wherever `new` has one.
    pub fn with_textures(&self, new: impl Fn(&str) -> Option<String>) -> String {
        let places = self.texture_places();
        let edits = places.filter_map(|place| Some((place.clone(), new(&self.text[place])?)));
        self.replaced(edits.collect())
    }

    fn texture_places(&self) -> impl Iterator<Item = Range<usize>> {
        let sides = self.sides.iter().filter_map(|side| match &side.own {
            Own::Texture(place) => Some(place.clone()),
            _ => None,
        });
        self.texture.clone().into_iter().chain(sides)
    }

    /// Whether the texture is stretched over each side. The last word about its size
    /// counts.
    pub fn is_fit(&self) -> bool {
        let sizes = self.values.iter();
        let sizes = sizes.filter(|(name, _)| ["tile", "tile-v", "wrap"].contains(name));
        let last = sizes.map(|(_, place)| place.start).max();
        self.fits.last().is_some_and(|fit| Some(fit.start) > last)
    }

    /// How many metres a copy of the texture covers across and down. None if it fits,
    /// or something else is written there.
    pub fn tiles(&self) -> Option<[f64; 2]> {
        if self.is_fit() {
            return None;
        }
        let across = self.number("tile", 2.0)?;
        // An earlier `fit` takes it away.
        let fit = self.fits.last().map_or(0, |fit| fit.start);
        let mut values = self.values.iter().rev();
        let down = values.find(|(name, place)| *name == "tile-v" && place.start > fit);
        let down = down.map_or(Some(across), |(_, place)| {
            self.text[place.clone()].parse().ok()
        });
        Some([across, down?])
    }

    /// A `hull` in the place of this shape, without its comment, from the text of its
    /// corners and what it says about single sides.
    pub fn as_hull(&self, corners: &str, sides: &str) -> String {
        let indent = self.text.len() - self.text.trim_start().len();
        let mut text = format!("{}hull{corners}", &self.text[..indent]);
        if let Some(texture) = self.texture() {
            text += &format!("  texture {texture}");
        }
        match self.tiles() {
            Some([across, down]) => {
                if across != 2.0 {
                    text += &format!("  tile {}", number(across));
                }
                if down != across {
                    text += &format!("  tile-v {}", number(down));
                }
            }
            None if self.is_fit() => text += "  fit",
            None => {}
        }
        if let Some([u, v]) = self.shift().filter(|shift| *shift != [0.0; 2]) {
            text += &format!("  shift {} {}", number(u), number(v));
        }
        text += sides;
        if let Some(owner) = self.owners.last() {
            text += &format!("  entity {}", &self.text[owner.name.clone()]);
        }
        if self.has_shadow {
            text += "  shadow";
        }
        text
    }

    /// Without it, the size counts that the line had before.
    pub fn with_fit(&self, is_fit: bool) -> String {
        if is_fit == self.is_fit() {
            return self.text.into();
        }
        let old = self.fits.iter().map(|place| (place.clone(), String::new()));
        let new = is_fit.then(|| (self.end..self.end, "  fit".into()));
        self.replaced(old.chain(new).collect())
    }

    /// By how many copies the texture is moved to the left and up.
    pub fn shift(&self) -> Option<[f64; 2]> {
        let Some([u, v]) = self.shifts.last() else {
            return Some([0.0; 2]);
        };
        let read = |place: &Range<usize>| self.text[place.clone()].parse().ok();
        Some([read(u)?, read(v)?])
    }

    /// What is as it was stays as it was written.
    pub fn with_shift(&self, new: [f64; 2]) -> String {
        let old = self.shift();
        if old == Some(new) {
            return self.text.into();
        }
        let Some(places) = self.shifts.last() else {
            let [u, v] = new.map(number);
            return self.replaced(vec![(self.end..self.end, format!("  shift {u} {v}"))]);
        };
        let changed = (0..2).filter(|&i| old.is_none_or(|old| old[i] != new[i]));
        let edits = changed.map(|i| (places[i].clone(), number(new[i])));
        self.replaced(edits.collect())
    }

    /// What this side has of its own.
    fn own(&self, side: &str) -> impl DoubleEndedIterator<Item = &Own> {
        let same = self.sides.iter();
        let same = same.filter(move |on| self.text[on.side.clone()] == *side);
        same.map(|on| &on.own)
    }

    /// The size of the texture on this side, if it has one of its own.
    pub fn size_on(&self, side: &str) -> Option<f64> {
        let place = self.own(side).rev().find_map(Own::size)?;
        self.text[place.clone()].parse().ok()
    }

    /// The same for its shift.
    pub fn shift_on(&self, side: &str) -> Option<[f64; 2]> {
        let [u, v] = self.own(side).rev().find_map(Own::shift)?;
        let read = |place: &Range<usize>| self.text[place.clone()].parse().ok();
        Some([read(u)?, read(v)?])
    }

    /// Without words for it if it is the size of the whole shape.
    pub fn with_size_on(&self, side: &str, new: f64) -> String {
        let new = number(new);
        if self.tiles().map(|tiles| tiles.map(number)) == Some([new.clone(), new.clone()]) {
            return self.without(|on, own| on == side && own.size().is_some());
        }
        let old = self.own(side).rev().find_map(Own::size);
        self.replaced(match old {
            Some(place) => vec![(place.clone(), new)],
            None => vec![(self.end..self.end, format!("  tile-on {side} {new}"))],
        })
    }

    /// The same for its shift. What is as it was stays as it was written.
    pub fn with_shift_on(&self, side: &str, new: [f64; 2]) -> String {
        let [u, v] = new.map(number);
        if self.shift().map(|shift| shift.map(number)) == Some([u.clone(), v.clone()]) {
            return self.without(|on, own| on == side && own.shift().is_some());
        }
        let Some(places) = self.own(side).rev().find_map(Own::shift) else {
            let words = format!("  shift-on {side} {u} {v}");
            return self.replaced(vec![(self.end..self.end, words)]);
        };
        let old = self.shift_on(side);
        let changed = (0..2).filter(|&i| old.is_none_or(|old| old[i] != new[i]));
        let edits = changed.map(|i| (places[i].clone(), number(new[i])));
        self.replaced(edits.collect())
    }

    /// Lets the texture lie on this side, or on all of them, as on the whole shape.
    pub fn without_own_numbers(&self, side: Option<&str>) -> String {
        self.without(|on, own| {
            side.is_none_or(|side| on == side) && !matches!(own, Own::Texture(_))
        })
    }

    fn without(&self, is_gone: impl Fn(&str, &Own) -> bool) -> String {
        let gone = self.sides.iter();
        let gone = gone.filter(|on| is_gone(&self.text[on.side.clone()], &on.own));
        self.replaced(gone.map(|on| (on.whole.clone(), String::new())).collect())
    }

    /// Where the numbers are written that say where water or a force moves things.
    pub fn ways(&self) -> &[[Range<usize>; 3]] {
        &self.ways
    }

    /// Which way a mark looks. It can have any length.
    pub fn facing(&self) -> Option<DVec3> {
        let way = self.ways.last().filter(|_| self.kind == "mark")?;
        let [x, y, z] = way.clone().map(|place| self.text[place].parse().ok());
        Some(DVec3::new(x?, y?, z?))
    }

    /// Lets a mark look another way.
    pub fn with_facing(&self, new: DVec3) -> Vec<Edit> {
        let way = self.ways.last().zip(self.facing());
        way.map_or(Vec::new(), |(places, old)| other_numbers(places, old, new))
    }

    /// Calls each side that has something of its own by another name.
    pub fn with_side_names(&self, new: impl Fn(&str) -> Option<String>) -> Vec<Edit> {
        let sides = self.sides.iter().map(|on| on.side.clone());
        let new = sides.filter_map(|side| Some((side.clone(), new(&self.text[side])?)));
        new.collect()
    }

    /// Repeats what a side has of its own for each side that it became, by their names.
    /// If there is none, it is gone.
    pub fn with_sides(&self, new: impl Fn(&str) -> Vec<String>) -> Vec<Edit> {
        let sides = self.sides.iter().map(|OnSide { whole, side, .. }| {
            let before = &self.text[whole.start..side.start];
            let after = &self.text[side.end..whole.end];
            let new = new(&self.text[side.clone()]).into_iter();
            let new = new.map(|name| format!("{before}{name}{after}"));
            (whole.clone(), new.collect())
        });
        sides.collect()
    }

    /// A smaller box that was cut out of this one. Its sides inside the old box don't
    /// have what single sides had of their own.
    pub fn part(&self, min: Vec3, max: Vec3) -> String {
        let (min, max) = self.tidy_corners(min, max);
        let mut edits = self.with_corners(min, max);
        if let Some((low, high)) = self.corners() {
            let is_near = |a: f64, b: f64| (a - b).abs() < 1e-3;
            let is_outside = |side: &str| match side {
                "-x" => is_near(min.x, low.x),
                "-y" => is_near(min.y, low.y),
                "-z" => is_near(min.z, low.z),
                "+x" => is_near(max.x, high.x),
                "+y" => is_near(max.y, high.y),
                "+z" => is_near(max.z, high.z),
                _ => true,
            };
            let inside = self.sides.iter();
            let inside = inside.filter(|on| !is_outside(&self.text[on.side.clone()]));
            edits.extend(inside.map(|on| (on.whole.clone(), String::new())));
        }
        self.replaced(edits)
    }

    pub fn with_points(&self, new: impl Fn(Name, DVec3) -> DVec3) -> Vec<Edit> {
        let points = self.points.iter();
        let edits =
            points.flat_map(|(name, places, old)| other_numbers(places, *old, new(*name, *old)));
        edits.collect()
    }

    /// The largest of all numbers of its points, without signs.
    pub fn reach(&self) -> f64 {
        let points = self.points.iter().map(|(_, _, p)| p.abs().max_element());
        points.fold(0.0, f64::max)
    }

    /// The three numbers that a property of an entity is, by its number.
    pub fn vector(&self, property: usize) -> Option<DVec3> {
        let (_, _, point) = vector(self.text, self.properties.get(property)?.clone())?;
        Some(point)
    }

    /// Gives it other ones.
    pub fn with_vector(&self, property: usize, new: DVec3) -> Vec<Edit> {
        let place = self.properties.get(property);
        let old = place.and_then(|place| vector(self.text, place.clone()));
        old.map_or(Vec::new(), |(_, places, old)| {
            other_numbers(&places, old, new)
        })
    }

    /// Gives a property of an entity, by its number, another value.
    pub fn with_value(&self, property: usize, value: &str) -> Option<Edit> {
        Some((self.properties.get(property)?.clone(), quoted(value)))
    }

    /// Adds a property that the entity does not have yet.
    pub fn with_new(&self, property: &str, value: &str) -> Edit {
        let text = format!("  {property} {}", quoted(value));
        (self.end..self.end, text)
    }

    /// The whole line with other text in places that don't overlap.
    pub fn replaced(&self, mut edits: Vec<Edit>) -> String {
        edits.sort_by_key(|(place, _)| place.start);
        let mut text = String::with_capacity(self.text.len());
        let mut done = 0;
        for (place, new) in edits {
            text += &self.text[done..place.start];
            text += &new;
            done = place.end;
        }
        text + &self.text[done..]
    }
}

/// A new shape that has a box, as people write it in a map.
pub fn shape_line(kind: &str, min: Vec3, max: Vec3, texture: &str) -> String {
    let point = |p: Vec3| tidy(p).to_array().map(number).join(" ");
    let (min, max) = (point(min), point(max));
    format!("{kind} min {min}  max {max}  texture {texture}")
}

fn other_numbers(places: &[Range<usize>; 3], old: DVec3, new: DVec3) -> Vec<Edit> {
    // As the map format reads them.
    let is_other = |axis: &usize| new[*axis] as f32 != old[*axis] as f32;
    let others = (0..3).filter(is_other);
    others
        .map(|axis| (places[axis].clone(), number(new[axis])))
        .collect()
}

/// What was meant, such as 0.1 for 0.100000001.
pub fn tidy(p: Vec3) -> DVec3 {
    (p.as_dvec3() * 1e4).round() / 1e4
}

pub fn number(n: f64) -> String {
    // Without the difference between 0 and -0.
    ((n * 1e6).round() / 1e6 + 0.0).to_string()
}

/// A `#` in quotes is not a comment.
pub fn without_comment(line: &str) -> &str {
    let (mut is_quoted, mut is_escaped) = (false, false);
    let end = line.find(|c| {
        let is_plain = !std::mem::take(&mut is_escaped);
        match c {
            '\\' if is_quoted => is_escaped = is_plain,
            '"' if is_plain => is_quoted = !is_quoted,
            _ => {}
        }
        c == '#' && !is_quoted
    });
    &line[..end.unwrap_or(line.len())]
}

/// Quotes go only around what needs them.
pub fn quoted(value: &str) -> String {
    let is_special = |c: char| c.is_whitespace() || c == '"' || c == '#';
    if !value.is_empty() && !value.contains(is_special) {
        return value.into();
    }
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

/// Where the names and the values of an entity are written.
fn properties(words: &mut Words) -> Vec<(Range<usize>, Range<usize>)> {
    let mut found = Vec::new();
    while let Some(name) = words.next() {
        found.push((name, words.name()));
    }
    found
}

/// Where the properties of an entity say that it is, as `editor_api::place` reads them.
fn entity_points(text: &str, properties: &[(Range<usize>, Range<usize>)]) -> Vec<Point> {
    let (mut origin, mut at, mut corners) = (None, None, Vec::new());
    for (name, value) in properties {
        match &text[name.clone()] {
            "origin" => origin = vector(text, value.clone()),
            "at" => at = vector(text, value.clone()),
            "min" | "max" => corners.extend(vector(text, value.clone())),
            _ => {}
        }
    }
    match origin.or(at) {
        Some(origin) => vec![origin],
        None if corners.len() == 2 => corners,
        None => Vec::new(),
    }
}

/// The point that a value in this place is, perhaps in quotes. None if it is
/// something else.
fn vector(text: &str, value: Range<usize>) -> Option<Point> {
    let whole = &text[value.clone()];
    let inside = whole.strip_prefix('"').and_then(|v| v.strip_suffix('"'));
    let quote = usize::from(inside.is_some());
    let mut words = Words {
        text: &text[..value.end - quote],
        at: value.start + quote,
    };
    let places = [words.next()?, words.next()?, words.next()?];
    let mut point = DVec3::ZERO;
    for (axis, place) in places.iter().enumerate() {
        let is_near = |n: &f64| (*n as f32).abs() <= MAX_COORDINATE;
        point[axis] = text[place.clone()].parse().ok().filter(is_near)?;
    }
    words.next().is_none().then_some((Name::At, places, point))
}

/// Where the words of a line are.
struct Words<'a> {
    text: &'a str,
    at: usize,
}

impl Words<'_> {
    fn next(&mut self) -> Option<Range<usize>> {
        let start = self.at + self.spaces();
        let rest = &self.text[start..];
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        self.at = start + end;
        (end > 0).then_some(start..self.at)
    }

    fn spaces(&self) -> usize {
        let rest = &self.text[self.at..];
        rest.len() - rest.trim_start().len()
    }

    /// A name can have quotes around it, with anything between them.
    fn name(&mut self) -> Range<usize> {
        let start = self.at + self.spaces();
        let Some(quoted) = self.text[start..].strip_prefix('"') else {
            return self.next().unwrap_or(start..start);
        };
        let mut is_escaped = false;
        let end = quoted.find(|c| {
            let is_plain = !std::mem::take(&mut is_escaped);
            is_escaped = c == '\\' && is_plain;
            c == '"' && is_plain
        });
        self.at = end.map_or(self.text.len(), |end| start + 1 + end + 1);
        start..self.at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_move_changes_only_the_numbers() {
        let moved = |text, by: [f32; 3]| ShapeLine::new(text).unwrap().moved(by.into());
        for (before, by, after) in [
            (
                "  box   min -1.50 0 +2\tmax 1 1e0 3  texture min fit turn 30   # at 1 2 3",
                [0.1, 0.0, -2.0],
                "  box   min -1.4 0 0\tmax 1.1 1e0 1  texture min fit turn 30   # at 1 2 3",
            ),
            (
                "light toward 1 2 3 at 1 2.50 3 cone 40  color 1 2 3 # at 1 2 3",
                [1.0, 0.0, 0.5],
                "light toward 1 2 3 at 2 2.50 3.5 cone 40  color 1 2 3 # at 1 2 3",
            ),
            (
                "hull at 0 0 0  at 1 0 0.33333  texture a entity \"min 1 \\\" # max\" at 0 1 0# x",
                [0.0, 0.05, 1.0],
                "hull at 0 0.05 1  at 1 0.05 1.33333  texture a entity \"min 1 \\\" # max\" at 0 1.05 1# x",
            ),
        ] {
            assert_eq!(moved(before, by), after);
            assert_eq!(moved(before, [0.0; 3]), before);
        }
    }

    #[test]
    fn an_entity_moves_where_it_says_that_it_is() {
        for (before, after) in [
            (
                "entity  at  min \"0 0 0\" text \"origin 1 2 3 # \\\"\" origin \" 1.0  2 3\"  # origin 1",
                "entity  at  min \"0 0 0\" text \"origin 1 2 3 # \\\"\" origin \" 2  2 2.5\"  # origin 1",
            ),
            (
                "entity trigger min \"0 0 0\" at 1 max \"1 1 1.5\" origin 7",
                "entity trigger min \"1 0 -0.5\" at 1 max \"2 1 1\" origin 7",
            ),
        ] {
            let line = ShapeLine::new(before).unwrap();
            assert_eq!(line.moved(Vec3::new(1.0, 0.0, -0.5)), after);
            assert_eq!(line.bounds(), None);
        }
        for no_place in [
            "entity a origin \"1 2 3 4\"",
            "entity a origin \"1 2 nan\" min \"1 2 3\"",
            "entity a origin \"9999 0 0\"",
            "entity a origin \"",
            "entity a origin",
            "entity a",
        ] {
            let line = ShapeLine::new(no_place).unwrap();
            assert_eq!(line.moved(Vec3::ONE), no_place);
        }
    }

    #[test]
    fn a_new_size_changes_only_the_sides_that_moved() {
        let line = "wedge min 0 0.0 0 max 2.0 1 1 texture crate rises +x # ramp";
        let shape = ShapeLine::new(line).unwrap();
        let (min, max) = shape.bounds().unwrap();
        let resized = shape.resized(min, max.with_y(3.0 * 0.1));
        let expected = "wedge min 0 0.0 0 max 2.0 0.3 1 texture crate rises +x # ramp";
        assert_eq!(resized, expected);
    }

    #[test]
    fn sides_that_stay_keep_all_of_their_digits() {
        let line = "box min 0.33333 0.12345 0 max 2 1.00004 1 texture a";
        let shape = ShapeLine::new(line).unwrap();
        let (min, max) = shape.bounds().unwrap();
        let resized = shape.resized(min, max.with_x(3.0));
        assert_eq!(resized, line.replace("max 2", "max 3"));
        let part = shape.part(min.with_x(1.0), max);
        assert_eq!(part, line.replace("0.33333", "1"));
    }

    #[test]
    fn paint_changes_only_the_texture() {
        let line = " box min 0 0 0\tmax 1 1 1 texture on  on +x min on -y b fit# on +x c";
        for (side, texture, expected) in [
            (Some("+x"), "new", line.replace("+x min", "+x new")),
            (
                Some("+z"),
                "new",
                line.replace("texture on", "texture on  on +z new"),
            ),
            (Some("+z"), "on", line.into()),
            (Some("-y"), "on", line.replace(" on -y b", "")),
            (None, "new", line.replace("on  on +x min on -y b", "new")),
        ] {
            let painted = ShapeLine::new(line).unwrap().painted(side, texture);
            assert_eq!(painted, Some(expected), "{side:?} {texture}");
        }
        let line = "box min 0 0 0 on -x b max 1 1 1 texture a";
        let painted = ShapeLine::new(line).unwrap().painted(None, "c");
        assert_eq!(painted.unwrap(), "box min 0 0 0 max 1 1 1 texture c");
        for nothing in ["", "a b"] {
            assert_eq!(ShapeLine::new(line).unwrap().painted(None, nothing), None);
        }
    }

    #[test]
    fn words_about_a_single_side_belong_together() {
        let line = "hull at 0 0 0 tile-on 1,0,1 2 shift-on min 1 max texture a on at b at 1 0 0";
        let shape = ShapeLine::new(line).unwrap();
        assert_eq!(shape.hull_points().count(), 2);
        assert_eq!((shape.shift(), shape.value("tile")), (Some([0.0; 2]), None));
        // Its texture says nothing about how it lies.
        assert_eq!(
            shape.painted(None, "c"),
            Some(line.replace("a on at b", "c"))
        );
        let painted = shape.painted(Some("1,0,1"), "c").unwrap();
        assert_eq!(painted, line.replace("texture a", "texture a  on 1,0,1 c"));
        for wrong in ["on", "on +x", "tile-on +x", "shift-on +x 1"] {
            assert!(ShapeLine::new(&format!("box {wrong}")).is_none(), "{wrong}");
        }
    }

    #[test]
    fn a_texture_is_lined_up_in_its_words() {
        const BOX: &str = "box min 0 0 0 max 1 1 1 texture fit";
        for (line, is_fit, other) in [
            ("tile 3  fit # fit", true, "tile 3 # fit"),
            ("fit tile 3 fit", true, "tile 3"),
            ("fit tile 3 on +x fit#", false, "tile 3 on +x fit  fit#"),
            (
                "fit wrap 2 entity \"fit\"",
                false,
                "wrap 2 entity \"fit\"  fit",
            ),
            ("fit tile-v 2", false, "tile-v 2  fit"),
            ("on +y shift ", false, "on +y shift  fit "),
        ] {
            let line = format!("{BOX} {line}");
            let shape = ShapeLine::new(&line).unwrap();
            assert_eq!(shape.is_fit(), is_fit, "{line}");
            assert_eq!(shape.with_fit(is_fit), line);
            assert_eq!(shape.with_fit(!is_fit), format!("{BOX} {other}"));
        }
        for (line, new, expected) in [
            ("# shift 1 1", [0.5, 0.0], " shift 0.5 0 # shift 1 1"),
            (
                "shift 1 1 shift 0.50 +2 fit",
                [0.5, 0.1 + 0.2],
                "shift 1 1 shift 0.50 0.3 fit",
            ),
            ("shift 0.50 1e0", [0.5, 1.0], "shift 0.50 1e0"),
        ] {
            let shifted = ShapeLine::new(&format!("{BOX} {line}"))
                .unwrap()
                .with_shift(new);
            assert_eq!(shifted, format!("{BOX} {expected}"));
        }
    }

    #[test]
    fn a_single_side_is_lined_up_in_its_own_words() {
        const BOX: &str = "box min 0 0 0 max 1 1 1 texture tile-on";
        let line = |words: &str| format!("{BOX}{words} # tile-on +x 9");
        for (before, size, after) in [
            ("", 3.0, "  tile-on +x 3"),
            (
                " on +x a tile-on -x 4",
                3.0,
                " on +x a tile-on -x 4  tile-on +x 3",
            ),
            // The last one counts.
            (
                " tile-on +x 1 tile-on +x 1.50 fit",
                3.0,
                " tile-on +x 1 tile-on +x 3 fit",
            ),
            // As the whole shape has it.
            (
                " tile-on +x 1 fit tile 3 tile-on +x 4 on +x b",
                3.0,
                " fit tile 3 on +x b",
            ),
            (" tile-on +x 1", 2.0, ""),
            // Not as the whole shape has it.
            (" tile 3 fit", 3.0, " tile 3 fit  tile-on +x 3"),
            (" tile 3 tile-v 1", 3.0, " tile 3 tile-v 1  tile-on +x 3"),
        ] {
            let before = line(before);
            let new = ShapeLine::new(&before).unwrap().with_size_on("+x", size);
            assert_eq!(new, line(after));
        }
        for (before, shift, after) in [
            (
                " shift 0.5 1",
                [0.5, 0.25],
                " shift 0.5 1  shift-on +x 0.5 0.25",
            ),
            (" shift-on +x 0.50 1", [0.5, 0.25], " shift-on +x 0.50 0.25"),
            (
                " shift 0.5 1 shift-on +x 0 1 fit",
                [0.5, 1.0],
                " shift 0.5 1 fit",
            ),
            (
                " shift-on +x 0 1 shift-on -x 0 1",
                [0.0, 0.0],
                " shift-on -x 0 1",
            ),
        ] {
            let before = line(before);
            let new = ShapeLine::new(&before).unwrap().with_shift_on("+x", shift);
            assert_eq!(new, line(after));
        }
        let words = "tile-on +x 1  on +x b  shift-on +x 1 0  shift-on 1,0,1 1 0  tile-on -x 1";
        let shape = format!("{BOX}  {words}");
        let shape = ShapeLine::new(&shape).unwrap();
        let one = format!("{BOX}  on +x b  shift-on 1,0,1 1 0  tile-on -x 1");
        assert_eq!(shape.without_own_numbers(Some("+x")), one);
        assert_eq!(shape.without_own_numbers(None), format!("{BOX}  on +x b"));
        // Other paint leaves the numbers alone.
        let painted = shape.painted(None, "c").unwrap();
        let expected = format!("{BOX}  {words}").replace("texture tile-on", "texture c");
        assert_eq!(painted, expected.replace("  on +x b", ""));
    }

    #[test]
    fn only_boxes_along_the_axes_have_bounds() {
        let bounds = |text| ShapeLine::new(text).unwrap().bounds();
        let found = bounds("box min 0 0 0 min 1 1 1 max 2 2 2 texture turn");
        assert_eq!(found, Some((Vec3::ONE, Vec3::ONE * 2.0)));
        assert_eq!(bounds("box min 0 0 0 max 2 2 2 turn 30 texture a"), None);
        let straight = "box min 0 0 0 max 2 2 2 turn 30 turn 0 texture a";
        assert_eq!(bounds(straight), Some((Vec3::ZERO, Vec3::ONE * 2.0)));
        assert_eq!(bounds("hull at 0 0 0 at 1 1 1 texture a"), None);
        for wrong in [
            "box min 0 0",
            "box min 0 0 # 1",
            "box min 0 0 nan",
            "box turn",
            "",
        ] {
            assert!(ShapeLine::new(wrong).is_none(), "{wrong}");
        }
    }

    #[test]
    fn new_boxes_are_written_without_needless_digits() {
        let (min, max) = (
            Vec3::new(-0.0, 3.0 * 0.1, -4.0),
            Vec3::new(1.0, 500.1, 0.25),
        );
        let line = shape_line("box", min, max, "tiles");
        assert_eq!(line, "box min 0 0.3 -4  max 1 500.1 0.25  texture tiles");
    }
}
