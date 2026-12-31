// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The statements that make solid shapes: what they have in common, boxes and
//! wedges.

use crate::{DEFAULT_TILE, Mistake, Words, corners, curves, hull, need, texture_index};
use glam::{Vec2, Vec3, Vec4};
use map_api::*;

/// How often a texture can go around a curve.
const MAX_WRAP: usize = 1000;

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

/// What a statement makes, and which values it takes.
pub struct Kind {
    /// With its article.
    name: &'static str,
    options: &'static [&'static str],
    build: fn(&Options) -> Result<Vec<Brush>, Mistake>,
}

pub fn kind(statement: &str) -> Option<&'static Kind> {
    Some(match statement {
        "box" => &Kind {
            name: "a box",
            options: &[
                "min", "max", "texture", "on", "tile", "tile-v", "fit", "shift", "turn", "pitch",
                "roll", "entity",
            ],
            build: |options| flat_sided(options, None),
        },
        "wedge" => &Kind {
            name: "a wedge",
            options: &[
                "min", "max", "texture", "on", "rises", "drops", "smooth", "sharp", "tile",
                "tile-v", "fit", "shift", "turn", "pitch", "roll", "entity",
            ],
            build: wedge,
        },
        "cylinder" => &Kind {
            name: "a cylinder",
            options: &[
                "min", "max", "texture", "along", "sides", "top", "smooth", "sharp", "wrap",
                "tile", "tile-v", "fit", "shift", "turn", "pitch", "roll", "entity",
            ],
            build: curves::cylinder,
        },
        "arch" => &Kind {
            name: "an arch",
            options: &[
                "min",
                "max",
                "texture",
                "along",
                "from",
                "to",
                "thickness",
                "sides",
                "smooth",
                "sharp",
                "wrap",
                "tile",
                "tile-v",
                "fit",
                "shift",
                "turn",
                "pitch",
                "roll",
                "entity",
            ],
            build: curves::arch,
        },
        "sphere" => &Kind {
            name: "a sphere",
            options: &[
                "min", "max", "texture", "sides", "smooth", "sharp", "wrap", "tile", "tile-v",
                "fit", "shift", "turn", "pitch", "roll", "entity",
            ],
            build: curves::sphere,
        },
        "hull" => &Kind {
            name: "a hull",
            options: &["at", "texture", "tile", "tile-v", "fit", "shift", "entity"],
            build: hull::hull,
        },
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Along {
    X,
    Y,
    Z,
}

/// Everything that a statement can say about its shape.
pub struct Options {
    min: Option<Vec3>,
    max: Option<Vec3>,
    pub points: Vec<Vec3>,
    rises: Option<Vec3>,
    drops: Option<Vec3>,
    pub along: Along,
    pub sides: Option<usize>,
    pub top: f32,
    /// In degrees.
    pub from: Option<f32>,
    pub to: Option<f32>,
    pub thickness: Option<f32>,
    /// `None` leaves it to the shape.
    pub smooth: Option<bool>,
    texture: usize,
    /// The sides with another texture.
    on: Vec<(&'static str, usize)>,
    pub fit: bool,
    pub wrap: Option<usize>,
    /// Metres that a copy of the texture covers to the right and down.
    pub tile: Vec2,
    pub shift: Vec2,
    turn: f32,
    pitch: f32,
    roll: f32,
}

impl Kind {
    /// Returns the shapes, and the name of the entity they belong to, if any.
    pub(crate) fn make(
        &self,
        map: &mut Map,
        words: &mut Words,
    ) -> Result<(Vec<Brush>, Option<String>), Mistake> {
        let (mut texture, mut entity) = (None, None);
        let mut on: Vec<(&'static str, &str)> = Vec::new();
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
            from: None,
            to: None,
            thickness: None,
            smooth: None,
            texture: 0,
            on: Vec::new(),
            fit: false,
            wrap: None,
            tile: Vec2::ZERO,
            shift: Vec2::ZERO,
            turn: 0.0,
            pitch: 0.0,
            roll: 0.0,
        };
        while let Some(name) = words.next() {
            if !self.options.contains(&name) {
                return Err(self.unknown(name));
            }
            match name {
                "min" => options.min = Some(words.point("min")?),
                "max" => options.max = Some(words.point("max")?),
                "at" => {
                    if options.points.len() == hull::MAX_POINTS {
                        return Err(format!("a hull has up to {} points", hull::MAX_POINTS).into());
                    }
                    options.points.push(words.point("at")?);
                }
                "texture" => texture = Some(words.word("texture")?),
                "on" => {
                    let side = side_name(words)?;
                    let texture = words.word("the texture after on")?;
                    // The last one counts.
                    on.retain(|(other, _)| *other != side);
                    on.push((side, texture));
                }
                "tile" => {
                    tile = words.number("tile", 0.01, MAX_COORDINATE)?;
                    options.fit = false;
                }
                "tile-v" => {
                    tile_v = Some(words.number("tile-v", 0.01, MAX_COORDINATE)?);
                    options.fit = false;
                }
                "fit" => {
                    options.fit = true;
                    options.wrap = None;
                    tile_v = None;
                }
                "wrap" => {
                    options.wrap = Some(whole_number(words, "wrap", 1, MAX_WRAP)?);
                    options.fit = false;
                }
                "shift" => {
                    let mut shift = || words.number("shift", -MAX_COORDINATE, MAX_COORDINATE);
                    options.shift = Vec2::new(shift()?, shift()?);
                }
                "entity" => entity = Some(words.text("the name of the entity")?),
                "turn" => options.turn = angle(words, "turn")?,
                "pitch" => options.pitch = angle(words, "pitch")?,
                "roll" => options.roll = angle(words, "roll")?,
                "rises" => options.rises = Some(side(words, "rises")?),
                "drops" => options.drops = Some(side(words, "drops")?),
                "along" => options.along = along(words)?,
                "sides" => {
                    let sides = whole_number(words, "sides", 3, curves::MAX_SIDES)?;
                    options.sides = Some(sides);
                }
                "top" => options.top = words.number("top", 0.0, 1.0)?,
                "from" => options.from = Some(angle(words, "from")?),
                "to" => options.to = Some(angle(words, "to")?),
                "thickness" => {
                    let thickness = words.number("thickness", 0.001, MAX_COORDINATE)?;
                    options.thickness = Some(thickness);
                }
                "smooth" => options.smooth = Some(true),
                "sharp" => options.smooth = Some(false),
                _ => return Err(self.unknown(name)),
            }
        }
        options.texture = texture_index(map, need(texture, "texture")?)?;
        for (side, texture) in on {
            options.on.push((side, texture_index(map, texture)?));
        }
        options.tile = Vec2::new(tile, tile_v.unwrap_or(tile));
        Ok(((self.build)(&options)?, entity))
    }

    fn unknown(&self, option: &str) -> Mistake {
        let Self { name, options, .. } = self;
        let fix = match options {
            [first @ .., last] => format!("{name} has {} and {last}", first.join(", ")),
            [] => String::new(),
        };
        Mistake::new(format!("this shape has no {option:?}"), fix)
    }
}

fn angle(words: &mut Words, what: &str) -> Result<f32, String> {
    words.number(what, -360.0, 360.0)
}

fn whole_number(words: &mut Words, what: &str, min: usize, max: usize) -> Result<usize, String> {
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

fn side_name(words: &mut Words) -> Result<&'static str, String> {
    let word = words.word("the side after on")?;
    let mut names = SIDES.iter().map(|(name, _)| *name).chain([SLOPE]);
    names.find(|name| *name == word).ok_or_else(|| {
        format!("the side after on must be +x, -x, +y, -y, +z, -z or slope, not {word:?}")
    })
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
    /// Where a curve faces at each corner. Empty if the face is flat.
    pub normals: Vec<Vec3>,
    /// As in `Paint`.
    pub u: Vec4,
    pub v: Vec4,
}

impl Options {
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
            (
                corners,
                self.paint(self.texture, &rotation, middle, face.u, face.v),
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

    fn paint(&self, texture: usize, rotation: &Rotation, middle: Vec3, u: Vec4, v: Vec4) -> Paint {
        Paint {
            texture,
            u: rotation.turned(u, middle),
            v: rotation.turned(v, middle),
        }
    }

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
struct Rotation {
    /// Sine and cosine.
    turn: (f32, f32),
    pitch: (f32, f32),
    roll: (f32, f32),
}

impl Rotation {
    fn new(options: &Options) -> Self {
        Self {
            turn: libm::sincosf(options.turn.to_radians()),
            pitch: libm::sincosf(options.pitch.to_radians()),
            roll: libm::sincosf(options.roll.to_radians()),
        }
    }

    fn apply(&self, v: Vec3) -> Vec3 {
        let ((st, ct), (sp, cp), (sr, cr)) = (self.turn, self.pitch, self.roll);
        let v = Vec3::new(v.x, v.y * cr - v.z * sr, v.y * sr + v.z * cr);
        let v = Vec3::new(v.x * cp + v.z * sp, v.y, -v.x * sp + v.z * cp);
        Vec3::new(v.x * ct - v.y * st, v.x * st + v.y * ct, v.z)
    }

    /// The same function of a point that was then turned around `middle`.
    fn turned(&self, before: Vec4, middle: Vec3) -> Vec4 {
        let along = before.truncate();
        let after = self.apply(along);
        after.extend(before.w + along.dot(middle) - after.dot(middle))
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
    let has = |side| normals.iter().any(|(name, _)| *name == side);
    if let Some((side, _)) = options.on.iter().find(|(side, _)| !has(*side)) {
        let names: Vec<_> = normals.iter().map(|(name, _)| *name).collect();
        let fix = format!("after on, name one of its sides: {}", names.join(", "));
        return Err(Mistake::new(format!("this shape has no side {side}"), fix));
    }
    let rotation = Rotation::new(options);
    let sides = normals.iter().map(|&(name, normal)| {
        // The furthest point of the box along the normal, except that a slope goes
        // through the middle.
        let distance = if normal.abs().max_element() < 0.999_999 {
            normal.dot(middle)
        } else {
            normal.dot(middle) + normal.abs().dot(size) / 2.0
        };
        let plane = rotation.turned(normal.extend(-distance), middle);
        let plane = Plane {
            normal: plane.truncate(),
            distance: -plane.w,
        };
        let (u, v) = options.flat(normal, (min, max));
        let own = options.on.iter().find(|(side, _)| *side == name);
        let texture = own.map_or(options.texture, |(_, texture)| *texture);
        (plane, options.paint(texture, &rotation, middle, u, v))
    });
    let mut brush = Brush::new(&sides.collect::<Vec<_>>())?;
    brush.name_sides(|face| {
        let along = |normal| face.plane.normal.dot(rotation.apply(normal));
        let nearest = normals
            .iter()
            .max_by(|a, b| along(a.1).total_cmp(&along(b.1)));
        nearest.map(|(name, _)| *name)
    });
    if let (Some(Slope { way, is_below }), Some(true)) = (slope, options.smooth) {
        // A quarter of an ellipse: upright at the thin end, and level at the other.
        let up = if is_below { Vec3::NEG_Z } else { Vec3::Z };
        let (thin, thick) = (rotation.apply(-way), rotation.apply(up));
        brush.curve(|face, corner| {
            let normal = face.plane.normal;
            let is_slope = normal.dot(thin) > 1e-6 && normal.dot(thick) > 1e-6;
            let is_thin = (corner - middle).dot(thin) > 0.0;
            is_slope.then_some(if is_thin { thin } else { thick })
        });
    }
    Ok(vec![brush])
}

/// Which way the picture's right and down point, seen from outside. Pictures
/// stand upright on walls, and their top points to +Y on floors and ceilings.
fn paint_axes(normal: Vec3) -> (Vec3, Vec3) {
    let n = normal.abs();
    let (facing, up) = if n.z >= n.x && n.z >= n.y {
        (Vec3::Z * normal.z.signum(), Vec3::Y)
    } else if n.x >= n.y {
        (Vec3::X * normal.x.signum(), Vec3::Z)
    } else {
        (Vec3::Y * normal.y.signum(), Vec3::Z)
    };
    ((-facing).cross(up), -up)
}
