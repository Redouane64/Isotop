// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What follows a path, from its text to its shapes.

use glam::{Vec2, Vec3};
use map_api::*;

/// Bends to both sides and a hill.
const TRACK: &str = "path rails at 0 0 0 at 20 0 0 radius 8 at 20 20 3 radius 8 at 45 20 0";
const RAIL: &str = "sweep rails min 0.7 0 max 0.8 0.15 texture metal";

fn parse(lines: &str) -> Result<Map, MapError> {
    map_text::parse(format!("isotope-map 1\nspawn at 0 0 0\n{lines}").as_bytes())
}

fn map(lines: &str) -> Map {
    parse(lines).unwrap_or_else(|error| panic!("{lines}: {error}"))
}

fn error(lines: &str) -> MapError {
    parse(lines).expect_err(lines)
}

fn volume(brush: &Brush) -> f32 {
    let inside = brush.faces()[0].corners()[0];
    let face = |face: &Face| {
        let corners = face.corners();
        let triangles = corners.windows(2).skip(1);
        triangles
            .map(|two| (two[0] - corners[0]).cross(two[1] - corners[0]))
            .map(|area| area.dot(corners[0] - inside) / 6.0)
            .sum::<f32>()
    };
    brush.faces().iter().map(face).sum()
}

fn texture_at(face: &Face, at: Vec3) -> Vec2 {
    let at = at.extend(1.0);
    Vec2::new(face.paint.u.dot(at), face.paint.v.dot(at))
}

fn same_texel(a: Vec2, b: Vec2) -> bool {
    let apart = a - b;
    (apart - apart.round()).abs().max_element() < 2e-3
}

/// The corners of a face, whichever is the first, as bits.
fn bits(face: &Face) -> Vec<[u32; 3]> {
    let corners = face.corners().iter();
    let mut corners: Vec<_> = corners.map(|c| c.to_array().map(f32::to_bits)).collect();
    corners.sort();
    corners
}

/// How many whole faces two shapes share.
fn shared(a: &Brush, b: &Brush) -> usize {
    let same = |face: &&Face| b.faces().iter().any(|other| bits(other) == bits(face));
    a.faces().iter().filter(same).count()
}

/// All corners of a side with this name are one surface: its edges belong to two of its
/// faces, or are at a border of the whole sweep.
fn check_surface(brushes: &[Brush], side: &str) {
    let faces = brushes.iter().flat_map(Brush::faces);
    let faces: Vec<&Face> = faces.filter(|f| f.side.as_deref() == Some(side)).collect();
    let edges = |face: &Face| {
        let next = face.corners().iter().cycle().skip(1);
        let edges = face.corners().iter().copied().zip(next.copied());
        edges.collect::<Vec<_>>()
    };
    let mut joined = 0;
    for (i, a) in faces.iter().enumerate() {
        for b in &faces[i + 1..] {
            for (from, to) in edges(a) {
                if !edges(b).contains(&(to, from)) {
                    continue;
                }
                joined += 1;
                for corner in [from, to] {
                    assert!(
                        same_texel(texture_at(a, corner), texture_at(b, corner)),
                        "{side} at {corner}: {} {}",
                        texture_at(a, corner),
                        texture_at(b, corner)
                    );
                    let normal = |face: &Face| {
                        let at = face.corners().iter().position(|c| *c == corner).unwrap();
                        face.normals()[at]
                    };
                    assert!(normal(a).abs_diff_eq(normal(b), 1e-4), "{side} at {corner}");
                }
            }
        }
    }
    // One long strip.
    assert!(
        joined >= faces.len() - 1,
        "{side}: {joined} of {}",
        faces.len()
    );
}

#[test]
fn a_track_takes_four_lines_and_follows_its_path() {
    let track = |path: &str| {
        format!(
            "sweep rails min -0.8 0 max -0.7 0.15 texture metal\n{RAIL}\n\
             repeat rails every 0.6 min -0.1 -1.1 -0.1 max 0.1 1.1 0 texture planks\n{path}"
        )
    };
    for path in [TRACK, &TRACK.replace("20 20 3", "24 26 5")] {
        let map = map(&track(path));
        let path = &map.paths[0].path;
        let of = |line| map.brushes.iter().filter(move |b| b.line == Some(line));
        for (line, y) in [(3, -0.75), (4, 0.75)] {
            assert!(of(line).count() > 20);
            for step in 0..=1000 {
                let spot = path.at(path.length() * (f64::from(step) + 0.5) / 1001.0);
                let left = Vec3::new(-spot.direction.y, spot.direction.x, 0.0).normalize();
                let at = spot.place + left * y;
                let is_in = |up: f32| of(line).filter(|b| b.contains(at + Vec3::Z * up)).count();
                assert!(is_in(0.075) == 1 || is_in(0.0751) == 1, "{line} {step}");
                assert_eq!((is_in(-0.03), is_in(0.18)), (0, 0), "{line} {step}");
            }
        }
        let expected = (path.length() / 0.6).round() as usize + 1;
        assert_eq!(of(5).count(), expected);
        let middle = |b: &Brush| (b.bounds().0 + b.bounds().1) / 2.0;
        let places: Vec<Vec3> = of(5).map(middle).collect();
        for (i, place) in places.iter().enumerate() {
            let distance = path.length() * i as f64 / (expected - 1) as f64;
            let spot = path.at(distance);
            assert!(place.distance(spot.place) < 0.06, "{place} {}", spot.place);
            // Its long side goes across the path, and its flat side along it.
            let sleeper = of(5).nth(i).unwrap();
            let faces = |name: &str| {
                let mut faces = sleeper.faces().iter();
                let face = faces.find(|f| f.side.as_deref() == Some(name));
                face.unwrap().plane.normal
            };
            assert!(faces("+x").dot(spot.direction) > 0.9999);
            assert!(faces("+y").z.abs() < 1e-6);
        }
    }
}

#[test]
fn a_piece_for_each_straight_part_and_as_many_as_said_for_a_bend() {
    let path = "path a at 0 0 0 at 10 0 0 radius 4 at 10 20 0";
    let count = |rest: &str| {
        map(&format!(
            "{path}\nsweep a min -1 0 max 1 1 texture x {rest}"
        ))
        .brushes
        .len()
    };
    assert_eq!((count("sides 1"), count("sides 7")), (3, 9));
    // 2 cm from the path, at a radius of 4.
    assert_eq!(count(""), 10);
    assert_eq!(count("to 3"), 1);
    assert_eq!(count("from 1 to 6.002 sides 4"), 1);
    assert_eq!(count("from 1 to 7 sides 4"), 2);

    let hill = "path a at 0 0 0 at 10 0 0 radius 4 at 20 0 5";
    let hill = map(&format!(
        "{hill}\nsweep a min -1 0 max 1 1 texture x sides 10"
    ));
    // It turns by 26.6 degrees, and stays level sideways.
    assert_eq!(hill.brushes.len(), 5);
    let climbing = "path a at 0 0 0 at 10 0 0 radius 4 at 10 9 5";
    let climbing = map(&format!(
        "{climbing}\nsweep a min -1 0 max 1 1 texture x sides 4"
    ));
    assert_eq!(climbing.brushes.len(), 2 + 2 * 4);
}

#[test]
fn a_closed_path_has_no_seam() {
    let path = "path a closed at 0 0 0 at 20 0 0 at 20 15 2 at 0 15 0";
    let map = map(&format!(
        "{path}\nsweep a min -1 -0.2 max 1.5 0.3 texture x tile 1.7\n\
         repeat a every 3.1 min -0.1 -1 0 max 0.1 1 0.1 texture y"
    ));
    let (road, posts): (Vec<Brush>, Vec<Brush>) =
        map.brushes.into_iter().partition(|b| b.line == Some(4));
    assert_eq!(shared(&road[0], road.last().unwrap()), 1);
    for side in ["+y", "-y", "+z", "-z"] {
        check_surface(&road, side);
    }
    let path = &map.paths[0].path;
    assert_eq!(posts.len(), (path.length() / 3.1).round() as usize);
    let middle = |b: &Brush| (b.bounds().0 + b.bounds().1) / 2.0;
    let gap = middle(&posts[0]).distance(middle(posts.last().unwrap()));
    // The first point is in the bend before the path begins.
    let other = middle(&posts[0]).distance(middle(&posts[1]));
    assert!((gap - other).abs() < 0.2, "{gap} {other}");
}

struct Random(u32);

impl Random {
    fn next(&mut self, max: f32) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / (1 << 24) as f32 * max
    }
}

/// Neighbours share a whole face, which is the only way to have neither a gap nor an
/// overlap between them, and each is a closed shape behind all of its faces.
#[test]
fn random_paths_have_no_gaps_and_no_overlaps() {
    let mut random = Random(7);
    let (mut made, mut refused) = (0, 0);
    while made < 400 {
        let mut path = String::from("path a");
        if random.next(1.0) < 0.3 {
            path += " closed";
        }
        for _ in 0..3 + random.next(4.0) as usize {
            let [x, y, z] = [60.0, 60.0, 12.0].map(|size| random.next(size));
            path += &format!(" at {x} {y} {z}");
        }
        let [low, high] = [-1.0, 1.0].map(|sign| sign * (0.1 + random.next(1.5)));
        let mut line = format!("sweep a min {low} 0 max {high} 0.4 texture x");
        if random.next(1.0) < 0.5 {
            line += &format!(" sides {}", 1 + random.next(40.0) as usize);
        }
        if random.next(1.0) < 0.3 {
            line += &format!(" from {} to {}", random.next(10.0), 12.0 + random.next(9.0));
        }
        let new = match parse(&format!("{line}\n{path}")) {
            Ok(new) => new,
            Err(error) => {
                // The path itself, or a bend that has no room.
                let is_ok = error.line == Some(4)
                    || ["too tight", "too sharply", "steeper", "ends after"]
                        .iter()
                        .any(|why| error.message.contains(why));
                assert!(is_ok, "{error}\n{line}\n{path}");
                refused += 1;
                continue;
            }
        };
        made += 1;
        let brushes = &new.brushes;
        for two in brushes.windows(2) {
            assert_eq!(shared(&two[0], &two[1]), 1, "{line}\n{path}");
        }
        let flat = |p: Vec3| p.truncate();
        for (i, a) in brushes.iter().enumerate() {
            assert!(volume(a) > 0.0);
            let corners = || a.faces().iter().flat_map(Face::corners);
            for face in a.faces() {
                let most = corners().map(|c| face.plane.normal.dot(*c) - face.plane.distance);
                assert!(most.fold(f32::MIN, f32::max) < 1e-3, "{line}\n{path}");
            }
            // The next ones begin behind the face that they share.
            for b in &brushes[i + 1..brushes.len().min(i + 3)] {
                let middle = |b: &Brush| {
                    let corners = || b.faces().iter().flat_map(Face::corners);
                    corners().copied().map(flat).sum::<Vec2>() / corners().count() as f32
                };
                assert!(!a.contains(middle(b).extend((b.bounds().0.z + b.bounds().1.z) / 2.0)));
            }
        }
        if !line.contains("sides") {
            for side in ["+y", "-y", "+z", "-z"] {
                check_surface(brushes, side);
            }
        }
    }
    assert!(refused < made, "{refused} were refused");
}

#[test]
fn a_road_meets_the_kerb_beside_it_also_where_that_ends() {
    let road = "sweep rails min -2 -0.2 max 2 0 texture road";
    let kerb = "sweep rails min 2 -0.2 max 2.2 0.1 texture kerb from 13.3 to 31";
    let map = map(&format!("{road}\n{kerb}\n{TRACK}"));
    let (road, kerb): (Vec<Brush>, Vec<Brush>) =
        map.brushes.into_iter().partition(|b| b.line == Some(3));
    let side = |brushes: &[Brush], name: &str| {
        let faces = brushes.iter().flat_map(Brush::faces);
        let faces = faces.filter(|f| f.side.as_deref() == Some(name));
        faces.cloned().collect::<Vec<Face>>()
    };
    let walls = side(&road, "+y");
    for face in side(&kerb, "-y") {
        let is_beside = |wall: &Face| {
            let is_on = |c: &Vec3| {
                let height = wall.plane.normal.dot(*c) - wall.plane.distance;
                let corners = || wall.corners().iter().map(|c| c.truncate());
                let low = corners().fold(Vec2::MAX, Vec2::min) - 1e-4;
                let high = corners().fold(Vec2::MIN, Vec2::max) + 1e-4;
                let c = c.truncate();
                height.abs() < 1e-4 && c.cmpge(low).all() && c.cmple(high).all()
            };
            face.corners().iter().all(is_on)
        };
        assert!(walls.iter().any(is_beside), "{:?}", face.corners());
    }
}

#[test]
fn pictures_stand_upright_and_none_is_seen_from_behind() {
    for rest in ["", "fit", "tile 0.7 tile-v 0.3 shift 0.2 0.6"] {
        for face in map(&format!("{TRACK}\n{RAIL} {rest}"))
            .brushes
            .iter()
            .flat_map(Brush::faces)
            // Nobody sees where the two halves of a piece meet.
            .filter(|face| face.side.is_some())
        {
            let (right, down) = (face.paint.u.truncate(), face.paint.v.truncate());
            assert!(down.cross(right).dot(face.plane.normal) > 0.0);
            if face.plane.normal.z.abs() < 0.1 {
                assert!(down.z < 0.0);
            }
            if rest == "fit" {
                for corner in face.corners() {
                    let at = texture_at(face, *corner);
                    assert!((at - at.round()).abs().max_element() < 1e-3, "{at}");
                }
            }
        }
    }
}

#[test]
fn single_sides_and_entities_work_as_for_a_box() {
    let map = map(&format!(
        "{TRACK}\n{RAIL} on +y left on +z above entity tram\n\
         repeat rails every 9 min -1 -1 0 max 1 1 1 texture x on -z below entity tram\n\
         repeat-model rails every 9 model lamp entity tram\nentity train name tram"
    ));
    assert!(map.brushes.is_empty());
    let mover = &map.movers[0];
    assert!(map.models.iter().all(|model| model.mover == Some(0)));
    let name = |face: &Face| map.textures[face.paint.texture].as_str();
    for face in mover.brushes.iter().flat_map(Brush::faces) {
        let expected = match face.side.as_deref() {
            Some("+y") if name(face) != "x" => "left",
            Some("+z") if name(face) != "x" => "above",
            Some("-z") if name(face) != "metal" => "below",
            _ => continue,
        };
        assert_eq!(name(face), expected);
    }
    let sides = |wanted: &str| {
        let faces = mover.brushes.iter().flat_map(Brush::faces);
        faces.filter(|face| name(face) == wanted).count()
    };
    assert!(sides("left") > 20 && sides("above") > 20 && sides("below") > 3);
}

#[test]
fn a_model_is_turned_to_the_path_and_then_as_it_says() {
    let path = "path a at 0 0 0 at 0 10 0";
    let up = "path a at 0 0 0 at 10 0 10";
    let models = |path: &str, rest: &str| {
        map(&format!(
            "{path}\nrepeat-model a every 5 model b/lamp {rest}"
        ))
        .models
    };
    let three = models(path, "at 1 2 3 turn 90 scale 2 solid none");
    assert_eq!(three.len(), 3);
    for (i, model) in three.iter().enumerate() {
        let expected = Vec3::new(-2.0, 1.0 + 5.0 * i as f32, 3.0);
        assert!(model.position.abs_diff_eq(expected, 1e-5));
        assert!((model.rotation * Vec3::X).abs_diff_eq(Vec3::NEG_X, 1e-6));
        assert_eq!((model.scale, model.solid), (2.0, Solid::None));
        assert_eq!((model.name.as_str(), model.line), ("b/lamp", Some(4)));
    }
    let climbing = &models(up, "")[0];
    let way = Vec3::new(1.0, 0.0, 1.0).normalize();
    assert!((climbing.rotation * Vec3::X).abs_diff_eq(way, 1e-6));
    assert!((climbing.rotation * Vec3::Y).abs_diff_eq(Vec3::Y, 1e-6));
}

#[test]
fn mistakes_say_what_to_write() {
    let path = "path a at 0 0 0 at 10 0 0 radius 2 at 10 10 0";
    let sweep = |rest: &str| format!("{path}\nsweep a min -1 0 max 1 1 texture x {rest}");
    let boxes = |rest: &str| format!("{path}\nrepeat a min 0 0 0 max 1 1 1 texture x {rest}");
    for (lines, message, fix) in [
        (
            format!("{path}\nsweep b"),
            "there is no path \"b\"",
            "the map has a",
        ),
        (
            sweep("from 5 to 5"),
            "to must be at least 0.02 m more than from",
            "",
        ),
        (
            sweep("to 50"),
            "to is 50 m, but the path \"a\" ends after 19.14 m",
            "leave it out",
        ),
        (
            format!("{path}\nsweep a min -1 0 max 2.5 1 texture x"),
            "the bend at point 2 of the path is too tight for something that reaches 2.5 m",
            "a radius of 2.5",
        ),
        (
            format!("{path}\nsweep a min 1 0 max -1 1 texture x"),
            "every number of min must be below the one of max",
            "",
        ),
        (
            sweep("on slope b"),
            "this shape has no side slope",
            "+y, -y, +z, -z, -x, +x",
        ),
        (
            "path a at 0 0 0 at 1 0 9\nsweep a min -1 0 max 1 1 texture x".into(),
            "0.0 m after its start, the path is steeper than 80 degrees",
            "less steep",
        ),
        (boxes(""), "every is missing", ""),
        (
            boxes("model b"),
            "this shape has no \"model\"",
            "repeat-model",
        ),
        (
            "path a at -999 0 0 at 999 0 0\nrepeat a every 0.1 min 0 0 0 max 1 1 1 texture x"
                .into(),
            "this line needs 19981 shapes, but a map can have 8192, and other lines have 0",
            "with from and to",
        ),
        (
            "path a at -999 0 0 at 999 0 0\nrepeat-model a every 0.9 model b\n\
             repeat-model a every 100 model b"
                .into(),
            "this line needs 2221 models, but a map can have 2048, and other lines have 0",
            "",
        ),
    ] {
        let error = error(&lines);
        assert_eq!(error.line, Some(4), "{error}");
        assert!(error.message.starts_with(message), "{}", error.message);
        let given = error.fix.unwrap_or_default();
        assert!(given.contains(fix), "{given}");
    }
}

/// The radius that a message asks for is enough.
#[test]
fn the_radius_of_the_message_fits() {
    let mut random = Random(3);
    for _ in 0..300 {
        let [x, y, z] = [30.0, 30.0, 10.0].map(|size| random.next(2.0 * size) - size);
        let (reach, radius) = (0.5 + random.next(5.0), 0.05 + random.next(3.0));
        let lines = |radius: f32| {
            format!(
                "path a at -90 0 0 at 0 0 0 radius {radius} at {} {} {z}\n\
                 sweep a min -{reach} 0 max {reach} 1 texture x",
                x * 9.0,
                y * 9.0
            )
        };
        let Err(error) = parse(&lines(radius)) else {
            continue;
        };
        if !error.message.contains("too tight") {
            continue;
        }
        let fix = error.fix.unwrap();
        let words: Vec<&str> = fix.split(' ').collect();
        let larger: f32 = words[4].parse().unwrap();
        assert!(larger > radius);
        if let Err(error) = parse(&lines(larger)) {
            // It may have no room, or be too steep.
            assert!(
                !error.message.contains("too tight"),
                "{}\n{error}",
                lines(larger)
            );
        }
    }
}

#[test]
fn hostile_numbers_give_a_mistake_or_shapes() {
    let numbers = ["-1000", "-3", "-0.001", "0", "0.0005", "0.7", "1000"];
    let paths = [
        "path a at 0 0 0 at 0.01 0 0",
        "path a at 0 0 0 at 1 0 0 radius 0.01 at 1 1 0 radius 0.01 at 1.01 0 0",
        "path a at -1000 0 0 at 1000 0 0 at 1000 1000 1000 at -1000 -1000 -1000",
        "path a closed at 0 0 0 at 5 0 0.001 at 5 0.01 9",
        // It stands on its head at the top.
        "path a at 0 0 0 at 20 0 0 radius 5 at 20 0 20 radius 5 at 0 0 20",
        "path a at 0 0 0 at 5 0 0 at 9 0.0005 0 radius 0.01 at 14 0 0",
    ];
    let mut made = 0;
    for path in paths {
        for low in numbers {
            for high in numbers {
                for rest in ["", "sides 1", "sides 128", "to 0.02", "from 0.013 to 3"] {
                    let line =
                        format!("sweep a min {low} {low} max {high} {high} texture x {rest}");
                    made += usize::from(parse(&format!("{path}\n{line}")).is_ok());
                    let line = format!(
                        "repeat a min {low} {low} {low} max {high} {high} {high} texture x every 50"
                    );
                    made += usize::from(parse(&format!("{path}\n{line}")).is_ok());
                }
            }
        }
    }
    assert!(made > 300, "{made}");
}
