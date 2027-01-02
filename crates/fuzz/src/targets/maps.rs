// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Maps, from the text to what the renderer and the physics make of it.

use crate::{Shape, Target};
use assets::{Asset, Transparency};
use editor_api::{Kind, Mark, Thing, marks};
use glam::Vec3;
use map_api::*;
use map_build::{Layer, Level, Lit, Mixer, PAGE_SIZE, Part, Patch, Quality, Settings, Surface};
use map_visibility::{Visibility, hides};
use path_tools::sets::{Options, Set};
use physics_api::{Command, PlayerState};
use render_api::Vertex;
use rigid_api::{Around, Assembly, Moving, Place, Solid};
use shape_tools::{Group, MAX_GROUP_BYTES, ShapeLine};
use std::collections::BTreeMap;
use std::time::Duration;
use world::{EntityType, EntityTypes};

pub(super) const WORDS: Shape = Shape::Text(&[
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
    "sharp",
    "x",
    "z",
    "ladder",
    "path",
    "closed",
    "rails",
    "sweep",
    "repeat",
    "repeat-model",
    "every",
    "model",
    "sprite",
    "mark",
    "height",
    "alpha",
    "blend",
    "add",
    "multiply",
    "water",
    "force",
    "push",
    "throw",
    "carry",
    "gravity",
    "switch",
    "light",
    "spawn",
    "ambient",
    "at",
    "min",
    "max",
    "texture",
    "on",
    "tile-on",
    "shift-on",
    "0.6,0,0.8",
    "slope",
    "+z",
    "-z",
    "tile",
    "tile-v",
    "fit",
    "shift",
    "turn",
    "pitch",
    "roll",
    "rises",
    "drops",
    "+x",
    "-x",
    "+y",
    "-y",
    "color",
    "brightness",
    "radius",
    "size",
    "toward",
    "cone",
    "sky",
    "sun",
    "top",
    "horizon",
    "direction",
    "facing",
    "animation",
    "crate",
    "bricks",
    "#",
    "é",
    "isotope-map",
    "entity",
    "name",
    "door",
    "lamp",
    "shadow",
    "unseen",
    "\"1 2 3\"",
    "origin",
    "\"",
    "\\\"",
    "\"\"",
]);

/// Every statement and option, on few enough shapes to light them quickly.
pub(super) const SMALL: &str = "isotope-map 1
ambient 10 20 30
light at 0 0 3 color 255 240 210 brightness 1.5 radius 10
light at -3 2 0.5 radius 4 size 0.3 toward 0 0 0 cone 90
sky color 100 150 255 brightness 0.5 top 60 90 200 horizon 200 210 230 texture dunes
sun direction 1 2 -3 color 255 255 200 brightness 2
spawn at 0 0 0 facing 90
spawn at 2 2 1
box min -4 -4 -1 max 4 4 0 texture floor
box min 1 -1 0 max 2 0 1 texture crate on +z ramp on -y floor fit turn 30 tile-on +z 1 shift-on +x 0.5 0
wedge min -3 -1 0 max -1 1 1 texture ramp on slope crate on +x floor rises +x tile 0.5 shift 0.25 0 tile-on slope 3
wedge min -3 1 2 max -1 3 3 texture ramp drops -x tile 1 tile-v 0.5
cylinder min 2 1 0 max 3 2 2 texture crate sides 12 pitch 15 roll -10
cylinder min 2 1 2 max 3 2 3 texture crate along x sides 5 top 0 wrap 2 smooth
arch min -2 2 0 max 0 4 1 texture ramp along y from 0 to 180 thickness 0.2 sides 3 fit
sphere min -4 -4 0 max -3 -3 1 texture crate sides 4 sharp
hull at 3 3 0 at 4 3 0 at 3 4 0 at 4 4 0 at 3.5 3.5 1 texture crate on -z floor shift-on 0,-0.89,0.45 1 0 tile-on -z 3
wedge min 0 2 0 max 1 3 0.5 texture ramp rises -y turn -45 # over the floor
box min 3 -3 0 max 3.5 -1 2 texture crate entity hall
wedge min 3 -3 2 max 3.5 -1 3 texture ramp entity here rises -x entity hall unseen
ladder min -3.5 -1 0 max -3 0 2 facing -30
ladder min -1 -1 0 max 1 1 3 facing 90
force min -2 -2 0 max 2 2 1 push 1 0 30 throw 0 3 9 carry -2 0 0 gravity 0.5
force min 2 -3 0 max 3 -2 3 push 0 2 0 entity hall switch here
water min -3 -3 0 max 3 3 0.4 texture glass tile 3 switch here
model barrel at 1 2 1 turn 20 scale 0.5 animation \"Fan Action\"
path rails at 0 0 0 at 5 0 0 radius 1.5 at 5 4 1 at -3 4 1 radius 1
path here closed at 0 0 0 at 3 0 0 at 3 3 0
sweep rails min -0.3 0 max -0.2 0.1 texture crate sides 3 on +z ramp shift 0.5 0
sweep here min 0.1 0.1 max 0.3 0.2 texture ramp tile 0.5 fit sharp entity hall
repeat rails every 2 min -0.1 -0.4 0 max 0.1 0.4 0.1 texture crate tile-on -z 1 from 1 to 9.5 unseen
repeat-model rails every 4 model barrel at 0 1 0 turn 90 scale 0.5 solid box
entity crate name crate
model barrel at 2 2 1 entity crate
sprite glow at 1 2 3 size 1 height 2 color 255 200 100 alpha 0.5 brightness 2 blend add
mark arrow at 4 0 1.5 facing -1 0 0 size 1 turn 90 entity hall
mark stain at 0 0 0 facing 0 0.1 1
entity door name hall origin \"1 2 3\" open true
entity stop name here origin \"2 2 2\"
entity trigger min \"0 0 0\" max \"1 1.5 2\"
entity sign text \"Exit #2 \\\"now\\\"\" empty \"\" # not \"this\"";

/// Light that changes: a lamp that is switched, and a door that blocks light. So its level
/// has a layer for the one, for the other, and for both together.
const SWITCHED: &str = "isotope-map 1
spawn at -1 0 0
light at -1 0 1.5 radius 4
light at -1 0.5 1.5 radius 4 brightness 2 entity bulb
box min -2 -1 -0.2 max 2 1 0 texture floor
box min -0.1 -1 0 max 0.1 0 2 texture wall
box min -0.1 0 0 max 0.1 1 2 texture wood entity hall shadow
entity lamp name bulb on true pattern az
entity door name hall move \"0 0 2\"";

/// Two rooms, a doorway, a window, and a hole to the outside.
const ROOMS: &str = "isotope-map 1
spawn at 1 1 0
box min 0 0 -0.5 max 8.5 4 0 texture floor
box min 0 0 3 max 8 4 3.5 texture floor
box min 0 0 0 max 0.5 4 3 texture wall
box min 8 0 0 max 8.5 4 3 texture wall
box min 0 0 0 max 8.5 0.5 3 texture wall
box min 0 3.5 0 max 6 4 3 texture wall
box min 6 3.5 0 max 8 4 3 texture glass
box min 4 0 0 max 4.5 2 3 texture wall
box min 4 2 2 max 4.5 3 3 texture wall
box min 4 3 0 max 4.5 4 3 texture wall
wedge min 5 1 0 max 6 2 1 texture ramp rises -y turn 20";

pub const TEXT: Target = Target {
    name: "map_text",
    readers: &["map_text::parse"],
    shape: WORDS,
    seeds,
    // Some are too long.
    max_len: map_api::MAX_FILE_BYTES + 100,
    // The most shapes with the most sides take 66 MB.
    max_memory: 96 << 20,
    max_time: Duration::from_secs(10),
    run: |input| {
        check_values(input);
        let Ok(map) = map_text::parse(input) else {
            return false;
        };
        check_map(&map);
        check_edits(input, &map);
        true
    },
};

/// Each value of a line can be changed and taken out, also if the parser refuses the line.
/// All other values stay, unless the new one replaces them.
fn check_values(file: &[u8]) {
    const RELATED: [&[&str]; 3] = [
        &["tile", "tile-v", "wrap", "fit"],
        &["smooth", "sharp"],
        &["rises", "drops"],
    ];
    let text = String::from_utf8_lossy(file);
    let lines = text.lines().filter(|line| line.len() < 1000);
    // Words of the file, which can be anything.
    let mut words = text.split_whitespace().step_by(3);
    for line in lines.take(30) {
        for side in map_text::sides(line).into_iter().take(4) {
            // The parser may still refuse its name.
            if let Ok(new) = map_text::with_side(line, &side.name, "tile", Some("3")) {
                let sides = map_text::sides(&new);
                let new = sides.iter().find(|new| new.name == side.name).unwrap();
                assert_eq!(new.tile.as_deref(), Some("3"));
                assert_eq!((&new.texture, &new.shift), (&side.texture, &side.shift));
            }
        }
        let Some(known) = map_text::kind(line).and_then(map_text::statement) else {
            _ = map_text::with_value(line, "name", words.next());
            continue;
        };
        let read = |line: &str| -> Vec<Option<String>> {
            let names = known.values.iter().map(|value| &value.property.name);
            names.map(|name| map_text::read_value(line, name)).collect()
        };
        let old = read(line);
        for (i, setting) in known.values.iter().enumerate() {
            let name = setting.property.name.as_str();
            let choice = setting.property.allows.choices.last();
            let good = match (name, setting.words) {
                ("current", _) => "1 2 3",
                ("top" | "alpha", 1) => "1",
                ("facing", 3) => "0 1 0",
                (_, 0) => "true",
                (_, 1) => choice.map_or("5", |choice| &choice.name),
                (_, 2) => "5 6",
                _ => "5 6 7",
            };
            for value in [Some(good), words.next(), None] {
                let Ok(new) = map_text::with_value(line, name, value) else {
                    // Only a line that nobody can read refuses a good one.
                    let is_broken = old.iter().all(Option::is_none);
                    assert!(value != Some(good) || is_broken, "{line}: {name}");
                    continue;
                };
                assert_eq!(new.lines().count(), 1, "{line}: {name}");
                let new = read(&new);
                match value {
                    Some(value) if value == good => assert_eq!(new[i].as_deref(), value.into()),
                    None => assert_eq!(new[i], None, "{line}: {name}"),
                    _ => {}
                }
                for (j, other) in known.values.iter().enumerate() {
                    let pair = [name, &other.property.name];
                    let is_related = |names: &[&str]| pair.iter().all(|n| names.contains(n));
                    if i != j && !RELATED.iter().any(|names| is_related(names)) {
                        assert_eq!(new[j], old[j], "{line}: {name}");
                    }
                }
            }
        }
    }
}

/// An entity gets another value for one of its properties, and only for that. The same
/// goes for options of lights, the sky and the sun.
fn check_edits(file: &[u8], map: &Map) {
    let lines: Vec<&str> = std::str::from_utf8(file).unwrap().lines().collect();
    for (statement, name, value) in [
        ("ambient", "ambient", "1 2 3"),
        ("light", "color", "1 2 3"),
        ("light", "brightness", "7"),
        ("sky", "texture", "dunes"),
        ("sun", "direction", "0 0 -1"),
    ] {
        let mut same = lines.iter();
        let Some(line) = same.find(|line| map_text::kind(line) == Some(statement)) else {
            continue;
        };
        let new = map_text::with_option(line, name, Some(value)).unwrap();
        let expected: Vec<&str> = value.split(' ').collect();
        assert_eq!(map_text::option(&new, name), Some(expected));
        // The entity that changes a light isn't there.
        let alone = match statement {
            "light" => map_text::with_option(&new, "entity", None).unwrap(),
            _ => new.clone(),
        };
        let file = format!("isotope-map 1\nspawn at 0 0 0\n{alone}");
        map_text::parse(file.as_bytes()).unwrap();
        for other in ["at", "radius", "toward", "color", "top", "entity"] {
            if other != name {
                let old = map_text::option(line, other);
                assert_eq!(map_text::option(&new, other), old);
            }
        }
        let back = map_text::with_option(&new, name, None).unwrap();
        assert_eq!(map_text::option(&back, name), None);
    }
    for entity in map.entities.iter().take(4) {
        let line = lines[entity.line.unwrap() - 1];
        for (i, (name, _)) in entity.properties.iter().enumerate().take(4) {
            for value in [Some("say \"#1\" \\"), None] {
                let line = map_text::with_property(line, name, value).unwrap();
                let file = format!("isotope-map 1\nspawn at 0 0 0\n{line}");
                let new = map_text::parse(file.as_bytes()).unwrap();
                let mut expected = entity.properties.clone();
                match value {
                    Some(value) => expected[i].1 = value.into(),
                    None => drop(expected.remove(i)),
                }
                assert_eq!(new.entities[0].properties, expected);
            }
        }
    }
}

/// Moves and turns every shape, moves everything else with a place, and paints some
/// shapes and lines up their textures, as the editor does, in the text of the map.
pub const SHAPE_LINE: Target = Target {
    name: "shape_line",
    readers: &["editor_api::marks::marks", "editor_api::marks::Mark::kind"],
    shape: WORDS,
    seeds,
    max_len: 4096,
    max_memory: 16 << 20,
    max_time: Duration::from_secs(10),
    run: |input| {
        const BY: Vec3 = Vec3::new(1.0, 0.0, -0.1);
        let text = String::from_utf8_lossy(input);
        // Also lines that no format accepted.
        let shapes: Vec<_> = text.lines().map(ShapeLine::new).collect();
        let Ok(map) = map_text::parse(input) else {
            return false;
        };
        check_turns(&map, &text, &shapes);
        check_paint(&text, &map);
        check_alignment(&text, &map);
        check_marks(&text, &map);
        check_owners(&text, &map);
        let mut lines: Vec<String> = text.lines().map(String::from).collect();
        for brush in own_brushes(&map) {
            let i = brush.line.unwrap() - 1;
            let shape = shapes[i].as_ref().expect("the line of a shape");
            lines[i] = shape.moved(BY);
            if let Some((min, max)) = shape.bounds()
                && lines[i].trim_start().starts_with("box")
            {
                let (low, high) = brush.bounds();
                assert!(low.abs_diff_eq(min, 0.001) && high.abs_diff_eq(max, 0.001));
            }
        }
        let moved = match map_text::parse(lines.join("\n").as_bytes()) {
            Ok(moved) => moved,
            Err(error) => {
                let mut shapes = all_brushes(&map).filter(|b| b.line == error.line);
                let is_box = lines[error.line.unwrap() - 1]
                    .trim_start()
                    .starts_with("box");
                assert!(!is_box || shapes.any(|b| is_extreme(b.bounds())), "{error}");
                return true;
            }
        };
        assert_eq!(all_brushes(&moved).count(), all_brushes(&map).count());
        for (old, new) in own_brushes(&map).zip(own_brushes(&moved)) {
            let ((min, max), (low, high)) = (old.bounds(), new.bounds());
            let is_moved = |old: Vec3, new: Vec3| new.abs_diff_eq(old + BY, 0.002);
            assert!(is_moved(min, low) && is_moved(max, high), "{old:?} {new:?}");
        }
        true
    },
};

/// Everything that a group can have.
const PARTS: &str = "isotope-group 1 # a door
light at -3 2 0.5 radius 4 size 0.3 toward 0 0 0 cone 90
sprite glow at 1 2 3 size 1 height 2 blend add
mark arrow at 3 -2 1.5 facing -1 0 0 turn 90 entity \"hall\"
mark stain at 0 0 0 facing 0 0.1 1
spawn at 2 2 1
box min 1 -1 0 max 2 0 1 texture crate on +z ramp fit turn 30
hull at 3 3 0 at 4 3 0 at 3 4 0 at 4 4 0 at 3.5 3.5 1 texture crate
box min 3 -3 0 max 3.5 -1 2 texture crate entity \"hall\"
water min -4 -4 -1 max 0 0 0 texture crate tile 3 current 0.5 -1 0
ladder min 1 3 0 max 2 3.5 4 facing 90
force min 1 3 0 max 2 3.5 4 push 1 0 30 throw 0 3 9 carry -2 0 0 gravity 0.5
path hall at 0 0 0 at 5 0 0 radius 1.5 at 5 4 1
path hall-2 closed at 0 0 0 at 3 0 0 at 3 3 0 # loop
sweep hall min -0.3 0 max 0.2 0.1 texture crate entity \"hall\" # rail
repeat-model hall-2 every 4 model barrel at 0 1 0
entity door name hall origin \"1 2 3\"
entity trigger name \"a \\\"b\\\"-7\" target \"hall name name-2 door\" min \"0 0 0\" max \"1 1.5 2\"
entity trigger name name-2 target hall # here";

pub const GROUP: Target = Target {
    name: "group",
    readers: &[
        "shape_tools::group::Group::placed",
        "shape_tools::group::Group::read",
        "shape_tools::group::Group::save",
        "shape_tools::group::bounds",
        "shape_tools::group::copies",
        "shape_tools::group::parts",
        "shape_tools::group::switched",
    ],
    shape: WORDS,
    seeds: || vec![PARTS.into()],
    // Some are too long.
    max_len: MAX_GROUP_BYTES + 100,
    max_memory: 96 << 20,
    max_time: Duration::from_secs(10),
    run: |input| {
        let group = match Group::read(input, map_text::FORMAT) {
            Ok(group) => group,
            Err(error) => {
                let count = String::from_utf8_lossy(input).lines().count();
                assert!(error.line.is_none_or(|line| (1..=count).contains(&line)));
                return false;
            }
        };
        let text = String::from_utf8_lossy(input);
        let entities: Vec<_> = group.map().entities.iter().filter_map(|e| e.line).collect();
        let shapes = all_brushes(group.map()).filter_map(|brush| brush.line);
        let volumes = group.map().volumes.iter().filter_map(|volume| volume.line);
        let paths: Vec<_> = group.map().paths.iter().filter_map(|p| p.line).collect();
        let all = shapes.chain(volumes).chain(entities.iter().copied());
        let all = all.chain(paths.iter().copied());
        let sprites = group.map().sprites.iter().filter_map(|s| s.line);
        let marks = group.map().marks.iter().filter_map(|m| m.line);
        let all = all.chain(sprites).chain(marks);
        let all: Vec<_> = all.collect();
        let mut types = EntityTypes::default();
        let trigger = EntityType::new("trigger", "").links("target", "");
        types.register(trigger).unwrap();
        if let Ok(file) = Group::save(&all, group.map(), &text, map_text::FORMAT, &types) {
            let saved = Group::read(file.as_bytes(), map_text::FORMAT).unwrap();
            assert_eq!(saved.map().entities.len(), entities.len());
            assert_eq!(saved.map().movers.len(), group.map().movers.len());
            assert_eq!(saved.map().volumes.len(), group.map().volumes.len());
            assert_eq!(saved.map().paths.len(), paths.len());
            assert_eq!(saved.map().sprites.len(), group.map().sprites.len());
            assert_eq!(saved.map().marks.len(), group.map().marks.len());
        }

        if let Ok(set) = Set::new(&text) {
            let options = Options {
                width: Some(set.width() + 1.0),
                ..Options::default()
            };
            assert!(!set.along("rails", &options).unwrap_or_default().is_empty());
        }

        // Into a map that has the same names already.
        let lines: Vec<&str> = text.lines().collect();
        let named = entities.iter().chain(&paths);
        let named: Vec<&str> = named.map(|line| lines[line - 1]).collect();
        let old = format!("isotope-map 1\nspawn at 0 0 0\n{}", named.join("\n"));
        let into = map_text::parse(old.as_bytes()).unwrap();
        let placed = group.placed(Vec3::new(1.0, 0.0, -0.1), &into, &types);
        let file = format!("{old}\n{}", placed.join("\n"));
        let Ok(map) = map_text::parse(file.as_bytes()) else {
            // Too many entities or paths, too long a value, or a shape that breaks or is too far away.
            return true;
        };
        check_names(&into, &map);
        assert_eq!(map.brushes.len(), group.map().brushes.len());
        assert_eq!(map.movers.len(), group.map().movers.len());
        assert_eq!(map.volumes.len(), group.map().volumes.len());
        assert_eq!(map.paths.len(), 2 * paths.len());
        assert_eq!(map.sprites.len(), group.map().sprites.len());
        assert_eq!(map.marks.len(), group.map().marks.len());
        true
    },
};

/// The second half of the entities are those of `old` again, with names of their own,
/// and links that lead to the same entities among them.
fn check_names(old: &Map, map: &Map) {
    let (first, second) = map.entities.split_at(old.entities.len());
    assert_eq!(first.len(), second.len());
    let name = |e: &Entity| {
        let mut all = e.properties.iter();
        let name = all.find(|(property, _)| property == "name");
        name.map(|(_, name)| name.clone())
            .filter(|name| !name.is_empty())
    };
    let pairs = first.iter().zip(second);
    let new: BTreeMap<_, _> = pairs.filter_map(|(a, b)| name(a).zip(name(b))).collect();
    assert!(new.values().all(|name| !new.contains_key(name)));
    for (a, b) in first.iter().zip(second) {
        assert_eq!(name(a).map(|name| &new[&name]), name(b).as_ref());
        let target = |e: &Entity| {
            let mut all = e.properties.iter();
            let (_, names) = all.find(|(property, _)| property == "target")?;
            let names = names.split_whitespace().map(String::from);
            (e.type_name == "trigger").then_some(names.collect::<Vec<_>>())
        };
        let follow = |name: String| new.get(&name).cloned().unwrap_or(name);
        let expected = target(a).map(|names| names.into_iter().map(follow).collect());
        assert_eq!(expected, target(b));
    }
}

/// Whether a shape can break if it is rounded a little differently, or be too far
/// away after a change. A turned one can have a `max` outside its bounds.
pub(super) fn is_extreme((min, max): (Vec3, Vec3)) -> bool {
    let (size, middle) = (max - min, (min + max) / 2.0);
    let reach = middle.abs().max_element() + size.length() / 2.0;
    // Water can be 0.01 thin, and a little less after rounding.
    size.min_element() < 0.0101 || reach > 900.0
}

/// Only the side that was painted has the new texture afterwards.
fn check_paint(text: &str, map: &Map) {
    const NEW: &str = "just-painted";
    let named = all_brushes(map).filter(|b| b.faces().iter().any(|f| f.side.is_some()));
    for brush in named.take(4) {
        let line = brush.line.unwrap();
        for side in brush
            .faces()
            .iter()
            .map(|f| f.side.as_deref())
            .chain([None])
        {
            let mut lines: Vec<String> = text.lines().map(String::from).collect();
            let shape = ShapeLine::new(&lines[line - 1]).unwrap();
            lines[line - 1] = shape.painted(side, NEW).unwrap();
            let painted = map_text::parse(lines.join("\n").as_bytes()).unwrap();
            let new = all_brushes(&painted)
                .find(|b| b.line == Some(line))
                .unwrap();
            for (old, new) in brush.faces().iter().zip(new.faces()) {
                let expected = match side.is_none() || side == old.side.as_deref() {
                    true => NEW,
                    false => &map.textures[old.paint.texture],
                };
                assert_eq!(painted.textures[new.paint.texture], expected);
            }
        }
    }
}

/// The texture of each shape can be given a size, stretched and moved.
fn check_alignment(text: &str, map: &Map) {
    let parsed = |line: usize, new: &str| {
        let mut lines: Vec<&str> = text.lines().collect();
        lines[line - 1] = new;
        let new = map_text::parse(lines.join("\n").as_bytes()).expect(new);
        let brush = all_brushes(&new).find(|b| b.line == Some(line));
        brush.unwrap().clone()
    };
    for brush in all_brushes(map).take(4) {
        let line = brush.line.unwrap();
        let shape = ShapeLine::new(text.lines().nth(line - 1).unwrap()).unwrap();
        let fit = shape.with_fit(true);
        assert!(ShapeLine::new(&fit).unwrap().is_fit(), "{fit}");
        parsed(line, &fit);
        let free = shape.with_fit(false);
        let free = ShapeLine::new(&free).unwrap();
        assert!(!free.is_fit(), "{}", free.text);
        let sized = free.replaced(free.set("tile", "4"));
        let sized = ShapeLine::new(&sized).unwrap();
        let [still, moved] = [[0.0, 0.0], [0.25, -0.5]].map(|by| sized.with_shift(by));
        let (still, moved) = (parsed(line, &still), parsed(line, &moved));
        if !["box", "wedge", "hull"].contains(&shape.kind) {
            continue;
        }
        // Sides with a size or a shift of their own keep it.
        let words: Vec<&str> = shape.text.split_whitespace().collect();
        let has_own = |face: &Face| {
            let mut pairs = words.windows(2);
            pairs.any(|pair| pair[0].ends_with("-on") && face.side.as_deref() == Some(pair[1]))
        };
        let faces = still.faces().iter().zip(moved.faces());
        for (a, b) in faces.filter(|(face, _)| !has_own(face)) {
            let is_near = |a: f32, b: f32| (a - b).abs() < 0.002;
            assert!(is_near(a.paint.u.truncate().length(), 0.25));
            assert!(is_near(b.paint.u.w, a.paint.u.w + 0.25));
            assert!(is_near(b.paint.v.w, a.paint.v.w - 0.5));
        }
    }
}

/// Each light, player start, ladder, force and entity with a place gets to another one, and
/// the rest of the map stays.
fn check_marks(text: &str, map: &Map) {
    const BY: Vec3 = Vec3::new(1.0, 0.0, -0.1);
    let types = EntityTypes::default();
    for mark in marks(map) {
        let is_area = matches!(
            mark.kind(map, &types),
            Kind::Area | Kind::Ladder | Kind::Force
        );
        assert_eq!(is_area, mark.has_size(), "{mark:?}");
    }
    // The sun follows the first player start.
    let marks = |map: &Map| -> Vec<Mark> {
        let all = marks(map).into_iter();
        let is_own = |line| map.followed_by(line).is_none();
        all.filter(|mark| mark.line.is_some_and(is_own)).collect()
    };
    let all = marks(map);
    let is_far = |p: Vec3| p.abs().max_element() > MAX_COORDINATE - 2.0;
    for (i, mark) in all.iter().enumerate().take(8) {
        let mut lines: Vec<String> = text.lines().map(String::from).collect();
        let line = &mut lines[mark.line.unwrap() - 1];
        *line = ShapeLine::new(line).expect("a place").moved(BY);
        let (min, max) = mark.bounds;
        let is_volume = matches!(mark.thing, Thing::Ladder(_) | Thing::Force(_));
        if is_far(min) || is_far(max) || is_volume && is_extreme(mark.bounds) {
            continue;
        }
        let moved = match map_text::parse(lines.join("\n").as_bytes()) {
            Ok(moved) => marks(&moved),
            Err(error) => {
                let is_light = matches!(mark.thing, Thing::Light(_));
                assert!(is_light && error.message.contains("toward"), "{error}");
                continue;
            }
        };
        assert_eq!(moved.len(), all.len());
        for (j, (old, new)) in all.iter().zip(&moved).enumerate() {
            let by = if i == j { BY } else { Vec3::ZERO };
            let is_moved = |old: Vec3, new: Vec3| new.abs_diff_eq(old + by, 0.002);
            let ((min, max), (low, high)) = (old.bounds, new.bounds);
            assert!(is_moved(min, low) && is_moved(max, high), "{old:?} {new:?}");
        }
    }
}

/// Each shape can go to another entity and back to the world, and nothing else changes.
fn check_owners(text: &str, map: &Map) {
    const NEW: &str = "just \"#1\" \\";
    let entity = "entity door name \"just \\\"#1\\\" \\\\\"";
    let count = all_brushes(map).count();
    let mut shapes: Vec<_> = all_brushes(map).filter_map(|b| b.line).collect();
    shapes.dedup();
    for line in shapes.into_iter().take(4) {
        for name in [Some(NEW), None] {
            let mut lines: Vec<String> = text.lines().map(String::from).collect();
            let shape = ShapeLine::new(&lines[line - 1]).expect("the line of a shape");
            lines[line - 1] = shape.with_owner(name);
            lines.push(entity.into());
            let new = match map_text::parse(lines.join("\n").as_bytes()) {
                Ok(new) => new,
                Err(error) => {
                    let is_limit = error.message.contains("too many");
                    assert!(is_limit || text.contains("just"), "{error}");
                    continue;
                }
            };
            assert_eq!(all_brushes(&new).count(), count);
            let is_on_line = |b: &Brush| b.line == Some(line);
            let owner = new.movers.iter().find(|m| m.brushes.iter().any(is_on_line));
            let expected = name.map(|_| new.entities.len() - 1);
            assert_eq!(owner.map(|mover| mover.entity), expected);
        }
    }
}

/// Turned to either side, each shape, water, ladder and force is as wide as it was deep.
fn check_turns(map: &Map, text: &str, shapes: &[Option<ShapeLine>]) {
    let bounds = |map: &Map| {
        let mut all: BTreeMap<usize, (Vec3, Vec3)> = BTreeMap::new();
        let volumes = map.volumes.iter().map(|v| (v.line, (v.min, v.max)));
        let shapes = all_brushes(map).map(|b| (b.line, b.bounds()));
        for (line, (min, max)) in shapes.chain(volumes) {
            let line = all.entry(line.unwrap()).or_insert((min, max));
            *line = (line.0.min(min), line.1.max(max));
        }
        all
    };
    let mut before = bounds(map);
    // What follows a path turns only with that.
    before.retain(|line, _| map.followed_by(*line).is_none());
    for to_left in [true, false] {
        let mut lines: Vec<String> = text.lines().map(String::from).collect();
        for line in before.keys() {
            let shape = shapes[line - 1].as_ref().expect("the line of a shape");
            lines[line - 1] = shape.turned(to_left, 0.5).expect("only numbers");
        }
        let turned = match map_text::parse(lines.join("\n").as_bytes()) {
            Ok(turned) => bounds(&turned),
            Err(error) => {
                let line = error.line.unwrap();
                let kind = lines[line - 1].split_whitespace().next();
                let is_box = matches!(kind, Some("box" | "ladder" | "water" | "force"));
                assert!(!is_box || is_extreme(before[&line]), "{error}");
                continue;
            }
        };
        for (line, (min, max)) in &before {
            let (low, high) = turned[line];
            let (size, new) = (max - min, high - low);
            let error = 0.01 + size.max_element() * 0.001;
            let is_same = new.abs_diff_eq(Vec3::new(size.y, size.x, size.z), error);
            assert!(is_same, "{} from {size} to {new}", lines[line - 1]);
        }
    }
}

/// Without what follows a path. That has no place of its own, and gets other pieces if the
/// path turns.
pub(super) fn own_brushes(map: &Map) -> impl Iterator<Item = &Brush> {
    let is_own = |brush: &&Brush| {
        brush
            .line
            .is_none_or(|line| map.followed_by(line).is_none())
    };
    all_brushes(map).filter(is_own)
}

pub(super) fn all_brushes(map: &Map) -> impl Iterator<Item = &Brush> {
    let moving = map.movers.iter().flat_map(|mover| &mover.brushes);
    map.brushes.iter().chain(moving)
}

/// Triangles in and around a box, some with impossible corners.
fn model_shape(input: &[u8]) -> ModelShape {
    let number = |bytes: &[u8; 4]| match bytes[0] % 32 {
        0 => f32::from_le_bytes(*bytes),
        _ => f32::from(bytes[1] % 32) / 8.0 - 2.0,
    };
    let numbers: Vec<f32> = input.as_chunks().0.iter().map(number).collect();
    let corners: Vec<Vec3> = numbers
        .as_chunks()
        .0
        .iter()
        .map(|c| Vec3::from(*c))
        .collect();
    ModelShape {
        min: Vec3::splat(-1.5),
        max: Vec3::splat(1.5),
        opaque: corners.as_chunks().0.to_vec(),
    }
}

pub const BUILD: Target = Target {
    name: "map_build",
    readers: &[
        "map_build::build",
        "map_build::file::describe",
        "map_build::flicker::flickers",
        "map_build::lamps::all",
        "map_build::models::Models::new",
        "map_build::models::all",
        "map_build::relight::Lit::new",
        "map_build::relight::Lit::relight",
        "map_build::solve::Scene::new",
        "map_build::solve::Solver::new",
        "map_build::solve::Water::all",
        "map_build::solve::changing::doors",
    ],
    shape: WORDS,
    seeds: || vec![SMALL.into(), SWITCHED.into()],
    // Larger maps are allowed to take half a minute each.
    max_len: 4096,
    max_memory: 128 << 20,
    max_time: Duration::from_secs(60),
    run: |input| {
        let Ok(mut map) = map_text::parse(input) else {
            return false;
        };
        let shape = std::sync::Arc::new(model_shape(input));
        for model in &mut map.models {
            model.shape = Some(shape.clone());
        }
        // Every second texture is glass, and every third shines.
        let surfaces = (0..map.textures.len()).map(|i| Surface {
            alpha: 0.5,
            transparency: [Transparency::None, Transparency::Blended][i % 2],
            light: [0.0, 0.0, 5.0][i % 3],
            ..Surface::default()
        });
        let surfaces: Vec<_> = surfaces.collect();
        let settings = Settings::new(Quality::Preview);
        let Ok(level) = map_build::build(&map, &surfaces, settings) else {
            return false;
        };
        check_level(&level);
        let mut mixed = level.clone();
        assert!(check_mixing(&mut mixed), "other pages without any layer");
        drop(mixed);
        let see_through: Vec<_> = surfaces.iter().map(Surface::is_see_through).collect();
        for flicker in map_build::flickers(&map, &see_through, &level.visibility) {
            let [a, b] = flicker.brushes;
            assert!(a < b && b < map.brushes.len());
            assert!(flicker.place.is_finite() && flicker.area > 0.0);
        }
        assert!(level.parts.iter().all(|p| p.texture < map.textures.len()));
        let mut movers = level.parts.iter().filter_map(|p| p.mover);
        assert!(movers.all(|mover| mover < map.movers.len()));
        let mut waters = level.parts.iter().filter_map(|p| p.water);
        assert!(waters.all(|water| map.volumes[water].water().is_some()));
        assert!(Level::decode(&level.encode()).is_ok());
        let lit = Lit::new(&map, &surfaces, settings.quality, &level);
        let mut moved = map;
        for light in &mut moved.lights {
            light.position.x += 0.5;
        }
        if let Ok(level) = lit.relight(&moved, &surfaces, settings.threads, |_| true) {
            check_level(&level);
        }
        true
    },
};

pub const VISIBILITY: Target = Target {
    name: "map_visibility",
    readers: &[
        "map_visibility::Visibility::new",
        "map_visibility::Visibility::find",
        "map_visibility::find_leak",
        "map_visibility::leaves::Leaves::connect",
        "map_visibility::leaves::Leaves::new",
        "map_visibility::reached",
        "map_visibility::space::Space::around",
        "map_visibility::space::Space::new",
        "map_visibility::space::starts",
    ],
    shape: WORDS,
    seeds: || vec![ROOMS.into(), SMALL.into()],
    max_len: 64 << 10,
    max_memory: 64 << 20,
    max_time: Duration::from_secs(20),
    run: |input| {
        let Ok(map) = map_text::parse(input) else {
            return false;
        };
        let see_through: Vec<_> = map.textures.iter().map(|name| name == "glass").collect();
        let (visibility, unseen) = Visibility::find(&map, &see_through);
        for brush in &map.brushes {
            let (min, max) = brush.bounds();
            let corners = [min, max.with_z(min.z), max];
            unseen.hides(&visibility, &corners, Vec3::X);
        }
        let file = visibility.encode();
        let (read, rest) = Visibility::decode(&file).unwrap();
        assert!(rest.is_empty() && read.encode() == file);
        map_visibility::reached(&map);
        assert!(map_visibility::find_leak(&map).is_none_or(Vec3::is_finite));

        // Whoever looks from a spawn along a line sees what it meets first.
        let solid = map.brushes.iter().filter(|b| hides(b, &see_through));
        let solid: Vec<&Brush> = solid.collect();
        let spawns = map.spawns.iter().take(4);
        for eye in spawns.map(|s| s.position + Vec3::Z) {
            if solid.iter().any(|b| b.contains(eye)) {
                continue;
            }
            for i in 0..100 {
                let (up, around) = (i as f32 * 0.02 - 0.99, i as f32 * 2.4);
                let flat = (1.0 - up * up).sqrt();
                let direction = Vec3::new(around.cos() * flat, around.sin() * flat, up);
                let hits = solid.iter().filter_map(|b| hit(b, eye, direction));
                if let Some(distance) = hits.min_by(f32::total_cmp) {
                    let place = eye + direction * distance;
                    let near = 1e-3 + distance * 1e-3;
                    let is_seen = visibility.sees_box(eye, place - near, place + near);
                    assert!(is_seen, "{place} is hidden from {eye}");
                }
            }
        }
        true
    },
};

/// How far along a line a brush begins.
fn hit(brush: &Brush, from: Vec3, direction: Vec3) -> Option<f32> {
    let (mut enter, mut leave) = (0.0f32, f32::MAX);
    for face in brush.faces() {
        let height = face.plane.normal.dot(from) - face.plane.distance;
        let slope = face.plane.normal.dot(direction);
        if slope < 0.0 {
            enter = enter.max(-height / slope);
        } else if slope > 0.0 {
            leave = leave.min(-height / slope);
        } else if height > 0.0 {
            return None;
        }
    }
    (enter < leave).then_some(enter)
}

/// The light that a cache keeps, up to the pages. They come last, are 1 MiB each
/// and can hold anything, so damage to them would find nothing.
pub const LEVEL: Target = Target {
    name: "level",
    readers: &[
        "map_build::file::Level::decode",
        "map_visibility::file::Visibility::decode",
        "map_visibility::areas::Areas::decode",
    ],
    shape: Shape::Packet,
    seeds: || {
        let vertex = |x: f32, y: f32| Vertex {
            position: [x, y, 0.0],
            uv: [2.0 * x, -y],
            light_uv: [x / 4.0, y / 4.0],
            normal: [0.0, 0.0, 1.0],
        };
        let map = map_text::parse(ROOMS.as_bytes()).unwrap();
        let visibility = Visibility::new(&map, &[]);
        let part = |texture: usize| Part {
            mover: [None, Some(3)][texture % 2],
            water: [Some(2), None][texture % 2],
            texture,
            page: 0,
            areas: (0..visibility.areas())
                .filter(|a| a % 2 == texture % 2)
                .collect(),
            vertices: vec![vertex(0., 0.), vertex(4., 0.), vertex(4., 4.)],
            indices: vec![0, 1, 2],
        };
        // The light of a small map, with as many layers, but only a few small patches.
        let level = |parts, map: &str| {
            let map = map_text::parse(map.as_bytes()).unwrap();
            let settings = Settings::new(Quality::Preview);
            let built = map_build::build(&map, &[], settings).unwrap();
            let patch = |x: u32, seed: usize| Patch {
                page: 0,
                x,
                y: 3,
                width: 2,
                rgb: (0..18).map(|i| (i * 13 + seed * 50) as u8).collect(),
            };
            let layers = built.layers.iter().enumerate();
            let layers = layers.map(|(i, layer)| Layer {
                patches: vec![patch(0, i), patch(2 + 2 * i as u32, i)],
                ..layer.clone()
            });
            Level {
                parts,
                pages: vec![vec![0; PAGE_BYTES]],
                visibility: visibility.clone(),
                layers: layers.collect(),
                air: built.air,
            }
        };
        let block = "isotope-map 1\nspawn at 0 0 2\nbox min 0 0 0 max 2 1 1 texture a";
        let switched = level(vec![part(0)], SWITCHED);
        assert_eq!(switched.layers.len(), 3);
        [
            level(vec![part(0), part(9)], block),
            level(vec![], block),
            switched,
        ]
        .map(|level| without_pages(&level.encode()).into())
        .into()
    },
    max_len: 4096,
    max_memory: 8 << 20,
    max_time: Duration::from_secs(3),
    run: |input| {
        let pages = input.first_chunk().map_or(0, |b| u32::from_le_bytes(*b));
        let mut file = input.to_vec();
        file.resize(input.len() + pages.min(2) as usize * PAGE_BYTES, 0);
        let Ok(mut level) = Level::decode(&file) else {
            return false;
        };
        check_level(&level);
        // Patches may overlap here, which leaves other colors, but nothing worse.
        check_mixing(&mut level);
        check_level(&level);
        // The light in the air is kept as it is without any layer.
        assert!(level.encode() == file);
        true
    },
};

const PAGE_BYTES: usize = (PAGE_SIZE * PAGE_SIZE * 4) as usize;

/// Of a file with one page.
fn without_pages(file: &[u8]) -> &[u8] {
    &file[..file.len() - PAGE_BYTES]
}

/// Changes the light with shares of all kinds, also impossible ones. Returns whether the
/// pages are the same as before once no layer is there any more.
fn check_mixing(level: &mut Level) -> bool {
    let Some(mut mixer) = Mixer::new(&level.pages, &level.layers) else {
        assert!(level.layers.is_empty() && !level.air.set(&[1.0]));
        return true;
    };
    let count = level.layers.len();
    let odd = [f32::NAN, -1.0, 7.0, f32::INFINITY, 0.3, f32::NEG_INFINITY];
    let odd: Vec<f32> = odd.into_iter().cycle().take(count + 1).collect();
    let none = vec![0.0; count];
    for shares in [&vec![1.0; count][..], &odd, &odd[1..], &[0.5], &[], &none] {
        for changed in mixer.set(shares) {
            assert!(changed.page < level.pages.len());
            assert!(!changed.rows.is_empty() && changed.rows.end <= PAGE_SIZE);
        }
        level.air.set(shares);
        // The same again is no change.
        assert!(mixer.set(shares).is_empty() && !level.air.set(shares));
        for eye in [Vec3::ZERO, Vec3::ONE] {
            let light = level.air.light(eye).into_iter().flatten();
            assert!(light.into_iter().all(|side| side.is_finite()));
        }
    }
    mixer.pages() == level.pages
}

fn check_level(level: &Level) {
    let visibility = &level.visibility;
    for eye in [Vec3::ZERO, Vec3::ONE, Vec3::new(5.0, 2.0, 1.0)] {
        let area = visibility.area(eye);
        assert!(area.is_none_or(|area| visibility.visible(area).has(area)));
        assert!(visibility.sees_box(eye, eye, eye));
        let light = level.air.light(eye).into_iter().flatten();
        assert!(light.into_iter().all(|side| side.is_finite()));
    }
    assert!(level.pages.iter().all(|p| p.len() == PAGE_BYTES));
    for part in &level.parts {
        assert!(part.page < level.pages.len());
        assert!(part.indices.len().is_multiple_of(3));
        let count = part.vertices.len() as u32;
        assert!(part.indices.iter().all(|i| *i < count));
        for vertex in &part.vertices {
            assert!(
                vertex
                    .position
                    .iter()
                    .chain(&vertex.uv)
                    .all(|n| n.is_finite())
            );
            assert!(vertex.light_uv.iter().all(|n| (0.0..=1.0).contains(n)));
        }
    }
}

/// Lets something fall at the first spawns.
fn fall(map: &Map) {
    let mut rigid = (rigid_small::BACKEND.create)(map);
    let part = |spawn: &Spawn| rigid_api::Part {
        solids: vec![Solid::Box {
            half: Vec3::new(0.2, 0.3, 0.5),
            place: Place::HOME,
        }],
        mass: 50.0,
        moving: Moving {
            place: Place::at(spawn.position + Vec3::Z),
            velocity: Vec3::X,
            spin: Vec3::Y,
        },
    };
    let spawns = map.spawns.iter().take(4);
    let bodies = spawns.filter_map(|spawn| {
        rigid.add(&Assembly {
            parts: vec![part(spawn)],
            ..Assembly::default()
        })
    });
    let bodies: Vec<_> = bodies.collect();
    for i in 0..60 {
        for mover in 0..map.movers.len().min(4) {
            let to = Vec3::new(0.02, 0.01, 0.03) * (mover as f32 - 1.5) * i as f32;
            rigid.move_mover(mover, to.into());
        }
        rigid.step(1.0 / 60.0, &|_, _| Around {
            gain: Vec3::NEG_Z * 20.0,
            ..Around::default()
        });
    }
    for body in bodies {
        let parts = rigid.parts(body);
        assert!(parts.iter().all(|part| part.place.is_finite()));
    }
}

pub const PHYSICS: Target = Target {
    name: "map_physics",
    readers: &["physics_classic::Classic::new", "physics_api::check_spawns"],
    shape: WORDS,
    seeds,
    max_len: 256 << 10,
    max_memory: 64 << 20,
    max_time: Duration::from_secs(10),
    run: |input| {
        let Ok(map) = map_text::parse(input) else {
            return false;
        };
        let mut physics = (physics_classic::BACKEND.create)(&map);
        if let Err(error) = physics_api::check_spawns(&map, physics.as_ref()) {
            assert!(error.line.is_some() && error.fix.is_some());
        }
        for spawn in map.spawns.iter().take(4) {
            let mut player = PlayerState::at(spawn.position);
            for i in 0..60 {
                let command = Command {
                    forward: 127,
                    side: if i < 30 { 0 } else { -127 },
                    yaw: spawn.yaw,
                    pitch: (i / 8) as f32 * 0.4 - 1.4,
                    jump: i % 20 == 0,
                    duck: i % 16 > 12,
                    use_key: false,
                };
                physics.move_player(&mut player, &command, &[], 1.0 / 60.0);
                for mover in 0..map.movers.len().min(4) {
                    let to = Vec3::new(0.02, 0.01, 0.03) * (mover as f32 - 1.5) * i as f32;
                    physics.move_mover(mover, to.into(), &mut [&mut player]);
                }
                physics.ridden(&player);
                physics.looked_at(player.eye(), command.direction() * 2.0);
                assert!(player.position.is_finite() && player.velocity.is_finite());
            }
        }
        fall(&map);
        true
    },
};

pub const TUMBLING: Target = Target {
    name: "tumbling",
    readers: &["game_server::tumbling::Tumbling::new"],
    shape: WORDS,
    seeds: || vec![TURNING.to_vec()],
    max_len: 64 << 10,
    max_memory: 64 << 20,
    max_time: Duration::from_secs(10),
    run: |input| map_text::parse(input).is_ok_and(|map| tumble(&map)),
};

const TURNING: &[u8] = b"isotope-map 1
box min -9 -9 -1 max 9 9 0 texture a
wedge min 2 -2 0 max 4 2 1 texture a rises +x
water min -9 4 0 max 9 9 2 texture a
force min -4 -9 0 max -2 -5 1 carry 1 0 0
spawn at 0 0 0
entity door name door move \"0 0 3\" touch true
box min -1 -1 1.9 max 1 1 2.2 texture a entity door
entity pushable name a turns true speed 2
box min 3 -0.5 2 max 4 0.5 3 texture a entity a
cylinder min 3.2 -0.3 3 max 3.8 0.3 4 sides 6 texture a entity a
entity pushable name b turns true floats false
box min 0 5 3 max 0.4 5.4 3.5 texture a entity b
entity pushable name c
box min 3 -0.5 4.5 max 4 0.5 5 texture a entity c
entity pushable name d turns true carry true
box min -3 -7 1 max -2.5 -6.5 1.3 texture a entity d
";

/// Lets a server move what the map wants to turn freely, for a second.
fn tumble(map: &Map) -> bool {
    let modules: [&dyn modules::Module; 2] =
        [&mechanisms::MechanismsModule, &pushables::PushablesModule];
    let types = modules::assemble(&modules).unwrap().take().unwrap();
    let config = game_server::Config {
        map,
        map_name: "fuzz".into(),
        map_checksum: 0,
        max_players: 1,
        entity_types: types,
    };
    let endpoint = Box::new(net_memory::Network::default().endpoint());
    let server = game_server::Server::new(endpoint, physics_classic::BACKEND, config);
    let Ok(mut server) = server else {
        return false;
    };
    server.let_fall(rigid_small::BACKEND, map);
    for tick in 1..=60 {
        server.update(Duration::from_secs(tick) / 60);
    }
    let world = server.world();
    for id in world.ids() {
        if let Ok(body) = world.body(id) {
            let bounds = world.bounds(id).unwrap();
            assert!(bounds.min.is_finite() && bounds.max.is_finite());
            let free = body.free.unwrap_or_default();
            assert!(free.velocity.is_finite() && free.spin.is_finite());
        }
    }
    true
}

fn seeds() -> Vec<Vec<u8>> {
    let own = content::map_names().filter_map(content::map);
    let small = [SMALL, SWITCHED].map(Vec::from);
    own.map(Vec::from).chain(small).collect()
}

fn check_map(map: &Map) {
    let brushes = || {
        let movers = map.movers.iter().flat_map(|m| &m.brushes);
        map.brushes.iter().chain(movers)
    };
    assert!(brushes().count() <= MAX_BRUSHES && map.lights.len() <= MAX_LIGHTS);
    assert!(map.movers.len() <= MAX_MOVERS);
    for (i, mover) in map.movers.iter().enumerate() {
        assert!(mover.entity < map.entities.len());
        assert!(!mover.brushes.is_empty() || map.models_of(i).next().is_some());
        assert!(map.movers[..i].iter().all(|m| m.entity != mover.entity));
    }
    assert!((1..=MAX_SPAWNS).contains(&map.spawns.len()));
    assert!(map.textures.len() <= MAX_TEXTURES);
    assert!(map.entities.len() <= MAX_ENTITIES);
    for entity in &map.entities {
        assert!(entity.line.is_some() && entity.properties.len() <= MAX_PROPERTIES);
        assert!(entity.properties.iter().all(|(_, v)| v.len() <= MAX_VALUE));
    }
    let inside = |p: Vec3| p.is_finite() && p.abs().max_element() <= MAX_COORDINATE;
    assert!(map.ambient.is_finite() && map.sky.is_finite());
    let is_direction = |d: Vec3| (d.length() - 1.0).abs() < 1e-3;
    if let Some(sun) = map.sun {
        assert!(is_direction(sun.direction) && sun.color.is_finite());
    }
    for light in &map.lights {
        assert!(inside(light.position) && light.color.is_finite() && light.radius > 0.0);
        assert!((0.0..=10.0).contains(&light.size));
        if let Some(cone) = light.cone {
            assert!(is_direction(cone.direction) && cone.edge < cone.full);
        }
    }
    assert!(map.volumes.len() <= MAX_VOLUMES);
    for volume in &map.volumes {
        assert!(inside(volume.min) && inside(volume.max));
        assert!(volume.min.cmplt(volume.max).all());
        let is_force = matches!(volume.kind, VolumeKind::Force(_));
        assert!(
            volume
                .mover
                .is_none_or(|mover| is_force && mover < map.movers.len())
        );
        assert!(
            volume
                .switch
                .is_none_or(|switch| switch < map.entities.len())
        );
        match volume.kind {
            VolumeKind::Ladder { facing } => assert!(is_direction(facing) && facing.z == 0.0),
            VolumeKind::Water {
                paint,
                drag,
                current,
                ..
            } => {
                assert!((0.5..=10.0).contains(&drag));
                assert!(current.length() <= map_text::MAX_CURRENT);
                assert!(paint.texture < map.textures.len());
                assert!(paint.u.is_finite() && paint.v.is_finite());
                assert!(volume.water().is_some());
            }
            VolumeKind::Force(Force {
                push,
                throw,
                carry,
                gravity,
            }) => {
                assert!(push.length() <= map_api::MAX_PUSH);
                assert!(throw.length() <= map_api::MAX_THROW);
                assert!(carry.length() <= map_api::MAX_CARRY && carry.z == 0.0);
                assert!((0.0..=map_api::MAX_GRAVITY).contains(&gravity));
            }
        }
    }
    assert!(map.paths.len() <= MAX_PATHS);
    let points = map.paths.iter().map(|path| path.path.points().len());
    assert!(points.sum::<usize>() <= MAX_PATH_POINTS);
    for (i, NamedPath { line, name, path }) in map.paths.iter().enumerate() {
        assert!(line.is_some() && map.paths[..i].iter().all(|other| other.name != *name));
        assert!(path.length() > 0.0 && path.length().is_finite());
        for step in 0..=10 {
            let spot = path.at(path.length() * f64::from(step) / 10.0);
            assert!(spot.place.abs().max_element() <= MAX_COORDINATE + 0.01);
            assert!(is_direction(spot.direction));
            assert!(
                path.at(path.nearest(spot.place))
                    .place
                    .abs_diff_eq(spot.place, 0.01)
            );
        }
    }
    for spawn in &map.spawns {
        assert!(inside(spawn.position) && spawn.yaw.is_finite() && spawn.line.is_some());
    }
    for face in brushes().flat_map(|b| b.faces()) {
        assert!(face.corners().len() >= 3 && face.corners().iter().all(|c| inside(*c)));
        assert!((face.plane.normal.length() - 1.0).abs() < 1e-3);
        assert!(face.plane.distance.is_finite());
        assert!(face.paint.texture < map.textures.len());
        assert!(face.paint.u.is_finite() && face.paint.v.is_finite());
    }
}
