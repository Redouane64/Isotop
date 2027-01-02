// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Isotope's own map format: text that people and coding agents can write, and
//! that Git can compare. `docs/maps.md` describes it.

mod curves;
mod edit;
mod hull;
mod models;
mod shapes;
mod statements;
mod sweeps;
mod values;

pub use edit::{kind, option, with_option, with_property};
pub use models::is_model_name;
pub use statements::{Group, Repeat, Setting, Statement, statement, statements};
pub use values::{Side, read_value, sides, with_side, with_value};

use glam::Vec3;
use map_api::*;
use modules::{Module, Provides, RegisterError, Registry};
use paths::{MIN_RADIUS, Path, Point};
use statements::listed;
use std::borrow::Cow;
use std::collections::HashMap;

/// The fastest current of a water, in metres a second. Slower than a swimmer.
pub const MAX_CURRENT: f32 = 5.0;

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
    fix: Option<Cow<'static, str>>,
}

impl Mistake {
    fn new(message: String, fix: impl Into<Cow<'static, str>>) -> Self {
        let fix = Some(fix.into());
        Self { message, fix }
    }

    fn on(self, line: usize) -> MapError {
        MapError {
            line: Some(line),
            // It repeats words from the file, which can be megabytes long.
            message: self.message.chars().take(MAX_MESSAGE).collect(),
            fix: self.fix.map(Cow::into_owned),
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
    // What follows a path, which can come later in the file.
    let mut following = Vec::new();
    let mut has_header = false;
    for (i, line) in text.lines().enumerate() {
        let mut words = Words(without_comment(line));
        let Some(first) = words.next() else {
            continue;
        };
        let result = if statement(first).is_some_and(Statement::follows_path) && has_header {
            following.push((i + 1, first, words));
            continue;
        } else if has_header {
            read_statement(&mut map, &mut parts, i + 1, first, &mut words)
        } else {
            has_header = true;
            header(first, &mut words)
        };
        result.map_err(|mistake| mistake.on(i + 1))?;
    }
    for (line, first, mut words) in following {
        let result = read_statement(&mut map, &mut parts, line, first, &mut words);
        result.map_err(|mistake| mistake.on(line))?;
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

/// A shape, model, light or other place that names the entity it belongs to, which can come later in the file.
struct EntityPart {
    line: usize,
    entity: String,
    what: Part,
}

enum Part {
    Brush {
        brush: Brush,
        /// Whether it blocks light where it is.
        shadow: bool,
    },
    /// Index into `Map::lights`.
    Light(usize),
    /// Index into `Map::models`.
    Model(usize),
    /// Index into `Map::marks`.
    Mark(usize),
    /// A force that moves with the entity, as an index into `Map::volumes`.
    Force(usize),
    /// A force or water that the entity switches, as an index into `Map::volumes`.
    Switched(usize),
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
    let mut moved = Vec::new();
    for EntityPart { line, entity, what } in parts {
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
                    "give each entity that other lines belong to a name of its own",
                );
            }
        };
        if let Part::Light(light) = what {
            map.lights[light].entity = Some(entity);
            if map.switched().len() > MAX_SWITCHED {
                return Err(Mistake::from("too many entities have lights").on(line));
            }
            continue;
        }
        if let Part::Switched(volume) = what {
            map.volumes[volume].switch = Some(entity);
            if map.flows().len() > MAX_FLOWS {
                return Err(Mistake::from("too many entities switch forces and water").on(line));
            }
            continue;
        }
        if let Part::Force(volume) = what {
            // Its shapes can come later in the file.
            moved.push((line, volume, entity));
            continue;
        }
        let place = *movers.entry(entity).or_insert_with(|| {
            map.movers.push(Mover {
                entity,
                brushes: Vec::new(),
                shadows: Vec::new(),
            });
            map.movers.len() - 1
        });
        if map.movers.len() > MAX_MOVERS {
            return Err(Mistake::from("too many entities have shapes").on(line));
        }
        match what {
            Part::Brush { brush, shadow } => {
                let Mover {
                    brushes, shadows, ..
                } = &mut map.movers[place];
                if shadow {
                    shadows.push(brushes.len());
                }
                brushes.push(brush);
            }
            Part::Light(_) | Part::Force(_) | Part::Switched(_) => {}
            Part::Model(model) => map.models[model].mover = Some(place),
            Part::Mark(mark) => map.marks[mark].mover = Some(place),
        }
    }
    for (line, volume, entity) in moved {
        let Some(mover) = movers.get(&entity) else {
            return Err(Mistake::new(
                "the entity of this force has no shapes, so it can't take it along".into(),
                "give the entity a shape, or write switch instead of entity to let it only \
                 switch the force",
            )
            .on(line));
        };
        map.volumes[volume].mover = Some(*mover);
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

fn read_statement(
    map: &mut Map,
    parts: &mut Vec<EntityPart>,
    line: usize,
    kind: &str,
    words: &mut Words,
) -> Result<(), Mistake> {
    if kind == "entity" {
        return entity(map, line, words);
    }
    let unknown = || {
        let known: Vec<_> = statements().iter().map(|known| known.name).collect();
        Mistake::new(
            format!("unknown statement {kind:?}"),
            format!("a statement is {} or entity", known.join(", ")),
        )
    };
    let known = statement(kind).ok_or_else(unknown)?;
    match kind {
        "ambient" => {
            map.ambient = words.color()?;
            match words.next() {
                Some(extra) => Err(format!("unexpected {extra:?}").into()),
                None => Ok(()),
            }
        }
        "light" => light(map, parts, line, known, words),
        "sky" => sky(map, known, words),
        "sun" => sun(map, known, words),
        "spawn" => spawn(map, line, known, words),
        "ladder" => ladder(map, line, known, words),
        "water" => water(map, parts, line, known, words),
        "force" => force(map, parts, line, known, words),
        "path" => path(map, line, known, words),
        "model" | "repeat-model" => models::model(map, parts, line, known, words),
        "sprite" => read_sprite(map, line, known, words),
        "mark" => read_mark(map, parts, line, known, words),
        _ => {
            let kind = shapes::kind(kind).ok_or_else(unknown)?;
            let of_entities = parts
                .iter()
                .filter(|p| matches!(p.what, Part::Brush { .. }));
            let used = map.brushes.len() + of_entities.count();
            let (mut brushes, entity, shadow) = kind.make(known, map, words, (line, used))?;
            for brush in &mut brushes {
                brush.line = Some(line);
            }
            if used + brushes.len() > MAX_BRUSHES {
                return Err("too many shapes".into());
            }
            match entity {
                Some(entity) => parts.extend(brushes.into_iter().map(|brush| EntityPart {
                    line,
                    entity: entity.clone(),
                    what: Part::Brush { brush, shadow },
                })),
                None => map.brushes.extend(brushes),
            }
            Ok(())
        }
    }
}

fn light(
    map: &mut Map,
    parts: &mut Vec<EntityPart>,
    line: usize,
    known: &Statement,
    words: &mut Words,
) -> Result<(), Mistake> {
    let mut entity = None;
    let (mut position, mut color, mut brightness, mut radius) = (None, Vec3::ONE, 1.0, None);
    let (mut size, mut toward, mut cone) = (DEFAULT_LIGHT_SIZE, None, None);
    while let Some(name) = known.next(words)? {
        match name {
            "at" => position = Some(words.point("at")?),
            "color" => color = words.color()?,
            "brightness" => brightness = words.brightness()?,
            "radius" => radius = Some(words.number("radius", 0.01, MAX_COORDINATE)?),
            "size" => size = words.number("size", 0.0, 10.0)?,
            "toward" => toward = Some(words.point("toward")?),
            "cone" => cone = Some(words.number("cone", 1.0, 180.0)?),
            "entity" => entity = Some(words.text("the name of the entity")?),
            _ => return Err(known.unknown(name)),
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
    parts.extend(entity.map(|entity| EntityPart {
        line,
        entity,
        what: Part::Light(map.lights.len()),
    }));
    map.lights.push(Light {
        line: Some(line),
        position,
        color: color * brightness,
        radius: need(radius, "radius")?,
        size,
        cone,
        entity: None,
    });
    Ok(())
}

fn direction(way: Vec3, otherwise: &str) -> Result<Vec3, String> {
    way.try_normalize().ok_or_else(|| otherwise.into())
}

fn sky(map: &mut Map, known: &Statement, words: &mut Words) -> Result<(), Mistake> {
    let (mut color, mut brightness) = (Vec3::ONE, 1.0);
    while let Some(name) = known.next(words)? {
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
            _ => return Err(known.unknown(name)),
        }
    }
    map.sky = color * brightness;
    Ok(())
}

fn sun(map: &mut Map, known: &Statement, words: &mut Words) -> Result<(), Mistake> {
    let (mut way, mut color, mut brightness) = (None, Vec3::ONE, 1.0);
    while let Some(name) = known.next(words)? {
        match name {
            "direction" => way = Some(words.vector("direction", -1000.0, 1000.0)?),
            "color" => color = words.color()?,
            "brightness" => brightness = words.brightness()?,
            _ => return Err(known.unknown(name)),
        }
    }
    let way = need(way, "direction")?;
    map.sun = Some(Sun {
        direction: direction(way, "direction must not be 0 0 0")?,
        color: color * brightness,
    });
    Ok(())
}

fn spawn(map: &mut Map, line: usize, known: &Statement, words: &mut Words) -> Result<(), Mistake> {
    let (mut position, mut facing) = (None, 0.0);
    while let Some(name) = known.next(words)? {
        match name {
            "at" => position = Some(words.point("at")?),
            "facing" => facing = words.number("facing", -360.0, 360.0)?,
            _ => return Err(known.unknown(name)),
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

fn read_sprite(
    map: &mut Map,
    line: usize,
    known: &Statement,
    words: &mut Words,
) -> Result<(), Mistake> {
    let texture = words.word("the texture of the sprite")?;
    check_name("a texture", texture)?;
    let (mut position, mut size, mut height) = (None, 1.0, None);
    let (mut color, mut alpha, mut brightness, mut blend) =
        ([255; 3], 1.0, 1.0, SpriteBlend::default());
    while let Some(name) = known.next(words)? {
        match name {
            "at" => position = Some(words.point("at")?),
            "size" => size = words.number("size", MIN_PICTURE, MAX_PICTURE)?,
            "height" => height = Some(words.number("height", MIN_PICTURE, MAX_PICTURE)?),
            "color" => {
                let rgb = words.vector("color", 0.0, 255.0)?;
                color = rgb.to_array().map(|c| c.round() as u8);
            }
            "alpha" => alpha = words.number("alpha", 0.0, 1.0)?,
            "brightness" => brightness = words.brightness()?,
            "blend" => {
                let wanted = words.word("blend")?;
                let found = SpriteBlend::ALL.into_iter().find(|b| b.name() == wanted);
                blend = found.ok_or("blend must be alpha, add or multiply")?;
            }
            _ => return Err(known.unknown(name)),
        }
    }
    if map.sprites.len() == MAX_SPRITES {
        return Err("too many sprites".into());
    }
    map.sprites.push(Sprite {
        texture: texture.into(),
        position: need(position, "at")?,
        width: size,
        height: height.unwrap_or(size),
        color,
        alpha,
        brightness,
        blend,
        line: Some(line),
    });
    Ok(())
}

fn read_mark(
    map: &mut Map,
    parts: &mut Vec<EntityPart>,
    line: usize,
    known: &Statement,
    words: &mut Words,
) -> Result<(), Mistake> {
    let texture = words.word("the texture of the mark")?;
    check_name("a texture", texture)?;
    let (mut position, mut facing, mut size, mut turn) = (None, None, 1.0, 0.0);
    let mut entity = None;
    while let Some(name) = known.next(words)? {
        match name {
            "at" => position = Some(words.point("at")?),
            "facing" => facing = Some(words.vector("facing", -1.0, 1.0)?),
            "size" => size = words.number("size", MIN_PICTURE, MAX_PICTURE)?,
            "turn" => turn = shapes::angle(words, "turn")?,
            "entity" => entity = Some(words.text("the name of the entity")?),
            _ => return Err(known.unknown(name)),
        }
    }
    if map.marks.len() == MAX_MARKS {
        return Err("too many marks".into());
    }
    let position = need(position, "at")?;
    let normal = direction(need(facing, "facing")?, "facing must not be 0 0 0")?;
    parts.extend(entity.map(|entity| EntityPart {
        line,
        entity,
        what: Part::Mark(map.marks.len()),
    }));
    map.marks.push(Mark {
        texture: texture.into(),
        position,
        normal,
        size,
        turn,
        mover: None,
        line: Some(line),
    });
    Ok(())
}

fn ladder(map: &mut Map, line: usize, known: &Statement, words: &mut Words) -> Result<(), Mistake> {
    let (mut min, mut max, mut facing) = (None, None, None);
    while let Some(name) = known.next(words)? {
        match name {
            "min" => min = Some(words.point("min")?),
            "max" => max = Some(words.point("max")?),
            "facing" => facing = Some(words.number("facing", -360.0, 360.0)?),
            _ => return Err(known.unknown(name)),
        }
    }
    let (min, max) = corners(min, max)?;
    let (sin, cos) = libm::sincosf(need(facing, "facing")?.to_radians());
    let facing = Vec3::new(cos, sin, 0.0);
    add_volume(
        map,
        Volume {
            line: Some(line),
            min,
            max,
            kind: VolumeKind::Ladder { facing },
            mover: None,
            switch: None,
        },
    )
}

fn water(
    map: &mut Map,
    parts: &mut Vec<EntityPart>,
    line: usize,
    known: &Statement,
    words: &mut Words,
) -> Result<(), Mistake> {
    let mut switch = None;
    let (mut min, mut max, mut texture, mut tile) = (None, None, None, DEFAULT_TILE);
    let (mut liquid, mut drag, mut current) = (Liquid::Water, None, Vec3::ZERO);
    while let Some(name) = known.next(words)? {
        match name {
            "min" => min = Some(words.point("min")?),
            "max" => max = Some(words.point("max")?),
            "texture" => texture = Some(words.word("texture")?),
            "tile" => tile = words.number("tile", 0.01, MAX_COORDINATE)?,
            "liquid" => {
                let wanted = words.word("liquid")?;
                let found = Liquid::ALL.into_iter().find(|l| l.name() == wanted);
                liquid = found.ok_or("liquid must be water, slime or lava")?;
            }
            "drag" => drag = Some(words.number("drag", 0.5, 10.0)?),
            "current" => {
                current = at_most("current", words.point("current")?, MAX_CURRENT, A_SECOND)?;
            }
            "switch" => switch = Some(words.text("the name of the entity that switches it")?),
            _ => return Err(known.unknown(name)),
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
    parts.extend(switch.map(|entity| EntityPart {
        line,
        entity,
        what: Part::Switched(map.volumes.len()),
    }));
    let kind = VolumeKind::Water {
        paint,
        liquid,
        drag: drag.unwrap_or(liquid.drag()),
        current,
    };
    add_volume(
        map,
        Volume {
            line: Some(line),
            min,
            max,
            kind,
            mover: None,
            switch: None,
        },
    )
}

const A_SECOND: &str = "metres a second";

fn at_most(name: &str, vector: Vec3, most: f32, unit: &str) -> Result<Vec3, Mistake> {
    match vector.length() <= most {
        true => Ok(vector),
        false => Err(format!("{name} must be at most {most} {unit}").into()),
    }
}

fn force(
    map: &mut Map,
    parts: &mut Vec<EntityPart>,
    line: usize,
    known: &Statement,
    words: &mut Words,
) -> Result<(), Mistake> {
    let (mut entity, mut switch) = (None, None);
    let (mut min, mut max, mut force) = (None, None, Force::default());
    while let Some(name) = known.next(words)? {
        match name {
            "min" => min = Some(words.point("min")?),
            "max" => max = Some(words.point("max")?),
            "push" => {
                let unit = "metres a second, every second";
                force.push = at_most("push", words.point("push")?, MAX_PUSH, unit)?;
            }
            "throw" => {
                force.throw = at_most("throw", words.point("throw")?, MAX_THROW, A_SECOND)?;
            }
            "carry" => {
                force.carry = at_most("carry", words.point("carry")?, MAX_CARRY, A_SECOND)?;
                if force.carry.z != 0.0 {
                    return Err(Mistake::new(
                        "carry must be level".into(),
                        "make its third number 0: on a slope, things follow the ground anyway",
                    ));
                }
            }
            "gravity" => force.gravity = words.number("gravity", 0.0, MAX_GRAVITY)?,
            "entity" => entity = Some(words.text("the name of the entity")?),
            "switch" => switch = Some(words.text("the name of the entity that switches it")?),
            _ => return Err(known.unknown(name)),
        }
    }
    let (min, max) = corners(min, max)?;
    parts.extend(entity.map(|entity| EntityPart {
        line,
        entity,
        what: Part::Force(map.volumes.len()),
    }));
    parts.extend(switch.map(|entity| EntityPart {
        line,
        entity,
        what: Part::Switched(map.volumes.len()),
    }));
    let kind = VolumeKind::Force(force);
    add_volume(
        map,
        Volume {
            line: Some(line),
            min,
            max,
            kind,
            mover: None,
            switch: None,
        },
    )
}

fn add_volume(map: &mut Map, volume: Volume) -> Result<(), Mistake> {
    if map.volumes.len() == MAX_VOLUMES {
        return Err("too many ladders, waters and forces".into());
    }
    map.volumes.push(volume);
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

fn path(map: &mut Map, line: usize, known: &Statement, words: &mut Words) -> Result<(), Mistake> {
    let name = words.word("the name of the path")?;
    check_name("a path", name)?;
    if let Some(other) = map.paths.iter().find(|other| other.name == name) {
        let place = other
            .line
            .map_or(String::new(), |line| format!(" on line {line}"));
        return Err(Mistake::new(
            format!("the path{place} has the name {name:?} too"),
            "give each path a name of its own",
        ));
    }
    let used: usize = map
        .paths
        .iter()
        .map(|other| other.path.points().len())
        .sum();
    let (mut points, mut is_closed): (Vec<Point>, _) = (Vec::new(), false);
    while let Some(name) = known.next(words)? {
        match name {
            "at" => {
                if used + points.len() == MAX_PATH_POINTS {
                    return Err("too many points in all paths together".into());
                }
                let (place, radius) = (words.point("at")?, None);
                points.push(Point { place, radius });
            }
            "radius" => {
                let radius = words.number("radius", MIN_RADIUS, MAX_COORDINATE)?;
                let last = points.last_mut().ok_or_else(|| {
                    let fix =
                        "write it after the point where the bend is, such as: at 9 0 0 radius 4";
                    Mistake::new("radius is there before the first point".into(), fix)
                })?;
                if last.radius.replace(radius).is_some() {
                    return Err(format!("point {} has radius twice", points.len()).into());
                }
            }
            "closed" => is_closed = true,
            _ => return Err(known.unknown(name)),
        }
    }
    if map.paths.len() == MAX_PATHS {
        return Err("too many paths".into());
    }
    let path = Path::new(&points, is_closed);
    let path = path.map_err(|error| Mistake::new(error.to_string(), error.fix()))?;
    map.paths.push(NamedPath {
        line: Some(line),
        name: name.into(),
        path,
    });
    Ok(())
}

/// Reads which path a statement follows. Returns its index in `Map::paths`.
fn follow(map: &mut Map, line: usize, words: &mut Words) -> Result<usize, Mistake> {
    let name = words.word("the name of the path")?;
    let found = map.paths.iter().position(|path| path.name == name);
    let path = found.ok_or_else(|| {
        let names: Vec<&str> = map.paths.iter().map(|path| path.name.as_str()).collect();
        let fix = match names[..] {
            [] => format!("add one, such as: path {name} at 0 0 0 at 9 0 0"),
            _ => format!("the map has {}", listed(&names, "and")),
        };
        Mistake::new(format!("there is no path {name:?}"), fix)
    })?;
    map.followers.push(Follower {
        line: Some(line),
        path,
    });
    Ok(path)
}

/// Whether a line that needs so many shapes or models can have them.
fn check_room(needed: usize, used: usize, most: usize, what: &str) -> Result<(), Mistake> {
    if used + needed <= most {
        return Ok(());
    }
    Err(Mistake::new(
        format!(
            "this line needs {needed} {what}, but a map can have {most}, and other lines have \
             {used}"
        ),
        "use a part of the path, with from and to, or fewer along it",
    ))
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
        for sides in 3..=curves::MAX_SIDES {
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
            ("path", "the name of the path is missing"),
            (
                "path a/b at 0 0 0 at 1 0 0",
                "the name of a path has up to 64 letters, digits, - and _",
            ),
            ("path a", "a path needs at least 2 points"),
            (
                "path a at 0 0 0 at 1 0 0 closed",
                "a closed path needs at least 3 points",
            ),
            (
                "path a radius 1 at 0 0 0 at 1 0 0",
                "radius is there before the first point",
            ),
            (
                "path a at 0 0 0 at 1 0 0 radius 1 radius 2",
                "point 2 has radius twice",
            ),
            (
                "path a at 0 0 0 radius 0 at 1 0 0",
                "radius must be from 0.01 to 1000, not 0",
            ),
            (
                "path a at 0 0 0 at 1001 0 0",
                "at must be from -1000 to 1000, not 1001",
            ),
            (
                "path a at 0 0 0 at 1 0 0 at 1 0 0",
                "points 2 and 3 are at the same place",
            ),
            (
                "path a at 0 0 0 at 5 0 0 at 1 0 0",
                "the path turns back at point 2",
            ),
            (
                "path a at 0 0 0 at 5 0 0 radius 6 at 5 9 0",
                "the radius at point 2 is too large",
            ),
            (
                "path a at 0 0 0 at 20 0 0 radius 8 at 20 15 0 radius 8 at 40 15 2",
                "the radii at points 2 and 3 are too large for the way between them",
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
        let bounds = (Vec3::ZERO, Vec3::new(3., 1., 1.));
        assert_eq!(map.mover_bounds(0), Some(bounds));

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
    fn a_shape_can_be_unseen_in_the_world_and_of_an_entity() {
        let map = with(
            "box min 0 0 0 max 1 1 1 texture a unseen\n\
             box min 2 0 0 max 3 1 1 texture a\n\
             entity door name d\n\
             cylinder min 0 2 0 max 1 3 1 texture a entity d unseen\n\
             box min 2 2 0 max 3 3 1 texture a entity d shadow\n\
             hull at 5 5 0 at 6 5 0 at 5 6 0 at 5 5 1 texture a unseen\n\
             path p at 0 8 0 at 9 8 0\n\
             repeat p every 2 min -0.1 -0.1 0 max 0.1 0.1 0.1 texture a unseen\n\
             sweep p min -0.5 0 max -0.4 0.1 texture a unseen",
        )
        .unwrap();
        let unseen: Vec<bool> = map.brushes.iter().map(|brush| brush.unseen).collect();
        assert_eq!(unseen[..3], [true, false, true]);
        assert!(unseen.len() > 4 && unseen[3..].iter().all(|unseen| *unseen));
        let of_door = &map.movers[0];
        assert!(
            of_door.brushes[..of_door.brushes.len() - 1]
                .iter()
                .all(|b| b.unseen)
        );
        assert!(!of_door.brushes.last().unwrap().unseen);
        assert_eq!(of_door.shadows, [of_door.brushes.len() - 1]);
        // It still needs a texture, which says what it is made of.
        let error = with("box min 0 0 0 max 1 1 1 unseen").unwrap_err();
        assert_eq!(error.message, "texture is missing");
        let line = "entity door name d\nbox min 0 0 0 max 1 1 1 texture a entity d unseen shadow";
        let error = with(line).unwrap_err();
        assert_eq!(error.message, "a shape that is unseen holds no light back");
        assert_eq!(error.line, Some(4));
    }

    #[test]
    fn a_ladder_is_no_shape_and_ladders_are_limited() {
        let line = "ladder min 1 2 0 max 2 2.5 3 facing 90\n";
        let map = with(&line.repeat(MAX_VOLUMES)).unwrap();
        assert!(map.brushes.is_empty() && map.volumes.len() == MAX_VOLUMES);
        let volume = map.volumes[0];
        assert_eq!((volume.line, map.volumes[1].line), (Some(3), Some(4)));
        assert_eq!(volume.min, Vec3::new(1.0, 2.0, 0.0));
        assert_eq!(volume.max, Vec3::new(2.0, 2.5, 3.0));
        let VolumeKind::Ladder { facing } = volume.kind else {
            panic!("it is a ladder");
        };
        assert!(facing.abs_diff_eq(Vec3::Y, 1e-6));
        let error = with(&line.repeat(MAX_VOLUMES + 1)).unwrap_err();
        assert_eq!(error.message, "too many ladders, waters and forces");
    }

    #[test]
    fn paths_have_names_of_their_own_and_are_limited() {
        let map = with(
            "path rails at 0 0 0  at 20 0 0 radius 8  at 20 16 0 # up\n\
             path at  closed at 0 0 0 at 10 0 0 at 10 10 0 at 0 10 0\n\
             entity a name rails",
        )
        .unwrap();
        let [rails, other] = &map.paths[..] else {
            panic!("there are two paths");
        };
        assert_eq!((rails.line, rails.name.as_str()), (Some(3), "rails"));
        assert_eq!((other.line, other.name.as_str()), (Some(4), "at"));
        assert!(!rails.path.is_closed() && other.path.is_closed());
        let radii: Vec<_> = rails.path.points().iter().map(|p| p.radius).collect();
        assert_eq!(radii, [None, Some(8.0), None]);
        assert_eq!(rails.path.at(1e9).place, Vec3::new(20.0, 16.0, 0.0));

        let message = |text: &str| with(text).unwrap_err().message;
        let paths = |count, points: usize| -> String {
            let points: String = (0..points)
                .map(|i| format!(" at 0 0 {}", i as f32 / 5.0))
                .collect();
            (0..count).map(|i| format!("path n{i}{points}\n")).collect()
        };
        assert_eq!(
            message(&(paths(1, 2) + &paths(1, 2))),
            "the path on line 3 has the name \"n0\" too"
        );
        let most = MAX_PATH_POINTS / MAX_PATHS;
        assert_eq!(
            with(&paths(MAX_PATHS, most)).unwrap().paths.len(),
            MAX_PATHS
        );
        assert_eq!(message(&paths(MAX_PATHS + 1, 2)), "too many paths");
        let many = paths(MAX_PATHS - 1, most) + &paths(MAX_PATHS, most + 1);
        let many = many.replacen("n0 ", "m ", 1);
        let last = many.lines().take(MAX_PATHS - 1).chain(many.lines().last());
        assert_eq!(
            message(&last.collect::<Vec<_>>().join("\n")),
            "too many points in all paths together"
        );
    }

    #[test]
    fn water_is_no_shape_and_is_painted_like_a_floor() {
        let place = "min 1 2 -3 max 4 6 -1 texture a tile 4";
        let map = with(&format!("water {place}\nbox {place}")).unwrap();
        let [volume] = map.volumes[..] else {
            panic!("there is one volume");
        };
        assert_eq!(volume.line, Some(3));
        assert_eq!(volume.min, Vec3::new(1.0, 2.0, -3.0));
        assert_eq!(volume.max, Vec3::new(4.0, 6.0, -1.0));
        let VolumeKind::Water { paint, .. } = volume.kind else {
            panic!("it is water");
        };
        assert_eq!(map.brushes.len(), 1);
        let mut faces = map.brushes[0].faces().iter();
        let floor = faces.find(|face| face.plane.normal == Vec3::Z).unwrap();
        for at in [Vec3::ZERO, Vec3::new(3.0, 5.0, -1.0)] {
            let [a, b] = [paint, floor.paint].map(|paint| {
                let place = |axis: glam::Vec4| axis.dot(at.extend(1.0));
                (paint.texture, place(paint.u), place(paint.v))
            });
            assert!(a.0 == b.0 && (a.1 - b.1).abs() < 1e-5 && (a.2 - b.2).abs() < 1e-5);
        }
    }

    #[test]
    fn water_says_what_it_is_and_how_it_moves() {
        let kind = |more: &str| {
            let map = with(&format!("water min 0 0 0 max 1 1 1 texture a {more}"));
            map.map(|map| match map.volumes[0].kind {
                VolumeKind::Water {
                    liquid,
                    drag,
                    current,
                    ..
                } => (liquid, drag, current),
                _ => panic!("it is water"),
            })
        };
        assert_eq!(kind("").unwrap(), (Liquid::Water, 1.0, Vec3::ZERO));
        assert_eq!(
            kind("liquid lava").unwrap(),
            (Liquid::Lava, 3.0, Vec3::ZERO)
        );
        let slime = kind("drag 2 current 1 0 -0.5 liquid slime").unwrap();
        assert_eq!(slime, (Liquid::Slime, 2.0, Vec3::new(1.0, 0.0, -0.5)));
        for (more, message) in [
            ("liquid milk", "liquid must be water, slime or lava"),
            ("drag 0", "drag must be from 0.5 to 10, not 0"),
            ("current 4 4 0", "current must be at most 5 metres a second"),
        ] {
            assert_eq!(kind(more).unwrap_err().message, message);
        }
    }

    #[test]
    fn a_force_says_what_it_does() {
        let force = |more: &str| {
            let map = with(&format!("force min 0 0 0 max 1 1 1 {more}"));
            map.map(|map| match map.volumes[0].kind {
                VolumeKind::Force(force) => force,
                _ => panic!("it is a force"),
            })
        };
        let all = Force {
            push: Vec3::new(1.0, -2.0, 30.0),
            throw: Vec3::new(0.0, 0.0, 9.0),
            carry: Vec3::new(0.0, -2.0, 0.0),
            gravity: 0.25,
        };
        let text = "push 1 -2 30 throw 0 0 9 carry 0 -2 0 gravity 0.25";
        assert_eq!(force(text).unwrap(), all);
        assert_eq!(force("").unwrap(), Force::default());
        let gravity = Force {
            gravity: 0.0,
            ..Force::default()
        };
        assert_eq!(force("gravity 0").unwrap(), gravity);
        for (more, message) in [
            ("carry 1 0 1", "carry must be level"),
            ("carry 11 0 0", "carry must be at most 10 metres a second"),
            ("throw 0 40 40", "throw must be at most 50 metres a second"),
            (
                "push 0 0 101",
                "push must be at most 100 metres a second, every second",
            ),
            ("gravity -1", "gravity must be from 0 to 5, not -1"),
            ("texture a", "a force has no \"texture\""),
        ] {
            assert_eq!(force(more).unwrap_err().message, message);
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
            (
                &format!("{START}path a size 1"),
                "a path has path, closed, at and radius",
            ),
            (
                &format!("{START}path a at 0 0 0 at 5 0 0 radius 6 at 5 9 0"),
                "use a radius of at most 5",
            ),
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
            "cylinder",
            "arch",
            "sphere",
            "hull",
            "along",
            "from",
            "to",
            "thickness",
            "sides",
            "top",
            "wrap",
            "smooth",
            "x",
            "3",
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
            "unseen",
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
            "path",
            "closed",
            "sprite",
            "mark",
            "size",
            "height",
            "alpha",
            "brightness",
            "blend",
            "add",
            "multiply",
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

    #[test]
    fn sprites_have_defaults_options_and_limits() {
        let map = with(
            "sprite glow at 1 2 3\n\
             sprite flare at -4 5 6 size 2.5 height 4 color 255 128 0 alpha 0.5 brightness 3 blend add\n\
             sprite shade at 0 0 1 size 2 blend multiply",
        )
        .unwrap();
        assert_eq!(
            map.sprites,
            [
                Sprite {
                    texture: "glow".into(),
                    position: Vec3::new(1.0, 2.0, 3.0),
                    width: 1.0,
                    height: 1.0,
                    color: [255, 255, 255],
                    alpha: 1.0,
                    brightness: 1.0,
                    blend: SpriteBlend::Alpha,
                    line: Some(3),
                },
                Sprite {
                    texture: "flare".into(),
                    position: Vec3::new(-4.0, 5.0, 6.0),
                    width: 2.5,
                    height: 4.0,
                    color: [255, 128, 0],
                    alpha: 0.5,
                    brightness: 3.0,
                    blend: SpriteBlend::Add,
                    line: Some(4),
                },
                Sprite {
                    texture: "shade".into(),
                    position: Vec3::new(0.0, 0.0, 1.0),
                    width: 2.0,
                    height: 2.0,
                    color: [255, 255, 255],
                    alpha: 1.0,
                    brightness: 1.0,
                    blend: SpriteBlend::Multiply,
                    line: Some(5),
                },
            ]
        );
        for (line, message) in [
            ("sprite", "the texture of the sprite is missing"),
            (
                "sprite ../bad at 0 0 0",
                "the name of a texture has up to 64 letters, digits, - and _",
            ),
            ("sprite glow", "at is missing"),
            (
                "sprite glow at 0 0 0 size 0.01",
                "size must be from 0.05 to 100, not 0.01",
            ),
            (
                "sprite glow at 0 0 0 height 200",
                "height must be from 0.05 to 100, not 200",
            ),
            (
                "sprite glow at 0 0 0 color 256 0 0",
                "color must be from 0 to 255, not 256",
            ),
            (
                "sprite glow at 0 0 0 alpha 1.5",
                "alpha must be from 0 to 1, not 1.5",
            ),
            (
                "sprite glow at 0 0 0 brightness -1",
                "brightness must be from 0 to 100, not -1",
            ),
            (
                "sprite glow at 0 0 0 blend screen",
                "blend must be alpha, add or multiply",
            ),
            (
                "sprite glow at 0 0 0 entity hall",
                "a sprite has no \"entity\"",
            ),
        ] {
            let error = with(line).unwrap_err();
            assert_eq!((error.line, error.message.as_str()), (Some(3), message));
        }
        assert_eq!(
            with(&"sprite glow at 0 0 0\n".repeat(MAX_SPRITES))
                .unwrap()
                .sprites
                .len(),
            MAX_SPRITES
        );
        let error = with(&"sprite glow at 0 0 0\n".repeat(MAX_SPRITES + 1)).unwrap_err();
        assert_eq!(error.message, "too many sprites");
    }

    #[test]
    fn marks_normalize_facing_and_move_with_entities() {
        let map = with(
            "mark sign at 1 2 3 facing 0 0 1\n\
             mark stain at 0 0 0 facing 1 1 0 size 0.5 turn 45 entity gate\n\
             box min 0 0 0 max 1 1 1 texture a entity gate\n\
             entity door name gate\n\
             mark badge at 2 0 1 facing 0 -1 0 entity \"lift car\"\n\
             entity lift name \"lift car\"",
        )
        .unwrap();
        assert_eq!(map.marks.len(), 3);
        assert_eq!(
            map.marks[0],
            Mark {
                texture: "sign".into(),
                position: Vec3::new(1.0, 2.0, 3.0),
                normal: Vec3::Z,
                size: 1.0,
                turn: 0.0,
                mover: None,
                line: Some(3),
            }
        );
        let stain = &map.marks[1];
        assert_eq!(stain.texture, "stain");
        assert!(
            stain
                .normal
                .abs_diff_eq(Vec3::new(1.0, 1.0, 0.0).normalize(), 1e-6)
        );
        assert_eq!(
            (stain.size, stain.turn, stain.mover, stain.line),
            (0.5, 45.0, Some(0), Some(4))
        );
        assert_eq!(map.movers[0].entity, 0);
        assert_eq!(map.movers[0].brushes.len(), 1);
        assert_eq!(map.marks_of(0).count(), 1);
        assert_eq!(map.marks[2].mover, Some(1));
        assert_eq!(map.movers[1].entity, 1);
        assert!(map.movers[1].brushes.is_empty());

        for (line, message) in [
            ("mark", "the texture of the mark is missing"),
            (
                "mark a/b at 0 0 0 facing 0 0 1",
                "the name of a texture has up to 64 letters, digits, - and _",
            ),
            ("mark sign facing 0 0 1", "at is missing"),
            ("mark sign at 0 0 0", "facing is missing"),
            (
                "mark sign at 0 0 0 facing 0 0 0",
                "facing must not be 0 0 0",
            ),
            (
                "mark sign at 0 0 0 facing 2 0 0",
                "facing must be from -1 to 1, not 2",
            ),
            (
                "mark sign at 0 0 0 facing 0 0 1 size 0",
                "size must be from 0.05 to 100, not 0",
            ),
            (
                "mark sign at 0 0 0 facing 0 0 1 turn 400",
                "turn must be from -360 to 360, not 400",
            ),
            (
                "mark sign at 0 0 0 facing 0 0 1 entity missing",
                "no entity has the name \"missing\"",
            ),
            (
                "mark sign at 0 0 0 facing 0 0 1 blend add",
                "a mark has no \"blend\"",
            ),
        ] {
            let error = with(line).unwrap_err();
            assert_eq!((error.line, error.message.as_str()), (Some(3), message));
        }
        assert_eq!(
            with(&"mark sign at 0 0 0 facing 0 0 1\n".repeat(MAX_MARKS))
                .unwrap()
                .marks
                .len(),
            MAX_MARKS
        );
        let error = with(&"mark sign at 0 0 0 facing 0 0 1\n".repeat(MAX_MARKS + 1)).unwrap_err();
        assert_eq!(error.message, "too many marks");
    }
}
