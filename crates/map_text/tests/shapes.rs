// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Round shapes and hulls, from their text to their faces.

use glam::{Vec2, Vec3};
use map_api::*;

fn parse(lines: &str) -> Result<Map, MapError> {
    map_text::parse(format!("isotope-map 1\nspawn at 0 0 0\n{lines}").as_bytes())
}

fn brushes(line: &str) -> Vec<Brush> {
    let map = parse(line).unwrap_or_else(|error| panic!("{line}: {error}"));
    map.brushes
}

fn error(line: &str) -> String {
    parse(line).expect_err(line).message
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

fn total_volume(brushes: &[Brush]) -> f32 {
    brushes.iter().map(volume).sum()
}

fn texture_at(face: &Face, at: Vec3) -> Vec2 {
    let at = at.extend(1.0);
    Vec2::new(face.paint.u.dot(at), face.paint.v.dot(at))
}

/// Whether two places on a texture that repeats look the same.
fn same_texel(a: Vec2, b: Vec2) -> bool {
    let apart = a - b;
    (apart - apart.round()).abs().max_element() < 1e-3
}

/// No picture is seen from behind, or upside down where it stands.
fn check_pictures(line: &str) {
    for face in brushes(line).iter().flat_map(Brush::faces) {
        let (right, down) = (face.paint.u.truncate(), face.paint.v.truncate());
        let front = down.cross(right).dot(face.plane.normal);
        assert!(front > 0.0, "{line}: {:?}", face.plane.normal);
    }
}

fn is_curved(face: &&Face) -> bool {
    !face.normals().is_empty()
}

/// Curved faces that share an edge, with its two ends.
fn curved_neighbours(brushes: &[Brush]) -> Vec<(&Face, &Face, [Vec3; 2])> {
    let curved: Vec<&Face> = brushes
        .iter()
        .flat_map(Brush::faces)
        .filter(is_curved)
        .collect();
    let mut found = Vec::new();
    for (i, a) in curved.iter().enumerate() {
        for b in &curved[i + 1..] {
            let shared = a.corners().iter().filter(|c| b.corners().contains(c));
            if let [c, d] = shared.copied().collect::<Vec<_>>()[..] {
                found.push((*a, *b, [c, d]));
            }
        }
    }
    found
}

const ARCH: &str = "arch min -2 -3 0 max 2 3 1 texture a thickness 0.5";

#[test]
fn arches_have_no_gaps_and_no_overlaps() {
    for (range, is_ring) in [("from 0 to 360", true), ("from -30 to 60", false)] {
        for sides in [4, 24, 30] {
            let pieces = brushes(&format!("{ARCH} {range} sides {sides}"));
            assert_eq!(pieces.len(), sides);
            // Neighbours touch with a whole face, whose corners are the same bits.
            for k in 0..if is_ring { sides } else { sides - 1 } {
                let next = &pieces[(k + 1) % sides];
                let corners = |face: &Face| {
                    let mut corners: Vec<_> = face
                        .corners()
                        .iter()
                        .map(|c| c.to_array().map(f32::to_bits))
                        .collect();
                    corners.sort();
                    corners
                };
                let touching = pieces[k].faces().iter().filter(|a| {
                    let mut others = next.faces().iter();
                    others.any(|b| corners(a) == corners(b))
                });
                assert_eq!(touching.count(), 1, "{range} {sides} {k}");
            }
            if is_ring {
                // The area of a polygon on an ellipse, less the hole.
                let step = std::f32::consts::TAU / sides as f32;
                let area = |a: f32, b: f32| a * b * step.sin() / 2.0 * sides as f32;
                let expected = area(2.0, 3.0) - area(1.5, 2.5);
                let is = total_volume(&pieces);
                assert!((is - expected).abs() < 1e-3, "{sides}: {is}");
            }
        }
    }
    let ring = brushes(&format!("{ARCH} from 0 to 360 sides 24"));
    let holding = |p: Vec3| ring.iter().filter(|b| b.contains(p)).count();
    for k in 0..500 {
        let (sin, cos) = (k as f32 * 0.777 + 0.1).sin_cos();
        let at = |a: f32, b: f32| holding(Vec3::new(a * cos, b * sin, 0.5));
        assert_eq!((at(1.7, 2.7), at(1.45, 2.45), at(2.01, 3.01)), (1, 0, 0));
    }
}

#[test]
fn an_arch_goes_where_it_says() {
    // 90 degrees is up for a vault, and 0 is +Y or +X.
    let quarter = "texture a thickness 0.5 from 0 to 90 sides 8";
    for (along, min, max) in [
        ("x", [-1.0, 0.0, 2.0], [1.0, 2.0, 4.0]),
        ("y", [0.0, -1.0, 2.0], [2.0, 1.0, 4.0]),
    ] {
        let line = match along {
            "x" => format!("arch min -1 -2 0 max 1 2 4 along x {quarter}"),
            _ => format!("arch min -2 -1 0 max 2 1 4 along y {quarter}"),
        };
        let pieces = brushes(&line);
        let bounds = pieces.iter().map(Brush::bounds);
        let all = bounds.fold((Vec3::MAX, Vec3::MIN), |a, b| (a.0.min(b.0), a.1.max(b.1)));
        assert!(all.0.abs_diff_eq(min.into(), 1e-5), "{along}: {all:?}");
        assert!(all.1.abs_diff_eq(max.into(), 1e-5), "{along}: {all:?}");
    }
}

#[test]
fn textures_go_on_around_a_curve() {
    let cylinder = "cylinder min -2 -1 0 max 2 1 3 texture a";
    let mut lines = vec![
        format!("{cylinder} sides 16 tile 1.7"),
        format!("{cylinder} sides 9 wrap 3 smooth"),
        format!("{cylinder} sides 16 along x turn 20 pitch 10"),
        format!("{cylinder} sides 16 along y"),
    ];
    for along in ["x", "y", "z"] {
        lines.push(format!(
            "{ARCH} along {along} from 0 to 360 sides 16 thickness 0.3"
        ));
        lines.push(format!(
            "{ARCH} along {along} from 10 to 80 sides 7 thickness 0.3 roll 30"
        ));
    }
    for line in lines {
        check_pictures(&line);
        let brushes = brushes(&line);
        let neighbours = curved_neighbours(&brushes);
        assert!(neighbours.len() >= 9, "{line}");
        for (a, b, edge) in neighbours {
            for at in edge {
                let (a, b) = (texture_at(a, at), texture_at(b, at));
                assert!(same_texel(a, b), "{line}: {a} {b}");
            }
        }
    }
    // By the length of the way, and as often as `wrap` says.
    let around = |line: &str| -> f32 {
        let brush = &brushes(line)[0];
        let sides = brush.faces().iter().filter(is_curved);
        let widths = sides.map(|f| {
            let u = f.corners().iter().map(|c| texture_at(f, *c).x);
            u.clone().fold(f32::MIN, f32::max) - u.fold(f32::MAX, f32::min)
        });
        widths.sum()
    };
    let round = "cylinder min -1 -1 0 max 1 1 1 texture a sides 24";
    assert!((around(&format!("{round} tile 1")) - 6.0).abs() < 1e-3);
    assert!((around(&format!("{round} wrap 5")) - 5.0).abs() < 1e-3);
    // Not one whole copy fits, so it keeps its size.
    assert!((around(&format!("{round} tile 10")) - 0.6265).abs() < 1e-3);
}

#[test]
fn a_texture_on_a_cone_or_sphere_agrees_halfway_up() {
    for (line, faces) in [
        (
            "cylinder min 0 0 0 max 4 4 2 texture a sides 16 top 0.5",
            16,
        ),
        (
            "cylinder min 0 0 0 max 4 4 2 texture a sides 16 top 0 along y",
            16,
        ),
        ("sphere min 0 0 0 max 4 4 2 texture a sides 16", 16 * 8),
    ] {
        check_pictures(line);
        let brushes = brushes(line);
        let curved = brushes.iter().flat_map(Brush::faces).filter(is_curved);
        assert_eq!(curved.count(), faces);
        let mut upright = 0;
        for (a, b, [c, d]) in curved_neighbours(&brushes) {
            let height = |at| [a, b].map(|face| texture_at(face, at));
            let [at_c, at_d] = [height(c), height(d)];
            if (at_c[0].y - at_d[0].y).abs() < 1e-3 {
                // Between two rings, how high it is on the texture is the same.
                assert!((at_c[0].y - at_c[1].y).abs() < 1e-3, "{line}: {at_c:?}");
                continue;
            }
            upright += 1;
            let [a, b] = height((c + d) / 2.0);
            assert!(same_texel(a, b), "{line}: {a} {b}");
        }
        assert_eq!(upright, faces, "{line}");
    }
}

#[test]
fn cylinders_lie_and_get_narrower() {
    let bounds = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(5.0, 8.0, 5.0));
    for (along, axis) in [("x", Vec3::X), ("y", Vec3::Y), ("z", Vec3::Z)] {
        let line = |rest: &str| {
            brushes(&format!(
                "cylinder min 1 2 3 max 5 8 5 texture a sides 16 along {along} {rest}"
            ))
        };
        let [full, half, cone] = ["", "top 0.5", "top 0"].map(|rest| volume(&line(rest)[0]));
        assert!((half / full - 7.0 / 12.0).abs() < 1e-3, "{along}");
        assert!((cone / full - 1.0 / 3.0).abs() < 1e-3, "{along}");
        let cone = &line("top 0")[0];
        assert_eq!(cone.faces().len(), 17);
        let (min, max) = cone.bounds();
        assert!(min.abs_diff_eq(bounds.0, 1e-5) && max.abs_diff_eq(bounds.1, 1e-5));
        let tip = (bounds.0 + bounds.1) / 2.0;
        let tip = tip + axis * (max - tip);
        let all = cone.faces().iter().flat_map(|f| f.corners());
        assert_eq!(all.filter(|c| c.abs_diff_eq(tip, 1e-4)).count(), 16);
    }
}

#[test]
fn spheres_fill_their_box() {
    for sides in 3..=30 {
        let slabs = brushes(&format!(
            "sphere min 90 -3 100 max 91 3 102 texture a sides {sides}"
        ));
        assert_eq!(slabs.len(), 2 * usize::div_ceil(sides, 4));
        let low = slabs
            .iter()
            .map(|b| b.bounds().0)
            .fold(Vec3::MAX, Vec3::min);
        let high = slabs
            .iter()
            .map(|b| b.bounds().1)
            .fold(Vec3::MIN, Vec3::max);
        assert!(low.abs_diff_eq(Vec3::new(90.0, -3.0, 100.0), 1e-4), "{low}");
        assert!(
            high.abs_diff_eq(Vec3::new(91.0, 3.0, 102.0), 1e-4),
            "{high}"
        );
        for two in slabs.windows(2) {
            assert_eq!(two[0].bounds().1.z, two[1].bounds().0.z);
        }
    }
    let ball = brushes("sphere min -1 -1 -1 max 1 1 1 texture a sides 30");
    let share = total_volume(&ball) / (4.0 / 3.0 * std::f32::consts::PI);
    assert!((0.97..1.0).contains(&share), "{share}");
}

#[test]
fn curves_know_where_they_face() {
    let sphere = brushes("sphere min 2 2 2 max 4 4 4 texture a sides 12");
    let middle = Vec3::splat(3.0);
    for face in sphere.iter().flat_map(Brush::faces).filter(is_curved) {
        for (corner, normal) in face.corners().iter().zip(face.normals()) {
            assert!(normal.abs_diff_eq(corner - middle, 1e-3), "{normal}");
        }
    }
    // Neighbours agree at each edge, except around the tip of a cone.
    for line in [
        "cylinder min 0 0 0 max 4 2 1 texture a sides 16 top 0.3 turn 30 roll 40",
        &format!("{ARCH} from 0 to 360 sides 16 thickness 0.3 along y pitch 20"),
        "sphere min 0 0 0 max 4 2 1 texture a sides 16",
    ] {
        let brushes = brushes(line);
        let neighbours = curved_neighbours(&brushes);
        assert!(neighbours.len() >= 16);
        for (a, b, edge) in neighbours {
            for at in edge {
                let [a, b] = [a, b].map(|face| {
                    let corner = face.corners().iter().position(|c| *c == at);
                    face.normals()[corner.unwrap()]
                });
                assert!(a.abs_diff_eq(b, 1e-4), "{line}: {a} {b}");
            }
        }
    }
    // The inside of an arch faces its middle.
    let arch = brushes(&format!("{ARCH} from 0 to 360 sides 16"));
    let inner = arch[0].faces().iter().filter(is_curved);
    assert_eq!(inner.filter(|f| f.normals()[0].x < 0.0).count(), 1);

    let curved = |line: &str| {
        let brushes = brushes(line);
        brushes
            .iter()
            .flat_map(Brush::faces)
            .filter(is_curved)
            .count()
    };
    let cylinder = "cylinder min 0 0 0 max 1 1 1 texture a sides";
    assert_eq!(curved(&format!("{cylinder} 8")), 8);
    assert_eq!(curved(&format!("{cylinder} 7")), 0);
    assert_eq!(curved(&format!("{cylinder} 7 smooth")), 7);
    assert_eq!(curved(&format!("{cylinder} 8 sharp")), 0);
    assert_eq!(curved(&format!("{cylinder} 8 top 0")), 8);
    // It is how far each side turns that counts.
    assert_eq!(curved(&format!("{ARCH} from 0 to 90 sides 3")), 6);
    assert_eq!(curved(&format!("{ARCH} from 0 to 360 sides 4")), 0);
}

#[test]
fn a_smooth_wedge_rounds_an_edge() {
    for (slope, thin, thick) in [
        ("rises +x", Vec3::NEG_X, Vec3::Z),
        ("drops -y", Vec3::Y, Vec3::NEG_Z),
    ] {
        let line = format!("wedge min 0 0 0 max 1 1 1 texture a {slope}");
        assert!(!brushes(&line)[0].faces().iter().any(|f| is_curved(&f)));
        let wedge = &brushes(&format!("{line} smooth"))[0];
        let mut curved = wedge.faces().iter().filter(is_curved);
        let face = curved.next().unwrap();
        assert!(curved.next().is_none());
        for (corner, normal) in face.corners().iter().zip(face.normals()) {
            let is_thin = (corner - 0.5).dot(thin) > 0.0;
            assert_eq!(*normal, if is_thin { thin } else { thick }, "{slope}");
        }
    }
}

fn hull(points: &[[f32; 3]]) -> String {
    let points = points.iter().map(|[x, y, z]| format!(" at {x} {y} {z}"));
    format!("hull texture a{}", points.collect::<String>())
}

#[test]
fn a_hull_goes_around_its_points() {
    let cube: Vec<[f32; 3]> = (0..8)
        .map(|i| [i & 1, i >> 1 & 1, i >> 2 & 1].map(|n| n as f32))
        .collect();
    // On an edge, on a face, inside, and one again.
    let mut points = cube.clone();
    points.extend([
        [0.5, 0.0, 0.0],
        [0.5, 0.5, 1.0],
        [0.4, 0.5, 0.6],
        [1.0, 1.0, 1.0],
    ]);
    let whole = &brushes(&hull(&points))[0];
    assert_eq!(whole.bounds(), (Vec3::ZERO, Vec3::ONE));
    let mut corners: Vec<usize> = whole.faces().iter().map(|f| f.corners().len()).collect();
    assert_eq!(corners, [4; 6]);

    // Without one corner, a triangle cuts it off.
    let cut = &brushes(&hull(&cube[..7]))[0];
    corners = cut.faces().iter().map(|f| f.corners().len()).collect();
    corners.sort();
    assert_eq!(corners, [3, 3, 3, 3, 4, 4, 4]);
    assert!((volume(cut) - 5.0 / 6.0).abs() < 1e-5);
    for face in cut.faces() {
        let c = face.corners();
        assert!((c[1] - c[0]).cross(c[2] - c[1]).dot(face.plane.normal) > 0.0);
    }

    // Painted like a box, so that it goes on where another shape ends.
    let tile = " tile 3 tile-v 0.7 shift 0.1 0.2";
    let boxed = &brushes(&format!("box min 0 0 0 max 1 1 1 texture a{tile}"))[0];
    let same = &brushes(&(hull(&cube) + tile))[0];
    for face in same.faces() {
        let normal = face.plane.normal;
        let mut others = boxed.faces().iter();
        let other = others
            .find(|f| f.plane.normal.abs_diff_eq(normal, 1e-6))
            .unwrap();
        for c in face.corners() {
            assert!((texture_at(face, *c) - texture_at(other, *c)).length() < 1e-5);
        }
    }
}

/// Points on slopes are rounded, and so not exactly in one plane.
#[test]
fn hulls_of_rounded_points_are_closed() {
    let mut random = 7u64;
    let mut number = || {
        random = random
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (random >> 40) as f32 / (1u64 << 24) as f32
    };
    for round in 0..300 {
        // A box that leans, far from the middle of the map.
        let at = Vec3::new(number(), number(), number()) * 400.0;
        let mut way = || (Vec3::new(number(), number(), number()) - 0.5) * 4.0;
        let (a, b, c) = (way(), way(), way());
        if a.cross(b).dot(c).abs() < 0.5 {
            continue;
        }
        let corner = |i: usize| {
            let on = |bit: usize, way: Vec3| way * (i >> bit & 1) as f32;
            (at + on(0, a) + on(1, b) + on(2, c)).to_array()
        };
        let points: Vec<_> = (0..8).map(corner).collect();
        let brush = &brushes(&hull(&points))[0];
        assert_eq!(brush.faces().len(), 6, "{round}");
    }
    for count in [4, 9, 16] {
        for _ in 0..100 {
            let points: Vec<_> = (0..count).map(|_| [number(), number(), number()]).collect();
            let brush = &brushes(&hull(&points))[0];
            for point in points {
                let sides = brush.faces().iter().map(|f| f.plane);
                let mut heights = sides.map(|p| p.normal.dot(point.into()) - p.distance);
                assert!(heights.all(|height| height < 1e-3));
            }
        }
    }
}

#[test]
fn mistakes_in_round_shapes_and_hulls() {
    let flat = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 1.0],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 1.0],
    ];
    let line = [0.0, 1.0, 2.0, 3.0].map(|x| [x, x, x]);
    let sphere: Vec<_> = (0..32)
        .map(|i| {
            let z = i as f32 / 16.0 - 0.97;
            let (sin, cos) = (i as f32 * 2.4).sin_cos();
            [cos * (1.0 - z * z).sqrt(), sin * (1.0 - z * z).sqrt(), z]
        })
        .collect();
    let many = hull(&[[0.0; 3]; 33]);
    let place = "min 0 0 0 max 2 2 2 texture a";
    let arch = |rest: &str| format!("arch {place} {rest}");
    for (line, message) in [
        (hull(&flat), "a hull must not be flat"),
        (hull(&line), "a hull must not be flat"),
        (hull(&flat[..3]), "a hull needs 4 or more different points"),
        (
            hull(&[[1.0; 3]; 9]),
            "a hull needs 4 or more different points",
        ),
        (hull(&sphere), "too many faces"),
        (many, "a hull has up to 32 points"),
        (
            "hull at 0 0 NaN".into(),
            "at must be from -1000 to 1000, not NaN",
        ),
        (hull(&line) + " turn 3", "this shape has no \"turn\""),
        (
            format!("sphere {place} sides 31"),
            "sides must be from 3 to 30, not 31",
        ),
        (
            format!("sphere {place} top 0.5"),
            "this shape has no \"top\"",
        ),
        (
            format!("cylinder {place} top 1.1"),
            "top must be from 0 to 1, not 1.1",
        ),
        (
            format!("cylinder {place} along +x"),
            "along must be x, y or z, not \"+x\"",
        ),
        (
            format!("cylinder {place} wrap 0"),
            "wrap must be from 1 to 1000, not 0",
        ),
        (arch("to 90 thickness 1"), "from is missing"),
        (arch("from 0 thickness 1"), "to is missing"),
        (arch("from 0 to 90"), "thickness is missing"),
        (
            arch("from 0 to 90 thickness 1"),
            "thickness must be less than half of the box",
        ),
        (
            arch("from 90 to 90 thickness 0.5"),
            "to must be 1 to 360 degrees more than from",
        ),
        (
            arch("from -90 to 300 thickness 0.5"),
            "to must be 1 to 360 degrees more than from",
        ),
    ] {
        assert_eq!(error(&line), message);
    }
    let fix = parse("arch size 1").unwrap_err().fix.unwrap();
    assert!(
        fix.starts_with("an arch has min, max, texture, along, from"),
        "{fix}"
    );
    assert!(fix.ends_with("roll, entity, shadow and unseen"), "{fix}");
}

#[test]
fn every_part_of_a_round_shape_counts() {
    let sphere = "sphere min 0 0 0 max 1 1 1 texture a sides 4";
    let count = brushes(sphere).len();
    let spheres = |n: usize| format!("{sphere}\n").repeat(n);
    let full = spheres(MAX_BRUSHES / count);
    assert_eq!(brushes(&full).len(), MAX_BRUSHES);
    assert_eq!(error(&(full + sphere)), "too many shapes");
    // They all move with an entity.
    let map = parse(&format!("entity door name a\n{sphere} entity a")).unwrap();
    assert_eq!((map.brushes.len(), map.movers[0].brushes.len()), (0, count));
}

/// Wild numbers give a shape or an error, and never a panic.
#[test]
fn extreme_shapes_never_panic() {
    let numbers = [
        "-1000", "-0.001", "0", "1e-30", "0.0011", "0.3", "999.99", "1000",
    ];
    let mut random = 3u64;
    let mut any = |of: usize| {
        random = random
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (random >> 33) as usize % of
    };
    let mut made = 0;
    for _ in 0..20_000 {
        let mut number = || numbers[any(numbers.len())];
        let mut line = String::new();
        for _ in 0..2 {
            line += &format!(" {} {} {}", number(), number(), number());
        }
        let words: Vec<_> = line.split_whitespace().collect();
        let place = format!("min {} max {}", words[..3].join(" "), words[3..].join(" "));
        let sides = 3 + any(28);
        let along = ["x", "y", "z"][any(3)];
        let line = match any(4) {
            0 => format!("sphere {place} sides {sides} pitch 33"),
            1 => format!("cylinder {place} sides {sides} along {along} top 0.001 smooth"),
            2 => format!("arch {place} from 0 to 200 thickness 0.001 sides {sides} along {along}"),
            _ => {
                let points = (0..4 + any(8)).map(|_| {
                    let mut number = || numbers[any(numbers.len())];
                    format!(" at {} {} {}", number(), number(), number())
                });
                format!("hull{}", points.collect::<String>())
            }
        };
        let map = parse(&format!("{line} texture a"));
        made += usize::from(map.is_ok());
        for face in map.iter().flat_map(|m| &m.brushes).flat_map(Brush::faces) {
            assert!(
                face.plane.normal.is_finite() && face.plane.distance.is_finite(),
                "{line}"
            );
            assert!(
                face.paint.u.is_finite() && face.paint.v.is_finite(),
                "{line}"
            );
            assert!(face.normals().iter().all(|n| n.is_finite()), "{line}");
        }
    }
    assert!(made > 200, "{made}");
}

/// The texture of the face that looks most in this direction.
fn texture_towards(line: &str, way: [f32; 3]) -> String {
    let map = parse(line).unwrap();
    let along = |face: &&Face| face.plane.normal.dot(way.into());
    let faces = map.brushes[0].faces().iter();
    let face = faces.max_by(|a, b| along(a).total_cmp(&along(b))).unwrap();
    map.textures[face.paint.texture].clone()
}

#[test]
fn sides_can_have_textures_of_their_own() {
    let line = "box min -1 -1 -1 max 1 1 1 on +z grass texture a on -x min on -x b turn 90 fit";
    let up = [0.0, 0.0, 1.0];
    assert_eq!(texture_towards(line, up), "grass");
    // It turns with the shape.
    assert_eq!(texture_towards(line, [0.0, -1.0, 0.0]), "b");
    for way in [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
        assert_eq!(texture_towards(line, way), "a");
    }
    // Everything but the texture stays the same.
    let faces = |line: &str| parse(line).unwrap().brushes[0].faces().to_vec();
    let plain = line.replace("on +z grass", "").replace("on -x b", "");
    for (a, b) in faces(line).iter().zip(faces(&plain)) {
        assert_eq!((a.paint.u, a.paint.v), (b.paint.u, b.paint.v));
        assert_eq!((a.corners(), &a.side), (b.corners(), &b.side));
    }
    let wedge = "wedge min 0 0 0 max 1 1 1 texture a on slope grass";
    for (way, slope) in [
        ("rises +x", [-1.0, 0.0, 1.0]),
        ("drops -y", [0.0, 1.0, -1.0]),
    ] {
        assert_eq!(texture_towards(&format!("{wedge} {way}"), slope), "grass");
    }
    for (line, message) in [
        (
            "box min 0 0 0 max 1 1 1 texture a on slope b",
            "has no side slope",
        ),
        (
            "wedge min 0 0 0 max 1 1 1 texture a rises +x on +z b",
            "has no side +z",
        ),
        (
            "wedge min 0 0 0 max 1 1 1 texture a drops +x on -x b",
            "has no side -x",
        ),
        ("box min 0 0 0 max 1 1 1 texture a on top b", "not \"top\""),
        ("box min 0 0 0 max 1 1 1 texture a on +x", "is missing"),
        (
            "box min 0 0 0 max 1 1 1 texture a on +x b/c",
            "the name of a texture",
        ),
        ("box min 0 0 0 max 1 1 1 on +x b", "texture is missing"),
        (
            "sphere min 0 0 0 max 1 1 1 texture a on +x b",
            "has no \"on\"",
        ),
        (
            "cylinder min 0 0 0 max 1 1 1 texture a tile-on +x 1",
            "has no \"tile-on\"",
        ),
        (
            "wedge min 0 0 0 max 1 1 1 texture a rises +x tile-on -x 2",
            "has no side -x",
        ),
        (
            "box min 0 0 0 max 1 1 1 texture a shift-on 1,0,0 2 3",
            "the side after shift-on must be +x, -x, +y, -y, +z, -z or slope, not \"1,0,0\"",
        ),
        (
            "box min 0 0 0 max 1 1 1 texture a tile-on +x 0",
            "the size after tile-on must be from 0.01 to 1000, not 0",
        ),
        (
            "box min 0 0 0 max 1 1 1 texture a shift-on +x 1",
            "the shift after shift-on is missing",
        ),
        (
            "box min 0 0 0 max 1 1 1 texture a shift-on +x 1 NaN",
            "the shift after shift-on must be from -1000 to 1000, not NaN",
        ),
    ] {
        let error = parse(line).unwrap_err();
        assert!(error.message.contains(message), "{error}");
        assert!(error.line.is_some());
    }
}

#[test]
fn the_main_texture_covers_the_most() {
    let main = |line: &str| {
        let map = parse(line).unwrap();
        map.textures[map.brushes[0].main_texture()].clone()
    };
    let pane = "box min 0 0 0 max 0.1 2 2 texture frame on +x glass on -x glass";
    assert_eq!(main(pane), "glass");
    assert_eq!(
        main("box min 0 0 0 max 1 1 1 texture crate on +x label"),
        "crate"
    );
}

#[test]
fn a_texture_can_lie_differently_on_a_single_side() {
    // Upright walls along X, so that U is how far right a point is.
    let paints = |line: &str| -> Vec<(String, Paint)> {
        let map = parse(line).unwrap();
        let faces = map.brushes[0].faces().iter();
        faces
            .map(|f| (f.side.clone().unwrap().into_owned(), f.paint))
            .collect()
    };
    for shape in [
        "box min 1 1 1 max 3 4 5 texture a turn 30",
        "wedge min 1 1 1 max 3 4 5 texture a drops +x",
        "hull at 1 1 1 at 3 1 1 at 1 4 1 at 1 1 5 at 3 1 5 at 1 4 5 texture a",
    ] {
        for lay in ["", "fit", "tile 3 tile-v 0.5 shift 0.1 0.2"] {
            let old = paints(&format!("{shape} {lay}"));
            let same = paints(&format!("{shape} tile 0.5 shift 0.25 -1"));
            let moved = paints(&format!("{shape} {lay} shift 0.25 -1"));
            let sized = paints(&format!("{shape} tile 0.5"));
            for line in [
                format!("{shape} tile-on -y 0.5 shift-on -y 0.25 -1 {lay}"),
                format!("{shape} {lay} shift-on -y 0.25 -1 tile-on -y 9 tile-on -y 0.5"),
            ] {
                for (i, new) in paints(&line).iter().enumerate() {
                    let expected = if new.0 == "-y" { &same } else { &old };
                    assert_eq!(*new, expected[i], "{line}");
                }
            }
            let i = old.iter().position(|(side, _)| side == "-y").unwrap();
            let only = |own: &str| paints(&format!("{shape} {lay} {own}"))[i].clone();
            assert_eq!(only("shift-on -y 0.25 -1"), moved[i]);
            if !lay.contains("shift") {
                assert_eq!(only("tile-on -y 0.5"), sized[i]);
            }
        }
    }
}

/// A block with a slanted corner at +X and +Z.
const BLOCK: &str = "hull at 0 0 0 at 2 0 0 at 2 0 1 at 1 0 2 at 0 0 2 \
                     at 0 2 0 at 2 2 0 at 2 2 1 at 1 2 2 at 0 2 2 texture a";

#[test]
fn sides_of_a_hull_have_names_too() {
    let slant = [1.0, 0.0, 1.0];
    for word in ["0.7,0,0.7", "1000,0,1000", "1,0.01,+1.02", "1e-9,-0,1e-9"] {
        let line = format!("{BLOCK} on {word} b on -x c");
        assert_eq!(texture_towards(&line, slant), "b");
        assert_eq!(texture_towards(&line, [-1.0, 0.0, 0.0]), "c");
        assert_eq!(texture_towards(&line, [1.0, 0.0, 0.0]), "a");
        let map = parse(&line).unwrap();
        // Tools find the side in the line by the word that is there.
        let sides: Vec<_> = map.brushes[0].faces().iter().map(|f| &f.side).collect();
        assert!(sides.contains(&&Some(word.into())), "{sides:?}");
    }
    for (rest, message, fix) in [
        (
            "on slope b",
            "the side after on must be +x, -x, +y, -y, +z, -z or a direction such as 0.7,0,0.7, \
             not \"slope\"",
            None,
        ),
        (
            "on 0.7,0,0.65 b",
            "this shape has no side 0.7,0,0.65",
            Some("name one of its sides: "),
        ),
        (
            "tile-on 1,0,0 2 on +x b",
            "1,0,0 and +x are the same side",
            Some("write the same word for a side each time"),
        ),
        (
            "tile-on 0,0,0 1",
            "the side after tile-on must not be 0,0,0",
            None,
        ),
        (
            "shift-on NaN,0,1 1 1",
            "the side after shift-on must be from -1000 to 1000, not NaN",
            None,
        ),
        (
            "on 1e9,0,1 b",
            "the side after on must be from -1000 to 1000, not 1e9",
            None,
        ),
        (
            "on 1,,1 b",
            "the side after on must have three numbers, such as 0.7,0,0.7, not \"1,,1\"",
            None,
        ),
        (
            "on 1,2 b",
            "the side after on must have three numbers, such as 0.7,0,0.7, not \"1,2\"",
            None,
        ),
        (
            "on 1,2,3,4 b",
            "the side after on must have three numbers, such as 0.7,0,0.7, not \"1,2,3,4\"",
            None,
        ),
    ] {
        let error = parse(&format!("{BLOCK} {rest}")).unwrap_err();
        assert_eq!(error.message, message);
        let found = error.fix.unwrap_or_default();
        assert!(found.starts_with(fix.unwrap_or_default()), "{found}");
        assert_eq!(found.is_empty(), fix.is_none());
    }
    let fix = parse(&format!("{BLOCK} on 0,1,1 b")).unwrap_err().fix;
    let fix = fix.unwrap();
    for side in ["+x", "-x", "+y", "-y", "+z", "-z", "0.707,0,0.707"] {
        assert!(fix.contains(side), "{fix}");
    }
    let many: String = (1..40).map(|i| format!(" on 1,0,{i} b")).collect();
    assert_eq!(
        error(&(BLOCK.to_string() + &many)),
        "a shape has up to 32 sides"
    );
}

/// What `Face::side` says can be written into the line to mean that face alone.
#[test]
fn every_side_of_a_hull_can_be_found_again() {
    let ring = |count: usize, tip: f32| -> Vec<[f32; 3]> {
        let ring = (0..count).map(|i| {
            let angle = i as f32 / count as f32 * std::f32::consts::TAU;
            [angle.cos() * 9.0, angle.sin() * 9.0, 0.0]
        });
        ring.chain([[0.1, 0.2, tip]]).collect()
    };
    // The sides of the last one look less than 0.1 degrees apart from one another.
    for points in [ring(5, 7.0), ring(31, -3.0), ring(31, 0.05)] {
        let line = hull(&points);
        let map = parse(&line).unwrap();
        for (i, face) in map.brushes[0].faces().iter().enumerate() {
            let side = face.side.as_deref().unwrap();
            let map = parse(&format!("{line} on {side} b")).unwrap();
            for (j, face) in map.brushes[0].faces().iter().enumerate() {
                assert_eq!(map.textures[face.paint.texture] == "b", i == j, "{side}");
            }
        }
    }
}
