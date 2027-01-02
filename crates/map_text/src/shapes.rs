// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The statements that make solid shapes: what they have in common, boxes and
//! wedges.

use crate::{
    DEFAULT_TILE, Mistake, Statement, Words, check_room, corners, curves, follow, hull, need,
    sweeps, texture_index,
};
use glam::{DVec3, Vec2, Vec3, Vec4};
use map_api::hull::MAX_POINTS;
use map_api::*;
use std::borrow::Cow;

/// How often a texture can go around a curve.
pub const MAX_WRAP: usize = 1000;

/// What a map calls the sides of a box or wedge that can have a texture of their
/// own, by where they look before the shape is turned. A wedge has a slope too.
const SIDES: [(&str, Vec3); 6] = [
    ("+x", Vec3::X),
    ("-x", Vec3::NEG_X),
    ("+y", Vec3::Y),
    ("-y", Vec3::NEG_Y),
    ("-z", Vec3::NEG_Z),
    ("+z", Vec3::Z),
];
const SLOPE: &str = "slope";

/// What a statement makes.
pub struct Kind(fn(&Options) -> Result<Vec<Brush>, Mistake>);

pub fn kind(statement: &str) -> Option<Kind> {
    Some(Kind(match statement {
        "box" => |options| flat_sided(options, None),
        "wedge" => wedge,
        "cylinder" => curves::cylinder,
        "arch" => curves::arch,
        "sphere" => curves::sphere,
        "hull" => hull::hull,
        "sweep" => sweeps::sweep,
        "repeat" => sweeps::repeat,
        _ => return None,
    }))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Along {
    X,
    Y,
    Z,
}

/// How a texture lies on flat sides.
#[derive(Clone, Copy)]
pub struct Lay {
    pub fit: bool,
    /// Metres that a copy of the texture covers to the right and down.
    pub tile: Vec2,
    pub shift: Vec2,
}

/// What a single side has instead of what the whole shape has.
#[derive(Clone, Copy, Default)]
struct Own {
    texture: Option<usize>,
    tile: Option<f32>,
    shift: Option<Vec2>,
}

/// Everything that a statement can say about its shape.
pub struct Options<'a> {
    min: Option<Vec3>,
    max: Option<Vec3>,
    pub points: Vec<Vec3>,
    rises: Option<Vec3>,
    drops: Option<Vec3>,
    pub along: Along,
    pub sides: Option<usize>,
    pub top: f32,
    /// The path that it follows.
    pub path: Option<&'a NamedPath>,
    /// Of what follows a path, metres on the path. Otherwise degrees.
    pub from: Option<f32>,
    pub to: Option<f32>,
    /// Metres on the path from one to the next.
    pub every: Option<f32>,
    /// How many shapes other lines have.
    used: usize,
    pub thickness: Option<f32>,
    /// `None` leaves it to the shape.
    pub smooth: Option<bool>,
    texture: usize,
    /// By the word for the side. None comes twice.
    own: Vec<(&'a str, Own)>,
    pub lay: Lay,
    pub wrap: Option<usize>,
    turn: f32,
    pitch: f32,
    roll: f32,
}

impl Kind {
    /// `used` is how many shapes other lines have. Returns the shapes, the name of the entity they belong to, if any,
    /// and whether they block light there. The shapes know themselves whether they are `unseen`.
    pub(crate) fn make<'a>(
        &self,
        known: &Statement,
        map: &mut Map,
        words: &mut Words<'a>,
        (line, used): (usize, usize),
    ) -> Result<(Vec<Brush>, Option<String>, bool), Mistake> {
        let path = match known.follows_path() {
            true => Some(follow(map, line, words)?),
            false => None,
        };
        let is_sweep = known.name == "sweep";
        let (mut texture, mut entity, mut shadow, mut unseen) = (None, None, false, false);
        // The last one of each side counts.
        let mut on: Vec<(&str, &str)> = Vec::new();
        let (mut tile, mut tile_v) = (DEFAULT_TILE, None);
        let mut options = Options {
            min: None,
            max: None,
            points: Vec::new(),
            rises: None,
            drops: None,
            along: Along::Z,
            sides: None,
            top: 1.0,
            path: None,
            from: None,
            to: None,
            every: None,
            used,
            thickness: None,
            smooth: None,
            texture: 0,
            own: Vec::new(),
            lay: Lay {
                fit: false,
                tile: Vec2::ZERO,
                shift: Vec2::ZERO,
            },
            wrap: None,
            turn: 0.0,
            pitch: 0.0,
            roll: 0.0,
        };
        while let Some(name) = known.next(words)? {
            match name {
                "min" if is_sweep => options.min = Some(corner(words, "min")?),
                "max" if is_sweep => options.max = Some(corner(words, "max")? + Vec3::X),
                "min" => options.min = Some(words.point("min")?),
                "max" => options.max = Some(words.point("max")?),
                "at" => {
                    if options.points.len() == MAX_POINTS {
                        return Err(format!("a hull has up to {} points", MAX_POINTS).into());
                    }
                    options.points.push(words.point("at")?);
                }
                "texture" => texture = Some(words.word("texture")?),
                "on" => {
                    let side = side_name(known, words, "on")?;
                    options.own(side)?;
                    let texture = words.word("the texture after on")?;
                    on.retain(|(other, _)| *other != side);
                    on.push((side, texture));
                }
                "tile-on" => {
                    let side = side_name(known, words, "tile-on")?;
                    let size = words.number("the size after tile-on", 0.01, MAX_COORDINATE)?;
                    options.own(side)?.tile = Some(size);
                }
                "shift-on" => {
                    let side = side_name(known, words, "shift-on")?;
                    options.own(side)?.shift = Some(shift(words, "the shift after shift-on")?);
                }
                "tile" => {
                    tile = words.number("tile", 0.01, MAX_COORDINATE)?;
                    options.lay.fit = false;
                }
                "tile-v" => {
                    tile_v = Some(words.number("tile-v", 0.01, MAX_COORDINATE)?);
                    options.lay.fit = false;
                }
                "fit" => {
                    options.lay.fit = true;
                    options.wrap = None;
                    tile_v = None;
                }
                "wrap" => {
                    options.wrap = Some(whole_number(words, "wrap", 1, MAX_WRAP)?);
                    options.lay.fit = false;
                }
                "shift" => options.lay.shift = shift(words, "shift")?,
                "entity" => entity = Some(words.text("the name of the entity")?),
                "shadow" => shadow = true,
                "unseen" => unseen = true,
                "turn" => options.turn = angle(words, "turn")?,
                "pitch" => options.pitch = angle(words, "pitch")?,
                "roll" => options.roll = angle(words, "roll")?,
                "rises" => options.rises = Some(side(words, "rises")?),
                "drops" => options.drops = Some(side(words, "drops")?),
                "along" => options.along = along(words)?,
                "sides" if is_sweep => {
                    options.sides = Some(whole_number(words, "sides", 1, sweeps::MAX_SIDES)?);
                }
                "sides" => {
                    let sides = whole_number(words, "sides", 3, curves::MAX_SIDES)?;
                    options.sides = Some(sides);
                }
                "top" => options.top = words.number("top", 0.0, 1.0)?,
                "from" if path.is_some() => options.from = Some(distance(words, "from")?),
                "to" if path.is_some() => options.to = Some(distance(words, "to")?),
                "every" => options.every = Some(every(words)?),
                "from" => options.from = Some(angle(words, "from")?),
                "to" => options.to = Some(angle(words, "to")?),
                "thickness" => {
                    let thickness = words.number("thickness", 0.001, MAX_COORDINATE)?;
                    options.thickness = Some(thickness);
                }
                "smooth" => options.smooth = Some(true),
                "sharp" => options.smooth = Some(false),
                _ => return Err(known.unknown(name)),
            }
        }
        options.texture = texture_index(map, need(texture, "texture")?)?;
        for (side, texture) in on {
            options.own(side)?.texture = Some(texture_index(map, texture)?);
        }
        options.lay.tile = Vec2::new(tile, tile_v.unwrap_or(tile));
        options.path = path.map(|path| &map.paths[path]);
        if shadow && unseen {
            return Err(Mistake::new(
                "a shape that is unseen holds no light back".into(),
                "leave out shadow or unseen",
            ));
        }
        let mut shapes = (self.0)(&options)?;
        for shape in &mut shapes {
            shape.unseen = unseen;
        }
        Ok((shapes, entity, shadow))
    }
}

/// The word for a side after `option`. Whether the shape has it, only its faces
/// tell.
pub fn side_name<'a>(
    known: &Statement,
    words: &mut Words<'a>,
    option: &str,
) -> Result<&'a str, Mistake> {
    let what = format!("the side after {option}");
    let word = words.word(&what)?;
    if SIDES.iter().any(|(name, _)| *name == word) {
        return Ok(word);
    }
    let is_hull = known.name == "hull";
    let other = match is_hull {
        true => "a direction such as 0.7,0,0.7",
        false => SLOPE,
    };
    if is_hull && word.contains(',') {
        hull::direction(word, &what)?;
    } else if is_hull || word != SLOPE {
        let sides = "+x, -x, +y, -y, +z, -z";
        return Err(format!("{what} must be {sides} or {other}, not {word:?}").into());
    }
    Ok(word)
}

/// Of something seen along a path: to the left, and up.
fn corner(words: &mut Words, what: &str) -> Result<Vec3, String> {
    let mut number = || words.number(what, -MAX_COORDINATE, MAX_COORDINATE);
    Ok(Vec3::new(0.0, number()?, number()?))
}

/// On a path.
pub fn distance(words: &mut Words, what: &str) -> Result<f32, String> {
    words.number(what, 0.0, sweeps::MAX_ALONG)
}

pub fn every(words: &mut Words) -> Result<f32, String> {
    words.number("every", sweeps::MIN_EVERY, MAX_COORDINATE)
}

pub fn angle(words: &mut Words, what: &str) -> Result<f32, String> {
    words.number(what, -360.0, 360.0)
}

pub fn whole_number(
    words: &mut Words,
    what: &str,
    min: usize,
    max: usize,
) -> Result<usize, String> {
    let word = words.word(what)?;
    match word.parse::<usize>() {
        Ok(n) if (min..=max).contains(&n) => Ok(n),
        Ok(_) => Err(format!("{what} must be from {min} to {max}, not {word}")),
        Err(_) => Err(format!("{what} must be a whole number, not {word:?}")),
    }
}

fn side(words: &mut Words, what: &str) -> Result<Vec3, String> {
    match words.word(what)? {
        "+x" => Ok(Vec3::X),
        "-x" => Ok(Vec3::NEG_X),
        "+y" => Ok(Vec3::Y),
        "-y" => Ok(Vec3::NEG_Y),
        other => Err(format!("{what} must be +x, -x, +y or -y, not {other:?}")),
    }
}

fn shift(words: &mut Words, what: &str) -> Result<Vec2, String> {
    let mut shift = || words.number(what, -MAX_COORDINATE, MAX_COORDINATE);
    Ok(Vec2::new(shift()?, shift()?))
}

/// The direction of a side by its name. None for a slope, and for other words.
pub fn axis(name: &str) -> Option<Vec3> {
    let (_, axis) = SIDES.iter().find(|(other, _)| *other == name)?;
    Some(*axis)
}

/// The name of a side that looks exactly along an axis.
pub fn axis_name(way: Vec3) -> Option<&'static str> {
    let (name, _) = SIDES.iter().find(|(_, axis)| *axis == way)?;
    Some(name)
}

pub fn no_side(side: &str, names: &[&str]) -> Mistake {
    let fix = format!("name one of its sides: {}", names.join(", "));
    Mistake::new(format!("this shape has no side {side}"), fix)
}

fn along(words: &mut Words) -> Result<Along, String> {
    match words.word("along")? {
        "x" => Ok(Along::X),
        "y" => Ok(Along::Y),
        "z" => Ok(Along::Z),
        other => Err(format!("along must be x, y or z, not {other:?}")),
    }
}

/// A face before the shape is turned.
pub struct Outline {
    /// Counter-clockwise, seen from outside.
    pub corners: Vec<Vec3>,
    /// None for that of the shape.
    pub texture: Option<usize>,
    /// Where a curve faces at each corner. Empty if the face is flat.
    pub normals: Vec<Vec3>,
    /// As in `Paint`.
    pub u: Vec4,
    pub v: Vec4,
}

impl<'a> Options<'a> {
    /// What this side has of its own, to add to it.
    fn own(&mut self, side: &'a str) -> Result<&mut Own, String> {
        let known = self.own.iter().position(|(other, _)| *other == side);
        if known.is_none() {
            if self.own.len() == MAX_FACES {
                return Err(format!("a shape has up to {MAX_FACES} sides"));
            }
            self.own.push((side, Own::default()));
        }
        let at = known.unwrap_or(self.own.len() - 1);
        Ok(&mut self.own[at].1)
    }

    /// The words for sides that have something of their own.
    pub fn named_sides(&self) -> impl Iterator<Item = &'a str> {
        self.own.iter().map(|(side, _)| *side)
    }

    /// Whether the shape has all sides that the map names.
    pub fn check_sides(&self, names: &[&str]) -> Result<(), Mistake> {
        let unknown = self.named_sides().find(|side| !names.contains(side));
        unknown.map_or(Ok(()), |side| Err(no_side(side, names)))
    }

    /// Whether the map can have as many shapes more.
    pub fn check_room(&self, needed: usize) -> Result<(), Mistake> {
        check_room(needed, self.used, MAX_BRUSHES, "shapes")
    }

    /// The texture of a flat side, if it has one of its own, and how it lies.
    pub fn side(&self, name: Option<&str>) -> (Option<usize>, Lay) {
        let own = self.own.iter().find(|(side, _)| Some(*side) == name);
        let own = own.map_or(Own::default(), |(_, own)| *own);
        let mut lay = self.lay;
        if let Some(size) = own.tile {
            (lay.fit, lay.tile) = (false, Vec2::splat(size));
        }
        lay.shift = own.shift.unwrap_or(lay.shift);
        (own.texture, lay)
    }

    pub fn bounds(&self) -> Result<(Vec3, Vec3), String> {
        corners(self.min, self.max)
    }

    /// The shape with these faces, turned around `middle`.
    pub fn brush(
        &self,
        middle: Vec3,
        faces: &[Outline],
        is_smooth: bool,
    ) -> Result<Brush, Mistake> {
        let rotation = Rotation::new(self);
        let place = |p: &Vec3| middle + rotation.apply(*p - middle);
        let outlines = faces.iter().map(|face| {
            let corners = face.corners.iter().map(place).collect();
            let texture = face.texture.unwrap_or(self.texture);
            (
                corners,
                self.paint(texture, &rotation, [middle; 2], face.u, face.v),
            )
        });
        let outlines: Vec<_> = outlines.collect();
        if !is_smooth {
            return Ok(Brush::from_outlines(outlines)?);
        }
        let mut brush = Brush::from_outlines(outlines.clone())?;
        brush.curve(|face, corner| {
            let same = |(corners, _): &(Vec<Vec3>, _)| corners == face.corners();
            let normals = &faces[outlines.iter().position(same)?].normals;
            let at = face.corners().iter().position(|c| *c == corner)?;
            Some(rotation.apply(*normals.get(at)?))
        });
        Ok(brush)
    }

    /// `middle` is what the shape turns around, and where that comes to.
    fn paint(
        &self,
        texture: usize,
        rotation: &Rotation,
        [middle, place]: [Vec3; 2],
        u: Vec4,
        v: Vec4,
    ) -> Paint {
        Paint {
            texture,
            u: rotation.turned(u, middle, place),
            v: rotation.turned(v, middle, place),
        }
    }
}

impl Lay {
    /// The paint of a flat face, which `fit` stretches over this box.
    pub fn flat(&self, normal: Vec3, (min, max): (Vec3, Vec3)) -> (Vec4, Vec4) {
        let (right, down) = paint_axes(normal);
        let axis = |way, tile, shift| self.straight(way, tile, shift, (min, max));
        (
            axis(right, self.tile.x, self.shift.x),
            axis(down, self.tile.y, self.shift.y),
        )
    }

    /// One coordinate of a texture that lies straight along `way`, which is an axis
    /// or its opposite.
    pub fn straight(&self, way: Vec3, tile: f32, shift: f32, (min, max): (Vec3, Vec3)) -> Vec4 {
        if !self.fit {
            return (way * (1.0 / tile)).extend(shift);
        }
        let (size, middle) = (max - min, (min + max) / 2.0);
        let extent = way.abs().dot(size);
        (way * (1.0 / extent)).extend(0.5 - way.dot(middle) / extent + shift)
    }
}

/// `f32::sin` and `Quat` differ between systems, and maps must not.
pub struct Rotation {
    /// Sine and cosine.
    turn: (f32, f32),
    pitch: (f32, f32),
    roll: (f32, f32),
}

impl Rotation {
    fn new(options: &Options) -> Self {
        Self::degrees(options.turn, options.pitch, options.roll)
    }

    pub fn degrees(turn: f32, pitch: f32, roll: f32) -> Self {
        Self {
            turn: libm::sincosf(turn.to_radians()),
            pitch: libm::sincosf(pitch.to_radians()),
            roll: libm::sincosf(roll.to_radians()),
        }
    }

    /// Turns +X to this direction, which is 1 long and not upright, and keeps +Y level.
    pub fn towards(way: DVec3) -> Self {
        let level = way.truncate().length();
        let turn = way.truncate() / level;
        Self {
            turn: (turn.y as f32, turn.x as f32),
            pitch: (-way.z as f32, level as f32),
            roll: (0.0, 1.0),
        }
    }

    pub fn apply(&self, v: Vec3) -> Vec3 {
        let ((st, ct), (sp, cp), (sr, cr)) = (self.turn, self.pitch, self.roll);
        let v = Vec3::new(v.x, v.y * cr - v.z * sr, v.y * sr + v.z * cr);
        let v = Vec3::new(v.x * cp + v.z * sp, v.y, -v.x * sp + v.z * cp);
        Vec3::new(v.x * ct - v.y * st, v.x * st + v.y * ct, v.z)
    }

    /// The same function of a point that was then turned around `middle`, which came to
    /// `place`.
    fn turned(&self, before: Vec4, middle: Vec3, place: Vec3) -> Vec4 {
        let along = before.truncate();
        let after = self.apply(along);
        after.extend(before.w + along.dot(middle) - after.dot(place))
    }
}

/// Which way a wedge gets thicker or deeper, and whether its slope is below.
#[derive(Clone, Copy)]
struct Slope {
    way: Vec3,
    is_below: bool,
}

fn wedge(options: &Options) -> Result<Vec<Brush>, Mistake> {
    let slope = |way, is_below| Slope { way, is_below };
    let slope = match (options.rises, options.drops) {
        (Some(_), Some(_)) => return Err("a wedge cannot have both rises and drops".into()),
        (Some(way), None) => slope(way, false),
        (None, Some(way)) => slope(way, true),
        (None, None) => return Err("rises is missing".into()),
    };
    flat_sided(options, Some(slope))
}

/// A box, or the part of it on one side of a slope.
fn flat_sided(options: &Options, slope: Option<Slope>) -> Result<Vec<Brush>, Mistake> {
    let (min, max) = options.bounds()?;
    let middle = (min + max) / 2.0;
    let rotation = Rotation::new(options);
    let brush = flat_brush(options, slope, &rotation, [middle; 2])?;
    Ok(vec![brush])
}

/// A box that is given around a point of a path, turned and moved to that point.
pub fn repeated_box(options: &Options, rotation: &Rotation, to: Vec3) -> Result<Brush, Mistake> {
    flat_brush(options, None, rotation, [Vec3::ZERO, to])
}

/// The first of `around` is what the shape turns around, and the second where that comes to.
fn flat_brush(
    options: &Options,
    slope: Option<Slope>,
    rotation: &Rotation,
    around: [Vec3; 2],
) -> Result<Brush, Mistake> {
    let (min, max) = options.bounds()?;
    let (size, middle) = (max - min, (min + max) / 2.0);
    let mut normals = SIDES.to_vec();
    if let Some(Slope { way, is_below }) = slope {
        // `-Vec3::Z` has other signs of 0 than `NEG_Z`, and so gives other bytes.
        let up = if is_below { -Vec3::Z } else { Vec3::Z };
        normals.retain(|(_, normal)| *normal != -way && *normal != up);
        // It climbs the full height over the full length.
        let normal = up * size.dot(way.abs()) - way * size.z;
        normals.push((SLOPE, normal.normalize()));
    }
    let names: Vec<_> = normals.iter().map(|(name, _)| *name).collect();
    options.check_sides(&names)?;
    let sides = normals.iter().map(|&(name, normal)| {
        // The furthest point of the box along the normal, except that a slope goes
        // through the middle.
        let distance = if normal.abs().max_element() < 0.999_999 {
            normal.dot(middle)
        } else {
            normal.dot(middle) + normal.abs().dot(size) / 2.0
        };
        let plane = rotation.turned(normal.extend(-distance), around[0], around[1]);
        let plane = Plane {
            normal: plane.truncate(),
            distance: -plane.w,
        };
        let (texture, lay) = options.side(Some(name));
        let (u, v) = lay.flat(normal, (min, max));
        let texture = texture.unwrap_or(options.texture);
        (plane, options.paint(texture, rotation, around, u, v))
    });
    let mut brush = Brush::new(&sides.collect::<Vec<_>>())?;
    brush.name_sides(|face| {
        let along = |normal| face.plane.normal.dot(rotation.apply(normal));
        let nearest = normals
            .iter()
            .max_by(|a, b| along(a.1).total_cmp(&along(b.1)));
        nearest.map(|(name, _)| Cow::Borrowed(*name))
    });
    if let (Some(Slope { way, is_below }), Some(true)) = (slope, options.smooth) {
        // A quarter of an ellipse: upright at the thin end, and level at the other.
        let up = if is_below { Vec3::NEG_Z } else { Vec3::Z };
        let (thin, thick) = (rotation.apply(-way), rotation.apply(up));
        brush.curve(|face, corner| {
            let normal = face.plane.normal;
            let is_slope = normal.dot(thin) > 1e-6 && normal.dot(thick) > 1e-6;
            let is_thin = (corner - around[1]).dot(thin) > 0.0;
            is_slope.then_some(if is_thin { thin } else { thick })
        });
    }
    Ok(brush)
}
