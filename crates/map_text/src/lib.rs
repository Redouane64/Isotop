// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Isotope's own map format: text that people and coding agents can write, and
//! that Git can compare. `docs/maps.md` describes it.

use glam::{Vec2, Vec3, Vec4};
use map_api::*;
use modules::{Module, Provides, RegisterError, Registry};
use std::collections::HashMap;

pub const FORMAT: Format = Format {
    name: "isotope-map",
    parse,
};

pub struct TextModule;

impl Module for TextModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "map_text",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Only("map format")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.provide(FORMAT)
    }
}

/// Metres that one copy of a texture covers unless the map says otherwise.
const DEFAULT_TILE: f32 = 2.0;
/// The radius of a lamp in metres, unless the map says otherwise.
const DEFAULT_LIGHT_SIZE: f32 = 0.1;
/// The angle of a spotlight in degrees, from edge to edge.
const DEFAULT_CONE: f32 = 60.0;
/// The part of that angle with the full light. The rest gets darker outwards.
const FULL_CONE: f32 = 0.6;
const MAX_MESSAGE: usize = 200;

/// What is wrong with a line.
struct Mistake {
    message: String,
    fix: Option<&'static str>,
}

impl Mistake {
    fn new(message: String, fix: &'static str) -> Self {
        let fix = Some(fix);
        Self { message, fix }
    }

    fn on(self, line: usize) -> MapError {
        MapError {
            line: Some(line),
            // It repeats words from the file, which can be megabytes long.
            message: self.message.chars().take(MAX_MESSAGE).collect(),
            fix: self.fix.map(String::from),
        }
    }
}

impl From<String> for Mistake {
    fn from(message: String) -> Self {
        Self { message, fix: None }
    }
}

impl From<&str> for Mistake {
    fn from(message: &str) -> Self {
        String::from(message).into()
    }
}

pub fn parse(bytes: &[u8]) -> Result<Map, MapError> {
    let whole = |message: &str| MapError {
        line: None,
        message: message.into(),
        fix: None,
    };
    if bytes.len() > MAX_FILE_BYTES {
        return Err(whole("the file is too large"));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| whole("the file is not UTF-8 text"))?;
    let mut map = Map::default();
    let mut parts = Vec::new();
    let mut has_header = false;
    for (i, line) in text.lines().enumerate() {
        let mut words = Words(without_comment(line));
        let Some(first) = words.next() else {
            continue;
        };
        let result = if has_header {
            statement(&mut map, &mut parts, i + 1, first, &mut words)
        } else {
            has_header = true;
            header(first, &mut words)
        };
        result.map_err(|mistake| mistake.on(i + 1))?;
    }
    if !has_header {
        return Err(MapError {
            fix: Some(FIRST_LINE.into()),
            ..whole("the file is empty")
        });
    }
    if map.spawns.is_empty() {
        return Err(MapError {
            fix: Some("add a line such as: spawn at 0 0 0".into()),
            ..whole("there is no spawn, so nobody could join")
        });
    }
    add_movers(&mut map, parts)?;
    Ok(map)
}

/// A shape that names the entity it belongs to, which can come later in the file.
struct EntityPart {
    line: usize,
    entity: String,
    brush: Brush,
}

fn add_movers(map: &mut Map, parts: Vec<EntityPart>) -> Result<(), MapError> {
    // The entities with each name.
    let mut named: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, entity) in map.entities.iter().enumerate() {
        if let Some((_, name)) = entity.properties.iter().find(|(key, _)| key == "name") {
            named.entry(name).or_default().push(i);
        }
    }
    let mut movers: HashMap<usize, usize> = HashMap::new();
    for EntityPart {
        line,
        entity,
        brush,
    } in parts
    {
        let mistake = |what: String, fix| Err(Mistake::new(what, fix).on(line));
        let entity = match named.get(entity.as_str()).map_or(&[][..], Vec::as_slice) {
            [only] => *only,
            [] => {
                return mistake(
                    format!("no entity has the name {entity:?}"),
                    "add a line such as: entity door name NAME",
                );
            }
            _ => {
                return mistake(
                    format!("several entities have the name {entity:?}"),
                    "give each entity with shapes a name of its own",
                );
            }
        };
        let place = *movers.entry(entity).or_insert_with(|| {
            map.movers.push(Mover {
                entity,
                brushes: Vec::new(),
            });
            map.movers.len() - 1
        });
        if map.movers.len() > MAX_MOVERS {
            return Err(Mistake::from("too many entities have shapes").on(line));
        }
        map.movers[place].brushes.push(brush);
    }
    Ok(())
}

/// A `#` in quotes is not a comment.
fn without_comment(line: &str) -> &str {
    let (mut quoted, mut escaped) = (false, false);
    for (i, c) in line.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            '#' if !quoted => return &line[..i],
            _ => {}
        }
    }
    line
}

/// What is left of a line.
struct Words<'a>(&'a str);

impl<'a> Iterator for Words<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        let rest = self.0.trim_start();
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let (word, rest) = rest.split_at(end);
        self.0 = rest;
        (!word.is_empty()).then_some(word)
    }
}

impl<'a> Words<'a> {
    fn word(&mut self, what: &str) -> Result<&'a str, String> {
        self.next().ok_or_else(|| format!("{what} is missing"))
    }

    /// One word, or anything between quotes.
    fn text(&mut self, what: &str) -> Result<String, String> {
        const QUOTES: &str = "quotes go around a whole value";
        let Some(quoted) = self.0.trim_start().strip_prefix('"') else {
            let word = self.word(what)?;
            return match word.contains('"') {
                true => Err(QUOTES.into()),
                false => Ok(word.into()),
            };
        };
        let mut text = String::new();
        let mut chars = quoted.chars();
        loop {
            match chars.next() {
                Some('"') => break,
                Some('\\') => match chars.next() {
                    Some(c @ ('"' | '\\')) => text.push(c),
                    _ => return Err("in quotes, write \\\\ for \\ and \\\" for \"".into()),
                },
                Some(c) => text.push(c),
                None => return Err(format!("{what} has no closing quote")),
            }
        }
        self.0 = chars.as_str();
        match self.0.chars().next() {
            Some(c) if !c.is_whitespace() => Err(QUOTES.into()),
            _ => Ok(text),
        }
    }

    fn number(&mut self, what: &str, min: f32, max: f32) -> Result<f32, String> {
        let word = self.word(what)?;
        match word.parse::<f32>() {
            Ok(n) if (min..=max).contains(&n) => Ok(n),
            Ok(_) => Err(format!("{what} must be from {min} to {max}, not {word}")),
            Err(_) => Err(format!("{what} must be a number, not {word:?}")),
        }
    }

    fn vector(&mut self, what: &str, min: f32, max: f32) -> Result<Vec3, String> {
        Ok(Vec3::new(
            self.number(what, min, max)?,
            self.number(what, min, max)?,
            self.number(what, min, max)?,
        ))
    }

    fn point(&mut self, what: &str) -> Result<Vec3, String> {
        self.vector(what, -MAX_COORDINATE, MAX_COORDINATE)
    }

    /// Written as it looks on a screen, and returned as linear light.
    fn color(&mut self) -> Result<Vec3, String> {
        let color = self.vector("color", 0.0, 255.0)? / 255.0;
        Ok(color * color)
    }

    fn brightness(&mut self) -> Result<f32, String> {
        self.number("brightness", 0.0, 100.0)
    }
}

const FIRST_LINE: &str = "start the file with the line: isotope-map 1";

fn header(first: &str, words: &mut Words) -> Result<(), Mistake> {
    if first != FORMAT.name {
        let message = format!("the first line must be \"{} 1\"", FORMAT.name);
        return Err(Mistake::new(message, FIRST_LINE));
    }
    match words.word("the format version")? {
        "1" => Ok(()),
        other => {
            let message = format!("format version {other} is not supported");
            Err(Mistake::new(message, FIRST_LINE))
        }
    }
}

fn need<T>(value: Option<T>, what: &str) -> Result<T, String> {
    value.ok_or_else(|| format!("{what} is missing"))
}

fn statement(
    map: &mut Map,
    parts: &mut Vec<EntityPart>,
    line: usize,
    kind: &str,
    words: &mut Words,
) -> Result<(), Mistake> {
    match kind {
        "ambient" => {
            map.ambient = words.color()?;
            match words.next() {
                Some(extra) => Err(format!("unexpected {extra:?}").into()),
                None => Ok(()),
            }
        }
        "light" => light(map, words),
        "sky" => sky(map, words),
        "sun" => sun(map, words),
        "spawn" => spawn(map, line, words),
        "entity" => entity(map, line, words),
        "ladder" => ladder(map, words),
        "water" => water(map, words),
        "box" | "wedge" | "cylinder" => {
            let shape = match kind {
                "box" => ShapeKind::Box,
                "wedge" => ShapeKind::Wedge,
                _ => ShapeKind::Cylinder,
            };
            let (brush, entity) = solid(map, shape, words)?;
            if map.brushes.len() + parts.len() == MAX_BRUSHES {
                return Err("too many shapes".into());
            }
            match entity {
                Some(entity) => parts.push(EntityPart {
                    line,
                    entity,
                    brush,
                }),
                None => map.brushes.push(brush),
            }
            Ok(())
        }
        _ => Err(Mistake::new(
            format!("unknown statement {kind:?}"),
            "a statement is ambient, light, sky, sun, spawn, box, wedge, cylinder, ladder, water or entity",
        )),
    }
}

fn light(map: &mut Map, words: &mut Words) -> Result<(), Mistake> {
    let (mut position, mut color, mut brightness, mut radius) = (None, Vec3::ONE, 1.0, None);
    let (mut size, mut toward, mut cone) = (DEFAULT_LIGHT_SIZE, None, None);
    while let Some(name) = words.next() {
        match name {
            "at" => position = Some(words.point("at")?),
            "color" => color = words.color()?,
            "brightness" => brightness = words.brightness()?,
            "radius" => radius = Some(words.number("radius", 0.01, MAX_COORDINATE)?),
            "size" => size = words.number("size", 0.0, 10.0)?,
            "toward" => toward = Some(words.point("toward")?),
            "cone" => cone = Some(words.number("cone", 1.0, 180.0)?),
            _ => {
                return Err(Mistake::new(
                    format!("a light has no {name:?}"),
                    "a light has at, color, brightness, radius, size, toward and cone",
                ));
            }
        }
    }
    if map.lights.len() == MAX_LIGHTS {
        return Err("too many lights".into());
    }
    let position = need(position, "at")?;
    let cone = match (toward, cone) {
        (Some(toward), cone) => {
            let half = cone.unwrap_or(DEFAULT_CONE).to_radians() / 2.0;
            Some(Cone {
                direction: direction(toward - position, "toward must not be where the light is")?,
                edge: libm::cosf(half),
                full: libm::cosf(half * FULL_CONE),
            })
        }
        (None, None) => None,
        (None, Some(_)) => {
            let fix = "add where it shines, such as: toward 0 0 0";
            return Err(Mistake::new("a light with a cone needs toward".into(), fix));
        }
    };
    map.lights.push(Light {
        position,
        color: color * brightness,
        radius: need(radius, "radius")?,
        size,
        cone,
    });
    Ok(())
}

fn direction(way: Vec3, otherwise: &str) -> Result<Vec3, String> {
    way.try_normalize().ok_or_else(|| otherwise.into())
}

fn sky(map: &mut Map, words: &mut Words) -> Result<(), Mistake> {
    let (mut color, mut brightness) = (Vec3::ONE, 1.0);
    while let Some(name) = words.next() {
        match name {
            "color" => color = words.color()?,
            "brightness" => brightness = words.brightness()?,
            "top" => map.backdrop.top = Some(words.color()?),
            "horizon" => map.backdrop.horizon = Some(words.color()?),
            "texture" => {
                let name = words.word("texture")?;
                check_name("a texture", name)?;
                map.backdrop.texture = Some(name.into());
            }
            _ => {
                return Err(Mistake::new(
                    format!("the sky has no {name:?}"),
                    "the sky has color, brightness, top, horizon and texture",
                ));
            }
        }
    }
    map.sky = color * brightness;
    Ok(())
}

fn sun(map: &mut Map, words: &mut Words) -> Result<(), Mistake> {
    let (mut way, mut color, mut brightness) = (None, Vec3::ONE, 1.0);
    while let Some(name) = words.next() {
        match name {
            "direction" => way = Some(words.vector("direction", -1000.0, 1000.0)?),
            "color" => color = words.color()?,
            "brightness" => brightness = words.brightness()?,
            _ => {
                return Err(Mistake::new(
                    format!("the sun has no {name:?}"),
                    "the sun has direction, color and brightness",
                ));
            }
        }
    }
    let way = need(way, "direction")?;
    map.sun = Some(Sun {
        direction: direction(way, "direction must not be 0 0 0")?,
        color: color * brightness,
    });
    Ok(())
}

fn spawn(map: &mut Map, line: usize, words: &mut Words) -> Result<(), Mistake> {
    let (mut position, mut facing) = (None, 0.0);
    while let Some(name) = words.next() {
        match name {
            "at" => position = Some(words.point("at")?),
            "facing" => facing = words.number("facing", -360.0, 360.0)?,
            _ => {
                return Err(Mistake::new(
                    format!("a spawn has no {name:?}"),
                    "a spawn has at and facing",
                ));
            }
        }
    }
    if map.spawns.len() == MAX_SPAWNS {
        return Err("too many spawns".into());
    }
    map.spawns.push(Spawn {
        line: Some(line),
        position: need(position, "at")?,
        yaw: facing.to_radians(),
    });
    Ok(())
}

fn ladder(map: &mut Map, words: &mut Words) -> Result<(), Mistake> {
    let (mut min, mut max, mut facing) = (None, None, None);
    while let Some(name) = words.next() {
        match name {
            "min" => min = Some(words.point("min")?),
            "max" => max = Some(words.point("max")?),
            "facing" => facing = Some(words.number("facing", -360.0, 360.0)?),
            _ => {
                return Err(Mistake::new(
                    format!("a ladder has no {name:?}"),
                    "a ladder has min, max and facing; its rails and rungs are boxes",
                ));
            }
        }
    }
    let (min, max) = corners(min, max)?;
    let (sin, cos) = libm::sincosf(need(facing, "facing")?.to_radians());
    let facing = Vec3::new(cos, sin, 0.0);
    add_volume(map, (min, max), VolumeKind::Ladder { facing })
}

fn water(map: &mut Map, words: &mut Words) -> Result<(), Mistake> {
    let (mut min, mut max, mut texture, mut tile) = (None, None, None, DEFAULT_TILE);
    while let Some(name) = words.next() {
        match name {
            "min" => min = Some(words.point("min")?),
            "max" => max = Some(words.point("max")?),
            "texture" => texture = Some(words.word("texture")?),
            "tile" => tile = words.number("tile", 0.01, MAX_COORDINATE)?,
            _ => {
                return Err(Mistake::new(
                    format!("water has no {name:?}"),
                    "water has min, max, texture and tile",
                ));
            }
        }
    }
    let (min, max) = corners(min, max)?;
    if (max - min).min_element() < MIN_WATER {
        return Err(format!("water must be at least {MIN_WATER} metres in each direction").into());
    }
    let texture = texture_index(map, need(texture, "texture")?)?;
    let (right, down) = paint_axes(Vec3::Z);
    let paint = Paint {
        texture,
        u: (right / tile).extend(0.0),
        v: (down / tile).extend(0.0),
    };
    add_volume(map, (min, max), VolumeKind::Water { paint })
}

fn add_volume(map: &mut Map, (min, max): (Vec3, Vec3), kind: VolumeKind) -> Result<(), Mistake> {
    if map.volumes.len() == MAX_VOLUMES {
        return Err("too many ladders and waters".into());
    }
    map.volumes.push(Volume { min, max, kind });
    Ok(())
}

/// Two corners of an upright box.
fn corners(min: Option<Vec3>, max: Option<Vec3>) -> Result<(Vec3, Vec3), String> {
    let (min, max) = (need(min, "min")?, need(max, "max")?);
    if !min.cmplt(max).all() {
        return Err("every number of min must be below the one of max".into());
    }
    Ok((min, max))
}

fn entity(map: &mut Map, line: usize, words: &mut Words) -> Result<(), Mistake> {
    let type_name = words.word("the type of the entity")?;
    check_name("an entity type", type_name)?;
    let mut properties: Vec<(String, String)> = Vec::new();
    while let Some(name) = words.next() {
        check_name("a property", name)?;
        if properties.iter().any(|(other, _)| other == name) {
            return Err(format!("{name} is there twice").into());
        }
        if properties.len() == MAX_PROPERTIES {
            return Err("too many properties".into());
        }
        let value = words.text(&format!("the value of {name}"))?;
        if value.len() > MAX_VALUE {
            return Err(format!("the value of {name} is too long").into());
        }
        properties.push((name.into(), value));
    }
    if map.entities.len() == MAX_ENTITIES {
        return Err("too many entities".into());
    }
    map.entities.push(Entity {
        line: Some(line),
        type_name: type_name.into(),
        properties,
    });
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ShapeKind {
    Box,
    Wedge,
    Cylinder,
}

const DEFAULT_SIDES: usize = 12;
const MIN_SIDES: usize = 3;
const MAX_SIDES: usize = MAX_FACES - 2;

fn axis_direction(words: &mut Words, what: &str) -> Result<Vec3, String> {
    match words.word(what)? {
        "+x" => Ok(Vec3::X),
        "-x" => Ok(Vec3::NEG_X),
        "+y" => Ok(Vec3::Y),
        "-y" => Ok(Vec3::NEG_Y),
        other => Err(format!("{what} must be +x, -x, +y or -y, not {other:?}")),
    }
}

/// Returns the shape, and the name of the entity it belongs to, if any.
fn solid(
    map: &mut Map,
    kind: ShapeKind,
    words: &mut Words,
) -> Result<(Brush, Option<String>), Mistake> {
    let (mut min, mut max, mut texture) = (None, None, None);
    let (mut rises, mut drops, mut sides_count) = (None, None, DEFAULT_SIDES);
    let mut entity = None;
    let (mut fit, mut tile, mut tile_v) = (false, DEFAULT_TILE, None);
    let (mut shift_u, mut shift_v) = (0.0f32, 0.0f32);
    let (mut turn, mut pitch, mut roll) = (0.0f32, 0.0f32, 0.0f32);
    while let Some(name) = words.next() {
        match name {
            "min" => min = Some(words.point("min")?),
            "max" => max = Some(words.point("max")?),
            "texture" => texture = Some(words.word("texture")?),
            "tile" => {
                tile = words.number("tile", 0.01, MAX_COORDINATE)?;
                fit = false;
            }
            "tile-v" => {
                tile_v = Some(words.number("tile-v", 0.01, MAX_COORDINATE)?);
                fit = false;
            }
            "fit" => {
                fit = true;
                tile_v = None;
            }
            "shift" => {
                shift_u = words.number("shift", -MAX_COORDINATE, MAX_COORDINATE)?;
                shift_v = words.number("shift", -MAX_COORDINATE, MAX_COORDINATE)?;
            }
            "entity" => entity = Some(words.text("the name of the entity")?),
            "turn" => turn = words.number("turn", -360.0, 360.0)?,
            "pitch" => pitch = words.number("pitch", -360.0, 360.0)?,
            "roll" => roll = words.number("roll", -360.0, 360.0)?,
            "rises" if kind == ShapeKind::Wedge => {
                rises = Some(axis_direction(words, "rises")?);
            }
            "drops" if kind == ShapeKind::Wedge => {
                drops = Some(axis_direction(words, "drops")?);
            }
            "sides" if kind == ShapeKind::Cylinder => {
                let word = words.word("sides")?;
                match word.parse::<usize>() {
                    Ok(n) if (MIN_SIDES..=MAX_SIDES).contains(&n) => sides_count = n,
                    Ok(_) => {
                        return Err(format!(
                            "sides must be from {MIN_SIDES} to {MAX_SIDES}, not {word}"
                        )
                        .into());
                    }
                    Err(_) => {
                        return Err(format!("sides must be a whole number, not {word:?}").into());
                    }
                }
            }
            _ => {
                return Err(Mistake::new(
                    format!("this shape has no {name:?}"),
                    match kind {
                        ShapeKind::Box => {
                            "a box has min, max, texture, tile, tile-v, fit, shift, turn, pitch, roll and entity"
                        }
                        ShapeKind::Wedge => {
                            "a wedge has min, max, texture, rises or drops, tile, tile-v, fit, shift, turn, pitch, roll and entity"
                        }
                        ShapeKind::Cylinder => {
                            "a cylinder has min, max, texture, sides, tile, tile-v, fit, shift, turn, pitch, roll and entity"
                        }
                    },
                ));
            }
        }
    }
    let (min, max) = corners(min, max)?;
    let texture = texture_index(map, need(texture, "texture")?)?;
    let size = max - min;
    let middle = (min + max) / 2.0;

    // `f32::sin` and `Quat` differ between systems, and maps must not.
    let (sr, cr) = libm::sincosf(roll.to_radians());
    let (sp, cp) = libm::sincosf(pitch.to_radians());
    let (st, ct) = libm::sincosf(turn.to_radians());
    let rotate = |v: Vec3| {
        let v = Vec3::new(v.x, v.y * cr - v.z * sr, v.y * sr + v.z * cr);
        let v = Vec3::new(v.x * cp + v.z * sp, v.y, -v.x * sp + v.z * cp);
        Vec3::new(v.x * ct - v.y * st, v.x * st + v.y * ct, v.z)
    };

    let tile_u = tile;
    let tile_v = tile_v.unwrap_or(tile);
    let make_side = |normal: Vec3,
                     distance: f32,
                     right: Vec3,
                     down: Vec3,
                     extent_u: f32,
                     extent_v: f32,
                     center: Vec3| {
        let axis = |along: Vec3, extent: f32, tile_size: f32, shift: f32| {
            let (scale, offset) = match fit {
                false => (1.0 / tile_size, shift),
                true => (1.0 / extent, 0.5 - along.dot(center) / extent + shift),
            };
            turned(along * scale, offset, middle, rotate)
        };
        let plane = turned(normal, -distance, middle, rotate);
        (
            Plane {
                normal: plane.truncate(),
                distance: -plane.w,
            },
            Paint {
                texture,
                u: axis(right, extent_u, tile_u, shift_u),
                v: axis(down, extent_v, tile_v, shift_v),
            },
        )
    };

    let sides: Vec<_> = match kind {
        ShapeKind::Box | ShapeKind::Wedge => {
            let mut normals = vec![Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y];
            match kind {
                ShapeKind::Box => {
                    normals.push(Vec3::NEG_Z);
                    normals.push(Vec3::Z);
                }
                ShapeKind::Wedge => match (rises, drops) {
                    (Some(_), Some(_)) => {
                        return Err("a wedge cannot have both rises and drops".into());
                    }
                    (Some(up), None) => {
                        normals.push(Vec3::NEG_Z);
                        // The slope climbs the full height over the full length.
                        normals.push((Vec3::Z * size.dot(up.abs()) - up * size.z).normalize());
                        normals.retain(|n| *n != -up);
                    }
                    (None, Some(down)) => {
                        normals.push(Vec3::Z);
                        // The underside drops the full height over the full length.
                        normals.push((-Vec3::Z * size.dot(down.abs()) - down * size.z).normalize());
                        normals.retain(|n| *n != -down);
                    }
                    (None, None) => return Err("rises is missing".into()),
                },
                ShapeKind::Cylinder => unreachable!(),
            }
            normals
                .into_iter()
                .map(|normal| {
                    // The furthest point of the box along the normal, except that a
                    // slope goes through the middle.
                    let distance = if normal.abs().max_element() < 0.999_999 {
                        normal.dot(middle)
                    } else {
                        normal.dot(middle) + normal.abs().dot(size) / 2.0
                    };
                    let (right, down) = paint_axes(normal);
                    let extent_u = right.abs().dot(size);
                    let extent_v = down.abs().dot(size);
                    make_side(normal, distance, right, down, extent_u, extent_v, middle)
                })
                .collect()
        }
        ShapeKind::Cylinder => {
            let mut sides = Vec::with_capacity(sides_count + 2);
            for normal in [Vec3::Z, Vec3::NEG_Z] {
                let distance = normal.dot(middle) + size.z / 2.0;
                let (right, down) = paint_axes(normal);
                sides.push(make_side(
                    normal,
                    distance,
                    right,
                    down,
                    right.abs().dot(size),
                    down.abs().dot(size),
                    middle,
                ));
            }
            // Fit the polygon itself to the box. Odd-sided polygons need
            // centering too, as their left and right extremes differ.
            let mut rim = Vec::with_capacity(sides_count + 1);
            for k in 0..sides_count {
                let angle = std::f32::consts::TAU * k as f32 / sides_count as f32;
                let (sin, cos) = libm::sincosf(angle);
                rim.push(Vec2::new(cos, sin));
            }
            let low = rim.iter().copied().fold(Vec2::MAX, Vec2::min);
            let high = rim.iter().copied().fold(Vec2::MIN, Vec2::max);
            for point in &mut rim {
                *point = ((*point - low) / (high - low) - 0.5) * size.truncate();
            }
            rim.push(rim[0]);
            for edge in rim.windows(2) {
                let along = (edge[1] - edge[0]).extend(0.0);
                let right = along.try_normalize().ok_or("cylinder side is too short")?;
                let normal = right.cross(Vec3::Z);
                let center = middle + ((edge[0] + edge[1]) * 0.5).extend(0.0);
                sides.push(make_side(
                    normal,
                    normal.dot(center),
                    right,
                    Vec3::NEG_Z,
                    along.length(),
                    size.z,
                    center,
                ));
            }
            sides
        }
    };
    Ok((Brush::new(&sides)?, entity))
}

/// `along.dot(p) + offset`, for a point that is then turned around `middle`.
fn turned(along: Vec3, offset: f32, middle: Vec3, rotate: impl Fn(Vec3) -> Vec3) -> Vec4 {
    let after = rotate(along);
    after.extend(offset + along.dot(middle) - after.dot(middle))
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

fn check_name(of: &str, name: &str) -> Result<(), String> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    if name.len() > 64 || !name.chars().all(allowed) {
        return Err(format!(
            "the name of {of} has up to 64 letters, digits, - and _"
        ));
    }
    Ok(())
}

fn texture_index(map: &mut Map, name: &str) -> Result<usize, String> {
    check_name("a texture", name)?;
    if let Some(index) = map.textures.iter().position(|t| t == name) {
        return Ok(index);
    }
    if map.textures.len() == MAX_TEXTURES {
        return Err("too many textures".into());
    }
    map.textures.push(name.into());
    Ok(map.textures.len() - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: &str = "isotope-map 1\nspawn at 0 0 0\n";

    fn with(line: &str) -> Result<Map, MapError> {
        parse(format!("{START}{line}").as_bytes())
    }

    #[test]
    fn a_box_has_six_outward_faces() {
        let map = with("box min 1 2 3 max 2 4 6 texture brick").unwrap();
        let brush = &map.brushes[0];
        assert_eq!(
            brush.bounds(),
            (Vec3::new(1., 2., 3.), Vec3::new(2., 4., 6.))
        );
        assert_eq!(brush.faces().len(), 6);
        for face in brush.faces() {
            let c = face.corners();
            assert_eq!(c.len(), 4);
            let winding = (c[1] - c[0]).cross(c[2] - c[1]).normalize();
            assert!(winding.dot(face.plane.normal) > 0.999);
            assert!(face.plane.normal.dot(c[0] - Vec3::new(1.5, 3.0, 4.5)) > 0.0);
        }
    }

    #[test]
    fn a_wedge_rises_the_way_it_says() {
        for (way, high) in [
            ("+x", Vec3::X),
            ("-x", -Vec3::X),
            ("+y", Vec3::Y),
            ("-y", -Vec3::Y),
        ] {
            let map = with(&format!(
                "wedge min -1 -1 0 max 1 1 1 texture a rises {way}"
            ))
            .unwrap();
            let brush = &map.brushes[0];
            assert_eq!(brush.faces().len(), 5);
            for corner in brush.faces().iter().flat_map(|f| f.corners()) {
                assert!(
                    corner.z < 0.01 || corner.dot(high) > 0.99,
                    "{way}: {corner}"
                );
            }
        }
    }

    #[test]
    fn a_wedge_drops_the_way_it_says() {
        for (way, deep) in [
            ("+x", Vec3::X),
            ("-x", -Vec3::X),
            ("+y", Vec3::Y),
            ("-y", -Vec3::Y),
        ] {
            let map = with(&format!(
                "wedge min -1 -1 0 max 1 1 1 texture a drops {way}"
            ))
            .unwrap();
            let brush = &map.brushes[0];
            assert_eq!(brush.faces().len(), 5);
            for corner in brush.faces().iter().flat_map(|f| f.corners()) {
                assert!(
                    corner.z > 0.99 || corner.dot(deep) > 0.99,
                    "{way}: {corner}"
                );
            }
        }
        let err = with("wedge min 0 0 0 max 1 1 1 texture a rises +x drops -x").unwrap_err();
        assert_eq!(err.message, "a wedge cannot have both rises and drops");
    }

    #[test]
    fn cylinders_fit_the_box_and_the_paint_fits_each_side() {
        for sides in MIN_SIDES..=MAX_SIDES {
            let map = with(&format!(
                "cylinder min -3 2 0 max 1 4 3 texture a sides {sides} fit"
            ))
            .unwrap();
            let brush = &map.brushes[0];
            let (min, max) = brush.bounds();
            assert!(
                min.abs_diff_eq(Vec3::new(-3.0, 2.0, 0.0), 1e-4),
                "{sides}: {min}"
            );
            assert!(
                max.abs_diff_eq(Vec3::new(1.0, 4.0, 3.0), 1e-4),
                "{sides}: {max}"
            );
            assert_eq!(brush.faces().len(), sides + 2);
            for face in &brush.faces()[2..] {
                for corner in face.corners() {
                    let u = face.paint.u.dot(corner.extend(1.0));
                    assert!(u.abs() < 1e-4 || (u - 1.0).abs() < 1e-4, "{sides}: {u}");
                }
            }
        }
    }

    #[test]
    fn a_cylinder_has_curved_sides_and_respects_pitch_roll_and_shift() {
        let map = with(
            "cylinder min -1 -1 0 max 1 1 2 texture a sides 16\n\
             cylinder min -1 -1 0 max 1 1 2 texture a sides 8 pitch 90 roll 15 turn 30\n\
             box min 0 0 0 max 2 1 4 texture a tile 2 tile-v 1 shift 0.5 0.25",
        )
        .unwrap();
        assert_eq!(map.brushes[0].faces().len(), 18);
        assert_eq!(map.brushes[1].faces().len(), 10);
        // Check shift and tile-v on the +Y face of the box.
        let face = map.brushes[2]
            .faces()
            .iter()
            .find(|f| f.plane.normal.y > 0.99)
            .unwrap();
        let u = face.paint.u.dot(Vec3::new(0.0, 1.0, 0.0).extend(1.0));
        let v = face.paint.v.dot(Vec3::new(0.0, 1.0, 0.0).extend(1.0));
        assert!((u - 0.5).abs() < 1e-5, "{u}");
        assert!((v - 0.25).abs() < 1e-5, "{v}");
        let v_top = face.paint.v.dot(Vec3::new(0.0, 1.0, 4.0).extend(1.0));
        assert!((v_top - (-3.75)).abs() < 1e-5, "{v_top}");

        let bad = with("cylinder min 0 0 0 max 1 1 1 texture a sides 2").unwrap_err();
        assert!(bad.message.contains("sides must be from 3 to 30"));
    }

    #[test]
    fn fitted_paint_covers_each_face_once_even_when_turned() {
        let map = with("box min 1 1 0 max 3 2 1 texture crate fit turn 30").unwrap();
        for face in map.brushes[0].faces() {
            for corner in face.corners() {
                let p = corner.extend(1.0);
                for t in [face.paint.u.dot(p), face.paint.v.dot(p)] {
                    assert!(t.abs() < 1e-4 || (t - 1.0).abs() < 1e-4, "{t}");
                }
            }
        }
    }

    #[test]
    fn errors_name_the_line() {
        for (line, message) in [
            ("bax min 0 0 0", "unknown statement \"bax\""),
            ("box min 0 0 0 max 1 1 1", "texture is missing"),
            (
                "box min 0 0 0 max 1 1 0 texture a",
                "every number of min must be below the one of max",
            ),
            ("box min 0 0 zero", "min must be a number, not \"zero\""),
            ("box min 0 0 NaN", "min must be from -1000 to 1000, not NaN"),
            ("box min 0 0 1e9", "min must be from -1000 to 1000, not 1e9"),
            (
                "box min 0 0 0 max 1 1 1 texture ../a",
                "the name of a texture has up to 64 letters, digits, - and _",
            ),
            (
                "box min 0 0 0 max 1 1 1 texture a rises +x",
                "this shape has no \"rises\"",
            ),
            ("wedge min 0 0 0 max 1 1 1 texture a", "rises is missing"),
            (
                "box min 0 0 0 max 0.0001 1 1 texture a",
                "the faces do not enclose a solid shape",
            ),
            ("light at 0 0 0", "radius is missing"),
            ("ambient 1 2", "color is missing"),
            (
                "light at 0 0 1 radius 5 toward 0 0 1",
                "toward must not be where the light is",
            ),
            (
                "light at 0 0 1 radius 5 cone 30",
                "a light with a cone needs toward",
            ),
            ("ladder min 0 0 0 max 1 1 1", "facing is missing"),
            (
                "ladder min 0 0 0 max 1 0 1 facing 0",
                "every number of min must be below the one of max",
            ),
            (
                "ladder min 0 0 0 max 1 1 1001 facing 0",
                "max must be from -1000 to 1000, not 1001",
            ),
            (
                "ladder min 0 0 0 max 1 1 1 texture a",
                "a ladder has no \"texture\"",
            ),
            ("water min 0 0 0 max 1 1 1", "texture is missing"),
            (
                "water min 0 0 0 max 1 1 0.001 texture a",
                "water must be at least 0.01 metres in each direction",
            ),
            (
                "water min 0 0 0 max 1 1 1 texture a entity b",
                "water has no \"entity\"",
            ),
            ("sun color 1 1 1", "direction is missing"),
            ("sun direction 0 0 0", "direction must not be 0 0 0"),
            ("entity", "the type of the entity is missing"),
            (
                "entity a/b",
                "the name of an entity type has up to 64 letters, digits, - and _",
            ),
            (
                "entity door \"speed\" 1",
                "the name of a property has up to 64 letters, digits, - and _",
            ),
            ("entity door speed", "the value of speed is missing"),
            ("entity door a 1 a 2", "a is there twice"),
            ("entity door a \"1 2", "the value of a has no closing quote"),
            (
                "entity door a \"1\\\"",
                "the value of a has no closing quote",
            ),
            ("entity door a \"1\"b 2", "quotes go around a whole value"),
            ("entity door a 1\"b\"", "quotes go around a whole value"),
            (
                r#"entity door a "\n""#,
                r#"in quotes, write \\ for \ and \" for ""#,
            ),
        ] {
            let error = with(line).unwrap_err();
            assert_eq!((error.line, error.message.as_str()), (Some(3), message));
        }
        assert_eq!(parse(b"").unwrap_err().line, None);
        assert_eq!(parse(b"hello").unwrap_err().line, Some(1));
        assert!(
            parse(b"isotope-map 1")
                .unwrap_err()
                .message
                .contains("spawn")
        );
        assert!(parse(b"\xff").is_err());
        let long = with(&"x".repeat(100_000)).unwrap_err();
        assert!(long.message.len() <= MAX_MESSAGE);
    }

    #[test]
    fn an_entity_has_a_type_and_named_values() {
        let map = with(concat!(
            "entity door name hall origin \"1 2 3\"  # not \"this\"\n",
            "\n",
            r#"entity sign text "Exit #2 \"now\" \\" empty """#,
            "\nentity door",
        ))
        .unwrap();
        let entity = |line, type_name: &str, properties: &[(&str, &str)]| Entity {
            line: Some(line),
            type_name: type_name.into(),
            properties: properties
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
        };
        assert_eq!(
            map.entities,
            [
                entity(3, "door", &[("name", "hall"), ("origin", "1 2 3")]),
                entity(5, "sign", &[("text", r#"Exit #2 "now" \"#), ("empty", "")]),
                entity(6, "door", &[]),
            ]
        );
    }

    #[test]
    fn shapes_can_belong_to_an_entity() {
        let shape = "min 0 0 0 max 1 1 1 texture a";
        let map = with(&format!(
            "box {shape} entity hall\nentity sign name other\nbox {shape}\n\
             entity door name hall\nwedge {shape} rises +x entity \"two words\"\n\
             box min 2 0 0 max 3 1 1 texture a entity hall\nentity door name \"two words\""
        ))
        .unwrap();
        assert_eq!(map.brushes.len(), 1);
        let movers: Vec<_> = map
            .movers
            .iter()
            .map(|m| (m.entity, m.brushes.len()))
            .collect();
        assert_eq!(movers, [(1, 2), (2, 1)]);
        assert_eq!(map.movers[0].bounds(), (Vec3::ZERO, Vec3::new(3., 1., 1.)));

        for (entities, message) in [
            ("", "no entity has the name \"hall\""),
            ("entity hall", "no entity has the name \"hall\""),
            (
                "entity a name hall\nentity b name hall",
                "several entities have the name \"hall\"",
            ),
        ] {
            let error = with(&format!("box {shape} entity hall\n{entities}")).unwrap_err();
            assert_eq!((error.line, error.message.as_str()), (Some(3), message));
        }
    }

    #[test]
    fn movers_are_limited() {
        let shape = "min 0 0 0 max 1 1 1 texture a";
        let movers = |count| -> String {
            (0..count)
                .map(|i| format!("entity a name n{i}\nbox {shape} entity n{i}\n"))
                .collect()
        };
        assert_eq!(with(&movers(MAX_MOVERS)).unwrap().movers.len(), MAX_MOVERS);
        let error = with(&movers(MAX_MOVERS + 1)).unwrap_err();
        assert_eq!(error.message, "too many entities have shapes");

        // They count as shapes like any other.
        let many = format!("entity a name n\n{}", {
            let half = MAX_BRUSHES / 2;
            format!("box {shape}\n").repeat(half) + &format!("box {shape} entity n\n").repeat(half)
        });
        assert!(with(&many).is_ok());
        for more in ["", " entity n"] {
            let error = with(&format!("{many}box {shape}{more}")).unwrap_err();
            assert_eq!(error.message, "too many shapes");
        }
    }

    #[test]
    fn entities_are_limited() {
        let message = |text: &str| with(text).unwrap_err().message;
        let entities = "entity a\n".repeat(MAX_ENTITIES);
        assert_eq!(with(&entities).unwrap().entities.len(), MAX_ENTITIES);
        assert_eq!(message(&(entities + "entity a")), "too many entities");

        let properties: String = (0..MAX_PROPERTIES).map(|i| format!(" p{i} 1")).collect();
        assert!(with(&format!("entity a{properties}")).is_ok());
        assert_eq!(
            message(&format!("entity a{properties} more 1")),
            "too many properties"
        );

        let value = "x".repeat(MAX_VALUE);
        assert!(with(&format!("entity a b {value}")).is_ok());
        assert_eq!(
            message(&format!("entity a b {value}x")),
            "the value of b is too long"
        );
    }

    #[test]
    fn a_ladder_is_no_shape_and_ladders_are_limited() {
        let line = "ladder min 1 2 0 max 2 2.5 3 facing 90\n";
        let map = with(&line.repeat(MAX_VOLUMES)).unwrap();
        assert!(map.brushes.is_empty() && map.volumes.len() == MAX_VOLUMES);
        let volume = map.volumes[0];
        assert_eq!(volume.min, Vec3::new(1.0, 2.0, 0.0));
        assert_eq!(volume.max, Vec3::new(2.0, 2.5, 3.0));
        let VolumeKind::Ladder { facing } = volume.kind else {
            panic!("it is a ladder");
        };
        assert!(facing.abs_diff_eq(Vec3::Y, 1e-6));
        let error = with(&line.repeat(MAX_VOLUMES + 1)).unwrap_err();
        assert_eq!(error.message, "too many ladders and waters");
    }

    #[test]
    fn water_is_no_shape_and_is_painted_like_a_floor() {
        let place = "min 1 2 -3 max 4 6 -1 texture a tile 4";
        let map = with(&format!("water {place}\nbox {place}")).unwrap();
        let [volume] = map.volumes[..] else {
            panic!("there is one volume");
        };
        assert_eq!(volume.min, Vec3::new(1.0, 2.0, -3.0));
        assert_eq!(volume.max, Vec3::new(4.0, 6.0, -1.0));
        let VolumeKind::Water { paint } = volume.kind else {
            panic!("it is water");
        };
        assert_eq!(map.brushes.len(), 1);
        let mut faces = map.brushes[0].faces().iter();
        let floor = faces.find(|face| face.plane.normal == Vec3::Z).unwrap();
        for at in [Vec3::ZERO, Vec3::new(3.0, 5.0, -1.0)] {
            let [a, b] = [paint, floor.paint].map(|paint| {
                let place = |axis: Vec4| axis.dot(at.extend(1.0));
                (paint.texture, place(paint.u), place(paint.v))
            });
            assert!(a.0 == b.0 && (a.1 - b.1).abs() < 1e-5 && (a.2 - b.2).abs() < 1e-5);
        }
    }

    #[test]
    fn errors_say_what_to_write_instead() {
        let fix = |text: &str| parse(text.as_bytes()).unwrap_err().fix.unwrap_or_default();
        for (text, expected) in [
            ("", FIRST_LINE),
            ("hello", FIRST_LINE),
            ("isotope-map 2", FIRST_LINE),
            ("isotope-map 1", "add a line such as: spawn at 0 0 0"),
            (&format!("{START}bax"), "a statement is ambient, light"),
            (&format!("{START}box size 1"), "a box has min, max"),
            (&format!("{START}wedge size 1"), "rises"),
            (&format!("{START}light length 1"), "a light has at"),
            (&format!("{START}sky size 1"), "the sky has color"),
            (&format!("{START}sun size 1"), "the sun has direction"),
            (&format!("{START}spawn size 1"), "a spawn has at"),
            (&format!("{START}ladder size 1"), "a ladder has min, max"),
            (&format!("{START}water size 1"), "water has min, max"),
        ] {
            assert!(fix(text).contains(expected), "{text}: {}", fix(text));
        }
    }

    #[test]
    fn lights_have_a_kind_and_linear_colors() {
        let map = with(
            "light at 0 0 3 radius 5 color 255 0 51 brightness 2\n\
             light at 0 0 3 radius 5 toward 0 0 0 cone 120 size 0\n\
             sky color 51 51 255 top 0 0 51 texture dunes\nsun direction 0 3 -4 brightness 3\nambient 255 51 0",
        )
        .unwrap();
        let is = |a: Vec3, b: [f32; 3]| a.abs_diff_eq(b.into(), 1e-5);
        let [point, spot] = &map.lights[..] else {
            panic!("there are two lights");
        };
        assert!(is(point.color, [2.0, 0.0, 0.08]) && point.cone.is_none());
        let cone = spot.cone.unwrap();
        assert_eq!((spot.size, cone.direction), (0.0, Vec3::NEG_Z));
        assert!((cone.edge - 0.5).abs() < 1e-6 && cone.full > 0.7);
        assert!(is(map.sky, [0.04, 0.04, 1.0]) && is(map.ambient, [1.0, 0.04, 0.0]));
        assert!(is(map.backdrop.top.unwrap(), [0.0, 0.0, 0.04]));
        assert!(map.backdrop.horizon.is_none());
        assert_eq!(map.backdrop.texture.as_deref(), Some("dunes"));
        let sun = map.sun.unwrap();
        assert!(is(sun.direction, [0.0, 0.6, -0.8]) && is(sun.color, [3.0; 3]));
    }

    /// Shuffled pieces of real statements must give a map or an error.
    #[test]
    fn nonsense_never_panics() {
        let pieces = [
            "box",
            "wedge",
            "light",
            "spawn",
            "at",
            "min",
            "max",
            "texture",
            "a",
            "rises",
            "+x",
            "turn",
            "fit",
            "tile",
            "radius",
            "0",
            "1",
            "-1000",
            "1000",
            "1e-30",
            "0.001",
            "\n",
            "entity",
            "\"",
            "\\",
            "\"0 1\"",
            "sky",
            "sun",
            "direction",
            "toward",
            "cone",
            "ladder",
            "water",
            "facing",
        ];
        let mut random = 1u64;
        for _ in 0..20_000 {
            let mut text = String::from(START);
            for _ in 0..24 {
                random = random
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                text += pieces[(random >> 33) as usize % pieces.len()];
                text.push(' ');
            }
            let _ = parse(text.as_bytes());
        }
    }
}
