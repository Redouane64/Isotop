// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Looks at the light on the surfaces of small maps, as a renderer shows it.

use assets::{Asset, Transparency};
use glam::{BVec3, Vec2, Vec3};
use map_api::{Face, Map, ModelShape};
use map_build::{Level, PAGE_SIZE, Quality, Settings, Surface, build};
use render_api::MAX_LIGHT;
use std::fmt::Write;
use std::sync::Arc;
use std::time::Instant;

const FULL: Settings = Settings {
    quality: Quality::Full,
    threads: 2,
};
const PREVIEW: Settings = Settings {
    quality: Quality::Preview,
    ..FULL
};

const ROOM: &str = "ambient 32 32 32
    light at 0 0 3 radius 10
    box min -4 -4 -1 max 4 4 0 texture floor
    box min -0.5 -0.5 1 max 0.5 0.5 1.2 texture shelf";

fn parse(text: &str) -> Map {
    let text = format!("isotope-map 1\nspawn at 0 0 0\n{text}");
    map_text::parse(text.as_bytes()).unwrap()
}

fn lit(text: &str) -> Level {
    build(&parse(text), &[], FULL).unwrap()
}

/// A number from 0 to 1.
fn next(random: &mut u64) -> f32 {
    *random = random
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    (*random >> 40) as f32 / (1u64 << 24) as f32
}

/// The light at a place on a surface that faces a direction, as linear light.
/// `None` if there is no such surface.
fn light_at(level: &Level, place: Vec3, normal: Vec3) -> Option<Vec3> {
    for part in &level.parts {
        for triangle in part.indices.as_chunks::<3>().0 {
            let corners = triangle.map(|i| part.vertices[i as usize]);
            let [a, b, c] = corners.map(|v| Vec3::from(v.position));
            let area = (b - a).cross(c - a);
            if area.normalize().dot(normal) < 0.999 || area.normalize().dot(place - a).abs() > 1e-3
            {
                continue;
            }
            let shares = [(b, c), (c, a), (a, b)].map(|(from, to)| {
                (to - from).cross(place - from).dot(area) / area.length_squared()
            });
            if shares.iter().any(|share| *share < -1e-5) {
                continue;
            }
            let uv = shares.iter().zip(corners);
            let uv: Vec2 = uv.map(|(share, v)| Vec2::from(v.light_uv) * *share).sum();
            let light = blended(&level.pages[part.page], uv * PAGE_SIZE as f32 - 0.5);
            return Some(light * light);
        }
    }
    None
}

/// Between the four nearest pixels.
fn blended(page: &[u8], at: Vec2) -> Vec3 {
    let (left, top) = (at.x as usize, at.y as usize);
    let part = at.fract();
    let pixel = |x: usize, y: usize| {
        let last = PAGE_SIZE as usize - 1;
        let start = (y.min(last) * PAGE_SIZE as usize + x.min(last)) * 4;
        let rgb = Vec3::from([0, 1, 2].map(|i| f32::from(page[start + i])));
        rgb / 255.0 * MAX_LIGHT
    };
    let row = |y| pixel(left, y).lerp(pixel(left + 1, y), part.x);
    row(top).lerp(row(top + 1), part.y)
}

/// How bright the floor at height 0 is.
fn floor(level: &Level, x: f32, y: f32) -> f32 {
    let light = light_at(level, Vec3::new(x, y, 0.0), Vec3::Z);
    light.expect("there is a floor").x
}

#[test]
fn light_fades_with_distance_and_casts_shadows() {
    let level = lit(ROOM);
    let ambient = (32.0f32 / 255.0).powi(2);
    let shaded = floor(&level, 0.0, 0.0);
    assert!((ambient - 0.001..0.03).contains(&shaded), "{shaded}");
    assert!(floor(&level, 1.5, 0.0) > 0.2);
    assert!(floor(&level, 1.5, 0.0) > floor(&level, 3.5, 0.0) * 1.3);
    assert!((floor(&level, 1.5, 0.0) - floor(&level, 0.0, -1.5)).abs() < 0.01);
}

#[test]
fn larger_lamps_have_softer_shadows() {
    // How far it is from dark to bright at the edge of a wall's shadow.
    let edge = |size: f32| {
        let level = lit(&format!(
            "light at -2 0 3 radius 10 size {size}
             box min -6 -4 -1 max 6 4 0 texture floor
             box min 0 -4 0 max 0.2 4 1.5 texture wall"
        ));
        let bright = floor(&level, 4.0, 0.0);
        let between = |x: &f32| (0.1..0.9).contains(&(floor(&level, *x, 0.0) / bright));
        let places = (100..350).map(|i| i as f32 * 0.01);
        places.filter(between).count() as f32 * 0.01
    };
    let widths = [0.0, 0.2, 0.6].map(edge);
    assert!(widths[0] < 0.3, "{widths:?}");
    assert!(widths[1] > widths[0] * 1.3, "{widths:?}");
    assert!(widths[2] > widths[1] * 1.8, "{widths:?}");
}

#[test]
fn light_bounces_and_takes_colors_along() {
    // The screen keeps the light away from the floor behind it. What arrives there
    // comes from the walls.
    let map = "light at -3 0 2.5 radius 12 brightness 4
        box min -4 -4 -0.2 max 4 4 0 texture floor
        box min -4 -4 4 max 4 4 4.2 texture floor
        box min -4.2 -4 0 max -4 4 4 texture floor
        box min 4 -4 0 max 4.2 4 4 texture red
        box min -4 -4.2 0 max 4 -4 4 texture floor
        box min -4 4 0 max 4 4.2 4 texture floor
        box min 1 -2 0 max 1.1 2 3 texture floor";
    let red = Surface {
        color: Vec3::new(0.6, 0.02, 0.02),
        ..Surface::default()
    };
    let level = build(&parse(map), &[Surface::default(), red], FULL).unwrap();
    let behind = light_at(&level, Vec3::new(1.4, 0.0, 0.0), Vec3::Z).unwrap();
    assert!(behind.y > 0.005, "{behind}");
    assert!(behind.x > behind.y * 1.3, "{behind}");
    assert!((behind.y - behind.z).abs() < 0.002, "{behind}");
}

#[test]
fn a_spotlight_only_shines_in_its_cone() {
    let level = lit("light at 0 0 3 radius 10 toward 0 0 0 cone 60 size 0
        box min -4 -4 -1 max 4 4 0 texture floor");
    // The edge is at 3 m * tan(30°).
    assert!(floor(&level, 0.0, 0.0) > 0.2 && floor(&level, 0.9, 0.0) > 0.2);
    assert!((0.01..0.2).contains(&floor(&level, 0.0, 1.45)));
    assert_eq!(floor(&level, 1.9, 0.0), 0.0);
}

/// A hall with a hole of 2 by 2 metres in its ceiling.
const SKYLIGHT: &str = "
    box min -4 -4 -0.2 max 4 4 0 texture floor
    box min -4.2 -4 0 max -4 4 4 texture floor
    box min 4 -4 0 max 4.2 4 4 texture floor
    box min -4 -4.2 0 max 4 -4 4 texture floor
    box min -4 4 0 max 4 4.2 4 texture floor
    box min -4 -4 4 max -1 4 4.2 texture floor
    box min 1 -4 4 max 4 4 4.2 texture floor
    box min -1 -4 4 max 1 -1 4.2 texture floor
    box min -1 1 4 max 1 4 4.2 texture floor";

#[test]
fn sun_and_sky_come_in_through_a_hole() {
    let sun = lit(&format!("sun direction 1 0 -2 brightness 2{SKYLIGHT}"));
    // The hole is 4 m up, so its light lands 2 m further along X.
    let straight = 2.0 * 2.0 / 5.0f32.sqrt();
    let middle = floor(&sun, 2.0, 0.0);
    assert!(
        (straight * 0.97..straight * 1.2).contains(&middle),
        "{middle}"
    );
    assert!(floor(&sun, 0.0, 0.0) < 0.2);

    let sky = lit(&format!("sky color 0 0 255{SKYLIGHT}"));
    let blue = |x, y| light_at(&sky, Vec3::new(x, y, 0.0), Vec3::Z).unwrap();
    let (below, aside) = (blue(0.0, 0.0), blue(3.5, 3.5));
    // The hole covers a share of about A / (π d²) of what the floor sees.
    assert!((0.06..0.12).contains(&below.z), "{below}");
    assert!(below.z > aside.z * 2.0 && aside.z > 0.002, "{aside}");
    assert_eq!(below.x, 0.0);

    // From below, no light comes into an open map.
    let level = lit("sky\nbox min -4 -4 -1 max 4 4 0 texture floor");
    assert!((floor(&level, 0.0, 0.0) - 1.0).abs() < 0.02);
    let below = light_at(&level, Vec3::new(0.0, 0.0, -1.0), Vec3::NEG_Z);
    assert_eq!(below.unwrap(), Vec3::ZERO);
}

/// A small one is a lamp, and the rays for bounced light find a large one.
#[test]
fn shining_surfaces_light_up_others() {
    let light_after = |buried: usize, size: f32, height: f32| {
        let buried = "box min -3 -3 -0.5 max -2 -2 -0.2 texture lamp\n".repeat(buried);
        let map = format!(
            "box min -9 -9 -1 max 9 9 0 texture floor
             {buried}box min -{size} -{size} {height} max {size} {size} 9 texture lamp"
        );
        let lamp = Surface {
            color: Vec3::splat(0.2),
            light: 10.0,
            ..Surface::default()
        };
        let level = build(&parse(&map), &[Surface::default(), lamp], FULL).unwrap();
        floor(&level, 0.0, 0.0)
    };
    let light = |size, height| light_after(0, size, height);
    // From below, one square metre at 3 metres is nearly a point.
    let small = light(0.5, 3.0);
    let expected = 2.0 / (std::f32::consts::PI * 9.0);
    assert!((small / expected - 1.0).abs() < 0.1, "{small} {expected}");
    // Lamps inside something else take no part, however many there are.
    let small_again = light_after(200, 0.5, 3.0);
    assert!(
        (small_again / small - 1.0).abs() < 0.01,
        "{small_again} {small}"
    );
    // 6 by 6 metres, 2 metres up, cover 73.5% of what the floor sees.
    let large = light(3.0, 2.0);
    assert!((large / 1.47 - 1.0).abs() < 0.1, "{large}");
}

#[test]
fn only_the_side_with_the_lamp_shines() {
    let lamp = Surface {
        light: 10.0,
        ..Surface::default()
    };
    let level = |side: &str| {
        let map = format!(
            "box min -9 -9 -1 max 9 9 0 texture floor
             box min -0.5 -0.5 2 max 0.5 0.5 3 texture floor on {side} lamp"
        );
        build(&parse(&map), &[Surface::default(), lamp], FULL).unwrap()
    };
    let below = level("-z");
    assert!(floor(&below, 0.0, 0.0) > 0.1);
    assert_eq!(floor(&level("+z"), 0.0, 0.0), 0.0);
    // Of all triangles, only those that look down have the texture.
    let shining: Vec<_> = below.parts.iter().filter(|p| p.texture == 1).collect();
    let [part] = shining[..] else {
        panic!("{} parts", shining.len());
    };
    assert!(part.vertices.iter().all(|v| v.position[2] == 2.0));
}

/// A frame around a pane is no wall for the light.
#[test]
fn light_goes_through_a_pane_with_other_edges() {
    let glass = Surface {
        color: Vec3::new(0.5, 0.1, 0.1),
        transparency: Transparency::Blended,
        ..Surface::default()
    };
    let light = |edges: &str| {
        let room = ROOM.replace("ambient 32 32 32", "") + edges;
        let level = build(&parse(&room), &[Surface::default(), glass], FULL).unwrap();
        light_at(&level, Vec3::ZERO, Vec3::Z).unwrap()
    };
    let framed = light(" on +x floor on -x floor on +y floor on -y floor");
    assert!(framed.x > 0.1);
    assert!(framed.distance(light("")) < 0.01);
}

#[test]
fn glass_colors_the_light_and_a_fence_weakens_it() {
    let through = |shelf| {
        let room = ROOM.replace("ambient 32 32 32", "");
        let level = build(&parse(&room), &[Surface::default(), shelf], FULL).unwrap();
        light_at(&level, Vec3::ZERO, Vec3::Z).unwrap()
    };
    let color = Vec3::new(0.5, 0.1, 0.1);
    let look = |transparency, alpha| Surface {
        color,
        alpha,
        transparency,
        light: 0.0,
    };
    let clear = through(look(Transparency::Blended, 0.0));
    assert!(clear.x > 0.2);
    let is_near = |a: Vec3, b: Vec3| assert!(a.distance(b) < 0.02, "{a} {b}");
    is_near(through(look(Transparency::Blended, 1.0)), clear * color);
    let half = through(look(Transparency::Blended, 0.5));
    is_near(half, clear * (color + 1.0) / 2.0);
    is_near(through(look(Transparency::CutOut, 0.25)), clear * 0.75);
    assert!(through(look(Transparency::None, 0.0)).x < 0.03);
}

/// Two rooms that share one floor and one ceiling. Only the left one has a light.
fn two_rooms(between: &str) -> String {
    format!(
        "light at -2 1 2.5 radius 20 brightness 100
         light at -0.6 -2 0.2 radius 20 brightness 100
         box min -5 -4 -0.2 max 5 4 0 texture a
         box min -5 -4 3 max 5 4 3.2 texture a
         box min -5.1 -4 0 max -5 4 3 texture a
         box min 5 -4 0 max 5.1 4 3 texture a
         box min -5 -4.1 0 max 5 -4 3 texture a
         box min -5 4 0 max 5 4.1 3 texture a
         {between}"
    )
}

#[test]
fn no_light_leaks_through_walls() {
    let mut blocks = String::new();
    for i in 0..8 {
        for z in 0..3 {
            let (from, to) = (i - 4, i - 3);
            let top = z + 1;
            writeln!(blocks, "box min 0 {from} {z} max 0.5 {to} {top} texture a").unwrap();
        }
    }
    let mut bricks = String::new();
    for i in 0..32 {
        for z in 0..12 {
            let (y, z) = (i as f32 * 0.25 - 4.0, z as f32 * 0.25);
            let (end, top) = (y + 0.25, z + 0.25);
            writeln!(
                bricks,
                "box min 0.03 {y} {z} max 0.08 {end} {top} texture a"
            )
            .unwrap();
        }
    }
    let mut crates = String::new();
    for i in 0..400 {
        let (x, y) = ((i % 10) as f32 * 0.4 + 0.5, (i / 10) as f32 * 0.19 - 3.9);
        let (end, side, turn) = (x + 0.05, y + 0.04, i * 37 % 90);
        let shape = format!("box min {x} {y} 0 max {end} {side} 0.1 texture a turn {turn}");
        writeln!(crates, "{shape}").unwrap();
    }
    crates += "box min 0.03 -4 0 max 0.1 4 3 texture a";
    // The points are 2 metres apart then.
    let in_large_map = "box min 0.4 -4 0 max 2 4 3 texture a
        box min -900 -900 -9 max 900 900 -8 texture a";
    for (name, wall) in [
        ("thin", "box min 0 -4 0 max 0.01 4 3 texture a"),
        ("usual", "box min 0 -4 0 max 0.2 4 3 texture a"),
        ("thick", "box min 0 -4 0 max 0.7 4 3 texture a"),
        ("thicker", "box min 0.06 -4 0 max 1.6 4 3 texture a"),
        ("turned", "box min 0 -6 -1 max 0.1 6 4 texture a turn 17"),
        ("blocks", &blocks),
        ("bricks", &bricks),
        ("behind many small shapes", &crates),
        ("in a large map", in_large_map),
        (
            // Thick pillars that touch only where their corners meet.
            "corners",
            "box min -0.43 -3.43 0 max 2.43 -0.57 3 texture a turn 45\n\
             box min -0.43 0.57 0 max 2.43 3.43 3 texture a turn 45",
        ),
        (
            "with a crate",
            "box min 0 -4 0 max 0.2 4 3 texture a\n\
             box min -1 -1 0 max 0 0 1 texture a\nbox min 0.2 1 0 max 1.2 2 1 texture a",
        ),
    ] {
        let map = parse(&two_rooms(wall));
        for settings in [FULL, PREVIEW] {
            let level = build(&map, &[], settings).unwrap();
            assert!(floor(&level, -2.0, -1.0) > 1.0);
            let mut random = 1;
            let mut count = 0;
            for _ in 0..4000 {
                let [x, y] = [(); 2].map(|()| next(&mut random));
                let (x, y) = (x * 10.0 - 5.0, y * 8.0 - 4.0);
                let z = next(&mut random) * 3.0;
                for (place, normal) in [
                    (Vec3::new(x, y, 0.0), Vec3::Z),
                    (Vec3::new(x, y, 3.0), Vec3::NEG_Z),
                    (Vec3::new(x, 4.0, z), Vec3::NEG_Y),
                    (Vec3::new(x, -4.0, z), Vec3::Y),
                    (Vec3::new(5.0, y, z), Vec3::NEG_X),
                ] {
                    let inside = place + normal * 0.005;
                    let is_dark = match name {
                        // The wall turns around its middle, 0.05 0.
                        "turned" => {
                            let angle = 17.0f32.to_radians();
                            let across = Vec3::new(angle.cos(), angle.sin(), 0.0);
                            across.dot(place - Vec3::X * 0.05) > 0.05
                        }
                        "in a large map" => x > 2.0,
                        "corners" => x > 1.05,
                        _ => x > 0.1,
                    };
                    let is_free = !map.brushes.iter().any(|b| b.contains(inside));
                    if is_dark
                        && is_free
                        && let Some(light) = light_at(&level, place, normal)
                    {
                        count += 1;
                        let seen = light.max_element();
                        assert_eq!(seen, 0.0, "{name}: {place} {normal}");
                    }
                }
            }
            assert!(count > 1000, "{name}: {count}");
        }
    }
}

/// A wall that ends in the middle of a floor cuts it. No line may show there.
#[test]
fn light_has_no_seams_where_faces_are_cut() {
    let level = lit("light at 1 1 2 radius 12 brightness 2 size 0.3
        box min -6 -6 -0.2 max 0.3 6 0 texture a
        box min 0.3 -6 -0.3 max 6 6 0 texture a
        box min -6 -0.1 0 max -1 0.1 1 texture a
        box min 2 -1.1 0 max 2.3 -0.8 1 texture a turn 30");
    for (x, along_y) in [(0.3, true), (-1.0, true), (0.1, false), (-0.1, false)] {
        for i in 0..100 {
            // Away from the wall and the pillar.
            let other = i as f32 * 0.02 + if along_y { 0.4 } else { -0.7 };
            let at = |side: f32| match along_y {
                true => floor(&level, x + side, other),
                false => floor(&level, other, x + side),
            };
            let (left, right) = (at(-0.004), at(0.004));
            let steps = (left.sqrt() - right.sqrt()).abs() * 255.0 / MAX_LIGHT;
            assert!(steps < 2.0, "{x} {other}: {left} {right}");
        }
    }
}

/// Counted in the steps that a lightmap has.
fn step_between(level: &Level, places: [(Vec3, Vec3); 2]) -> f32 {
    let [a, b] = places.map(|(place, normal)| {
        let light = light_at(level, place, normal).unwrap_or_else(|| panic!("{place} {normal}"));
        light.map(f32::sqrt)
    });
    (a - b).abs().max_element() * 255.0 / MAX_LIGHT
}

/// What leans over one part of a wall keeps light away from the points above it,
/// which count for the parts below as well.
#[test]
fn walls_of_several_shapes_in_one_plane_have_no_seams() {
    let map = "light at 3 0.4 1.5 radius 12 brightness 3 size 0.3
        sky color 120 140 200
        box min -5 -4 -0.2 max 6 4 0 texture a
        box min -0.4 -3 0 max 0 -1 1.13 texture a
        box min -0.4 -1 0 max 0 3 0.87 texture a
        box min -0.4 -1 0.87 max 0 3 1.13 texture a
        box min -0.4 -1 1.13 max 0.5 3 1.3 texture a
        box min 0 -0.9 0 max 0.4 -0.3 0.6 texture a turn 11";
    // The points are 2 metres apart then.
    let large = format!("{map}\nbox min -300 -300 -9 max 300 300 -8 texture a");
    for (map, settings) in [(map, FULL), (map, PREVIEW), (&large, PREVIEW)] {
        let level = build(&parse(map), &[], settings).unwrap();
        for i in 0..100 {
            let along = i as f32 * 0.01;
            for (place, across) in [
                (Vec3::new(0.0, along * 2.9, 0.87), Vec3::Z),
                (Vec3::new(0.0, -1.0, along * 1.1), Vec3::Y),
            ] {
                let sides = [-0.002, 0.002].map(|side| (place + across * side, Vec3::X));
                let step = step_between(&level, sides);
                assert!(step < 2.0, "{place}: {step}");
            }
        }
    }
}

#[test]
fn light_runs_smoothly_around_curves() {
    let steps = |shape: &str| {
        let map = parse(&format!(
            "light at 4 1 1.5 radius 20 brightness 2 size 0.2
             sky color 120 140 200
             box min -5 -5 -0.2 max 5 5 0 texture a
             {shape}"
        ));
        let level = build(&map, &[], FULL).unwrap();
        // From one side to the next, over the edges that stand.
        let mut steps = Vec::new();
        let all = || map.brushes.iter().flat_map(|b| b.faces());
        // Without the faces that two pieces share, which are dark.
        let is_open = |face: &&Face| {
            let is_back = |other: &Face| {
                let has = |corner| other.corners().contains(corner);
                other.plane.normal.dot(face.plane.normal) < 0.0 && face.corners().iter().all(has)
            };
            !all().any(is_back)
        };
        for face in all().filter(is_open) {
            let corners = face.corners().iter().copied();
            let next = corners.clone().cycle().skip(1);
            for (a, b) in corners.zip(next).filter(|(a, b)| a.z < b.z) {
                let others = all().filter(is_open);
                let mut others = others.filter(|f| {
                    let turn = f.plane.normal.dot(face.plane.normal);
                    let has = |p: Vec3| f.corners().iter().any(|c| c.distance(p) < 1e-4);
                    (0.8..0.9999).contains(&turn) && has(a) && has(b)
                });
                let Some(other) = others.next() else {
                    continue;
                };
                for part in [0.1, 0.35, 0.5, 0.77] {
                    let place = a.lerp(b, part);
                    let sides = [face, other].map(|f| (place, f.plane.normal));
                    steps.push(step_between(&level, sides));
                }
            }
        }
        assert!(steps.len() > 16, "{}", steps.len());
        steps.into_iter().fold(0.0, f32::max)
    };
    let pillar = "cylinder min -1 -1 0 max 1 1 2 texture a sides 16";
    for round in [
        pillar,
        "arch min -1 -1 0 max 1 1 2 texture a from -90 to 90 thickness 0.3 sides 8",
        "sphere min -1 -1 0.3 max 1 1 2.3 texture a sides 16",
        // Also where it climbs in the bend, so that its pieces are halves.
        "path a at -1.5 -1 0.3 at 1 -1 0.3 at 1 2 1.2\n\
         sweep a min -0.2 0 max 0.2 1 texture a",
    ] {
        let step = steps(round);
        assert!(step < 2.0, "{round}: {step}");
    }
    assert!(steps(&format!("{pillar} sharp")) > 10.0);
}

/// Also in the middle of a side, light arrives as on the curve.
#[test]
fn curves_get_the_light_of_where_they_seem_to_face() {
    let level = lit("sun direction -1 0 0 color 255 255 255 brightness 1
        cylinder min -1 -1 0 max 1 1 1 texture a sides 8");
    // The side from 0 to 45 degrees.
    let at = |degrees: f32| Vec2::from_angle(degrees.to_radians());
    let normal = at(22.5).extend(0.0);
    let (from, to) = (at(0.0).extend(0.5), at(45.0).extend(0.5));
    for part in [0.25, 0.5, 0.75] {
        let light = light_at(&level, from.lerp(to, part), normal).unwrap().x;
        let expected = at(45.0 * part).x;
        assert!(
            (light - expected).abs() < 0.03,
            "{part}: {light} {expected}"
        );
    }
}

#[test]
fn threads_change_nothing_and_progress_does_not_either() {
    let map = parse(&two_rooms("box min 0 -2 0 max 0.2 4 3 texture a turn 9"));
    let file = |threads| {
        let settings = Settings { threads, ..PREVIEW };
        build(&map, &[], settings).unwrap().encode()
    };
    let one = file(1);
    assert!([2, 3, 16].into_iter().all(|threads| file(threads) == one));
}

/// GitHub runs this on different systems and processors. If you have changed the
/// light on purpose, raise the version in `RECIPE`, and write the new number here.
#[test]
fn light_is_the_same_on_every_computer() {
    let map = "sky color 90 120 200\nsun direction 2 3 -4 color 255 230 200 brightness 2
        light at -2 -2 2 radius 9 color 255 90 20 toward 0 0 0 cone 70
        light at 2 -2.5 1 radius 7 color 20 200 90 size 0.4
        box min -4 -4 -1 max 4 4 0 texture floor
        box min -4 3.8 0 max 3 4 3 texture lamp
        box min -1 -1 0 max 0 0 1.5 texture floor turn 28
        wedge min 1 0 0 max 3 2 1 texture floor rises +x turn -13
        box min 0 1 1 max 3 1.05 3 texture glass turn 71";
    let glass = Surface {
        alpha: 0.6,
        color: Vec3::new(0.1, 0.3, 0.5),
        transparency: Transparency::Blended,
        ..Surface::default()
    };
    let lamp = Surface {
        light: 3.0,
        ..Surface::default()
    };
    let level = build(&parse(map), &[Surface::default(), lamp, glass], PREVIEW).unwrap();
    // FNV-1a, a simple checksum.
    let checksum = level
        .encode()
        .iter()
        .fold(0xcbf29ce484222325, |sum: u64, byte| {
            (sum ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
        });
    assert_eq!(checksum, 0x84f2ea4aec6975d3, "{checksum:#x}");
}

/// The slowest case for a refusal: every line passes through all shapes.
#[test]
fn maps_that_would_take_forever_are_refused_quickly() {
    let mut map = parse(ROOM);
    let copies = |brush: usize| vec![map.brushes[brush].clone(); map_api::MAX_BRUSHES];
    let crowds = [copies(0), copies(1)];
    map.lights = vec![map.lights[0]; map_api::MAX_LIGHTS];
    for crowd in crowds {
        map.brushes = crowd;
        let start = Instant::now();
        assert!(build(&map, &[], PREVIEW).is_err());
        assert!(build(&map, &[], FULL).is_err());
        let seconds = start.elapsed().as_secs_f32() / 2.0;
        // Two in a release build, even on a slow computer.
        assert!(seconds < 10.0, "{seconds}");
    }
}

#[test]
fn buried_faces_are_left_out() {
    let map = format!("{ROOM}\nbox min -3 -3 -0.8 max -2 -2 -0.2 texture hidden");
    let map = parse(&map);
    let hidden = map.textures.iter().position(|t| t == "hidden").unwrap();
    let level = build(&map, &[], FULL).unwrap();
    assert!(level.parts.iter().all(|p| p.texture != hidden));
}

/// A closed room, whose walls stand around the floor and the ceiling.
const CLOSED: &str = "light at 0 0 2 radius 10
    box min -4 -4 -1 max 4 4 0 texture floor
    box min -4 -4 3 max 4 4 4 texture wall
    box min -5 -5 -1 max -4 5 4 texture wall
    box min 4 -5 -1 max 5 5 4 texture wall
    box min -4 -5 -1 max 4 -4 4 texture wall
    box min -4 4 -1 max 4 5 4 texture wall";

#[test]
fn surfaces_that_nobody_can_see_are_left_out_of_games() {
    let level = lit(CLOSED);
    let wall = |level: &Level, x: f32, normal| light_at(level, Vec3::new(x, 1.0, 1.0), normal);
    assert!(wall(&level, 5.0, Vec3::X).is_some(), "an editor shows it");
    let game = level.clone().without_unseen();
    assert_eq!(wall(&game, 5.0, Vec3::X), None);
    assert_eq!(
        wall(&game, 4.0, Vec3::NEG_X),
        wall(&level, 4.0, Vec3::NEG_X)
    );
    let mut corners = game.parts.iter().flat_map(|part| &part.vertices);
    let is_in_room = corners.all(|v| {
        let place = Vec3::from(v.position);
        place.truncate().abs().max_element() <= 4.0 && (0.0..=3.0).contains(&place.z)
    });
    assert!(is_in_room, "only the insides of the walls are left");
    assert!(game.parts.iter().all(|part| part.page < game.pages.len()));
}

#[test]
fn neighbors_with_one_texture_are_drawn_together() {
    let shelves = |texture: &str| -> String {
        let shelf = |x: f32| format!("\n box min {x} 0 1 max {} 1 1.2 texture {texture}", x + 0.5);
        [-3.0, -1.0, 1.0, 3.0].map(shelf).concat()
    };
    let parts = |text: String| lit(&format!("{CLOSED}{text}")).without_unseen().parts;
    assert_eq!(parts(String::new()).len(), 2);
    assert_eq!(parts(shelves("wall")).len(), 2);
    assert_eq!(parts(shelves("shelf")).len(), 3);
}

#[test]
fn a_door_keeps_its_hidden_faces_and_casts_no_shadow() {
    let shelf_is_a_door = format!("{ROOM} entity door\nentity door name door");
    let level = lit(&shelf_is_a_door);
    assert!(floor(&level, 0.0, 0.0) > 0.2, "the shelf's shadow is gone");

    let sunk = "box min -3 -3 -0.8 max -2 -2 0 texture hidden entity door";
    let level = lit(&format!("{ROOM}\nentity door name door\n{sunk}\n{sunk}"));
    let hidden: Vec<_> = level.parts.iter().filter(|p| p.mover == Some(0)).collect();
    let triangles: usize = hidden.iter().map(|p| p.indices.len() / 3).sum();
    assert_eq!(triangles, 2 * 6 * 2);
    assert!(level.parts.iter().any(|p| p.mover.is_none()));
    // Its sides are in the floor, and get the light of its top.
    let side = light_at(&level, Vec3::new(-2.0, -2.5, -0.4), Vec3::X).unwrap();
    assert!(side.x > 0.05, "{side}");
}

#[test]
fn panes_that_touch_have_no_seam() {
    let map = parse(
        "box min 0 0 0 max 1 1 1 texture wall
         box min 1 0 0 max 2 1 1 texture glass
         box min 2 0 0 max 3 1 1 texture glass
         box min 3 0 0 max 4 1 1 texture wall",
    );
    let area = |surfaces: &[Surface], texture: usize| -> f32 {
        let level = build(&map, surfaces, FULL).unwrap();
        let parts = level.parts.iter().filter(|p| p.texture == texture);
        let triangles = parts.flat_map(|p| {
            let place = |i: u32| Vec3::from(p.vertices[i as usize].position);
            let triangles = p.indices.as_chunks::<3>().0.iter();
            triangles.map(move |t| {
                let [a, b, c] = t.map(place);
                (b - a).cross(c - a).length() / 2.0
            })
        });
        triangles.sum::<f32>().round()
    };
    let glass = Surface {
        transparency: Transparency::Blended,
        ..Surface::default()
    };
    // Six sides of each, without those that touch something.
    assert_eq!([0, 1].map(|t| area(&[], t)), [10.0, 8.0]);
    let clear = [Surface::default(), glass];
    assert_eq!([0, 1].map(|t| area(&clear, t)), [12.0, 8.0]);
}

#[test]
fn light_reaches_the_bottom_of_water_and_takes_its_color() {
    let level = |water: &str| {
        let map = parse(&format!("{ROOM}{water}"));
        let mut surfaces = vec![Surface::default(); map.textures.len()];
        if let Some(index) = map.textures.iter().position(|name| name == "water") {
            surfaces[index].color = Vec3::new(0.1, 0.5, 1.0);
            surfaces[index].alpha = 0.5;
        }
        build(&map, &surfaces, PREVIEW).unwrap()
    };
    let up = Vec3::Z;
    let place = Vec3::new(1.0, 1.0, 0.0);
    let dry = level("");
    // The one inside the other one shows no surface of its own.
    let wet = level(
        "\nwater min -1.5 -1.5 0 max 1.5 1.5 0.5 texture water\
         \nwater min -1.5 -1.5 0.3 max 1.5 1.5 1 texture water",
    );
    let share = light_at(&wet, place, up).unwrap() / light_at(&dry, place, up).unwrap();
    assert!(share.x > 0.15 && share.x < share.y && share.y < share.z && share.z < 1.05);

    assert!(dry.parts.iter().all(|part| part.water.is_none()));
    let surfaces = wet.parts.iter().filter(|part| part.water.is_some());
    let surfaces: Vec<_> = surfaces.collect();
    assert!(!surfaces.is_empty());
    for part in surfaces {
        assert_eq!(part.water, Some(1));
        assert!(part.vertices.iter().all(|v| v.position[2] == 1.0));
    }
    let above = light_at(&wet, Vec3::new(1.0, 1.0, 1.0), up).unwrap();
    assert!(above.min_element() > 0.0);
}

#[test]
fn waters_that_overlap_have_one_surface() {
    let area = |waters: &[&str]| {
        let waters = waters
            .iter()
            .map(|water| format!("\nwater {water} texture w"));
        let map = parse(&(ROOM.to_owned() + &waters.collect::<String>()));
        let level = build(&map, &[], PREVIEW).unwrap();
        let parts = level.parts.iter().filter(|part| part.water.is_some());
        let triangles = parts.flat_map(|part| {
            part.indices.as_chunks::<3>().0.iter().map(|triangle| {
                let place = |i: u32| Vec3::from(part.vertices[i as usize].position);
                let [a, b, c] = triangle.map(place);
                (b - a).cross(c - a).length() / 2.0
            })
        });
        triangles.sum::<f32>()
    };
    let wide = "min -1.07 -1 0 max 1.11 1 0.5";
    for (waters, expected) in [
        (&[wide][..], 4.36),
        // Twice the same, and an L of two that share a corner.
        (&[wide, wide], 4.36),
        (
            &[
                "min -1.07 -1 0 max 1.11 0.13 0.5",
                "min -1.07 -1 0 max 0.29 1 0.5",
            ],
            3.6466,
        ),
        // A higher one that stands in it, or on it.
        (&[wide, "min 0.13 0.21 0 max 1.11 1 0.8"], 4.36),
        (&[wide, "min 0.13 0.21 0.5 max 1.11 1 0.8"], 4.36),
        // One further up has its own surface.
        (&[wide, "min 0.11 0 0.6 max 1.11 1 0.8"], 5.36),
    ] {
        let area = area(waters);
        assert!((area - expected).abs() < 1e-3, "{waters:?}: {area}");
    }
}

/// How bright it is in the air, from all sides together.
fn air(level: &Level, x: f32, y: f32, z: f32) -> f32 {
    let cube = level.air.light(Vec3::new(x, y, z));
    cube.expect("a probe is near").iter().sum::<Vec3>().x / 6.0
}

#[test]
fn the_air_is_as_bright_as_what_is_around_it() {
    for settings in [FULL, PREVIEW] {
        let level = build(&parse(ROOM), &[], settings).unwrap();
        for (x, y) in [(1.5, 0.0), (3.0, 2.0), (0.0, 0.0)] {
            let cube = level.air.light(Vec3::new(x, y, 0.1)).unwrap();
            let (above, floor) = (cube[4].x, floor(&level, x, y).sqrt());
            assert!((above - floor).abs() < 0.2, "{x} {y}: {above} {floor}");
            // Only the floor sends light up, and the shelf hides the lamp in the middle.
            assert!(cube[5].x < above || x == 0.0, "{cube:?}");
        }
        assert!(level.air.light(Vec3::splat(100.0)).is_none());
        assert!(level.air.light(Vec3::splat(f32::NAN)).is_none());
    }
}

#[test]
fn light_in_the_air_changes_smoothly_through_a_door_and_not_through_walls() {
    let door = "box min 0 -4 0 max 0.2 1 3 texture a\nbox min 0 2.5 0 max 0.2 4 3 texture a";
    let rooms = |wall| two_rooms(wall).replace("brightness 100", "brightness 0.5");
    let level = lit(&rooms(door));
    let along = (0..=90).map(|i| air(&level, i as f32 * 0.1 - 4.5, 1.75, 1.2));
    let along: Vec<f32> = along.collect();
    assert!(along[20] > along[90] * 2.0, "{along:?}");
    for pair in along.windows(2) {
        assert!((pair[0] - pair[1]).abs() < 0.15, "{along:?}");
    }
    let closed = lit(&rooms("box min 0 -4 0 max 0.2 4 3 texture a"));
    for x in [0.3, 0.6, 2.0, 4.8] {
        assert_eq!(air(&closed, x, 1.0, 1.0), 0.0, "{x}");
    }
}

/// A map whose models are all this box in their own space.
fn with_slab(text: &str, min: Vec3, max: Vec3) -> Map {
    let corner = |i: usize| Vec3::select(BVec3::new(i & 1 > 0, i & 2 > 0, i & 4 > 0), max, min);
    let sides = [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ];
    let halves = sides
        .iter()
        .flat_map(|&[a, b, c, d]| [[a, b, c], [a, c, d]]);
    let opaque = halves.map(|half| half.map(corner)).collect();
    let shape = Arc::new(ModelShape { min, max, opaque });
    let mut map = parse(text);
    for model in &mut map.models {
        model.shape = Some(shape.clone());
    }
    map
}

const GROUND: &str = "box min -4 -4 -1 max 4 4 0 texture floor\n";

/// How much darker or brighter the floor of two maps is, at most and on average. The
/// second number says the same about the shadows of the first map, compared to a map
/// with nothing but its floor.
fn differences(a: &Level, b: &Level, bare: &Level) -> [[f32; 2]; 2] {
    let places = (0..79 * 79).map(|i| ((i % 79) as f32 * 0.1 - 3.9, (i / 79) as f32 * 0.1 - 3.9));
    let places: Vec<_> = places.collect();
    [b, bare].map(|other| {
        let apart = |&(x, y): &(f32, f32)| (floor(a, x, y) - floor(other, x, y)).abs();
        let sum: f32 = places.iter().map(apart).sum();
        let most = places.iter().map(apart).fold(0.0, f32::max);
        [most, sum / places.len() as f32]
    })
}

#[test]
fn a_model_casts_the_shadow_of_a_box() {
    let (low, high) = (Vec3::new(-0.8, -0.5, -0.05), Vec3::new(0.8, 0.5, 0.05));
    let straight = (
        "box min -0.8 -0.5 0.95 max 0.8 0.5 1.05 texture floor",
        "model a at 0 0 1",
        (low, high),
    );
    let turns = "turn 30 pitch 20 roll 10";
    let turned = (
        &*format!("box min -0.8 -0.5 0.95 max 0.8 0.5 1.05 texture floor {turns}"),
        &*format!("model a at 0 0 1 {turns} scale 2"),
        (low / 2.0, high / 2.0),
    );
    for light in [
        "light at 0.5 0 3 radius 10\n",
        "sun direction 1 2 -4\n",
        "sky\n",
    ] {
        for (shape, model, (low, high)) in [straight, turned] {
            let boxed = lit(&format!("{light}{GROUND}{shape}"));
            let map = with_slab(&format!("{light}{GROUND}{model}"), low, high);
            let level = build(&map, &[], FULL).unwrap();
            let bare = lit(&format!("{light}{GROUND}"));
            let [[most, wrong], [darkest, dark]] = differences(&level, &boxed, &bare);
            let seen = format!("{light}{model}: {most} and {wrong} of {darkest} and {dark}");

            assert!(most < darkest * 0.15 && wrong < dark * 0.1, "{seen}");
        }
    }
}

/// Light in the air has none either, so a model gets no darker because of itself.
#[test]
fn models_leave_the_light_in_the_air_alone() {
    let text = format!("sky\nlight at 0 0 3 radius 10\n{GROUND}");
    let slab = |z: f32| Vec3::new(2.0, 2.0, z);
    let map = with_slab(&format!("{text}model a at 0 0 1"), -slab(0.05), slab(0.05));
    let level = build(&map, &[], FULL).unwrap();
    let bare = lit(&text);
    assert!(floor(&level, 0.0, 0.0) < floor(&bare, 0.0, 0.0) * 0.5);
    let above = [&level, &bare].map(|level| level.air.light(Vec3::new(0.0, 0.0, 1.0)).unwrap());
    // Only the floor sends less back.
    let [down, bare] = above.map(|cube| cube[4].x);
    assert!(
        (down - bare).abs() < bare * 0.02,
        "{down} instead of {bare}"
    );
}

#[test]
fn models_without_a_surface_cast_no_shadow() {
    let text = format!("sun direction 1 2 -4\nsky\nlight at 0 0 3 radius 10\n{GROUND}");
    let bare = build(&parse(&text), &[], PREVIEW).unwrap().encode();
    let with = |change: fn(&mut map_api::PlacedModel)| {
        let mut map = with_slab(&format!("{text}model a at 0 0 1"), Vec3::NEG_ONE, Vec3::ONE);
        change(&mut map.models[0]);
        build(&map, &[], PREVIEW).unwrap().encode()
    };
    assert!(with(|_| ()) != bare);
    assert!(with(|model| model.shape = None) == bare, "a missing one");
    let see_through = with(|model| {
        let shape = model.shape.as_mut().unwrap();
        Arc::make_mut(shape).opaque.clear();
    });
    assert!(see_through == bare, "a see-through one");
    // Its shadow could not move along.
    assert!(with(|model| model.mover = Some(0)) == bare, "a moving one");
}

/// At the height of the floor, and where its light is calculated.
#[test]
fn a_flat_model_on_the_floor_makes_no_spots() {
    let text = format!("sun direction 1 2 -4\nlight at 0 0 3 radius 10\n{GROUND}");
    let bare = build(&parse(&text), &[], FULL).unwrap().encode();
    for z in [0.0, 0.01] {
        let size = Vec3::new(1.7, 1.3, 0.0);
        let model = format!("{text}model a at 0.3 0.1 {z} turn 17");
        let level = build(&with_slab(&model, -size, size), &[], FULL).unwrap();
        assert!(level.encode() == bare, "at {z}");
    }
}

#[test]
fn threads_change_nothing_about_the_shadows_of_models() {
    let models: String = (0..12)
        .map(|i| format!("model a at {} {} 1 turn {}\n", i % 4 - 2, i / 4 - 1, i * 20))
        .collect();
    let text = format!("sun direction 1 2 -4\nsky\nlight at 0 0 3 radius 10\n{GROUND}{models}");
    let map = with_slab(&text, Vec3::splat(-0.3), Vec3::splat(0.3));
    let file = |threads| {
        let settings = Settings { threads, ..PREVIEW };
        build(&map, &[], settings).unwrap().encode()
    };
    assert!(file(1) == file(4));
}

/// Every line passes through the boxes of all models, and next to all triangles.
#[test]
fn crowds_of_models_are_refused_quickly() {
    let models = "model a at 0 0 1\n".repeat(map_api::MAX_MODELS);
    let light = "light at 0 0 3 radius 10\n".repeat(map_api::MAX_LIGHTS);
    let mut map = parse(&format!(
        "sun direction 1 2 -4\nsky\n{light}{GROUND}{models}"
    ));
    // Diagonal, so that lines meet its box and miss it.
    let far = Vec3::new(9.0, 9.0, 9.0);
    let shape = Arc::new(ModelShape {
        min: -far,
        max: far,
        opaque: vec![[-far, Vec3::new(-9.0, -9.0, 9.0), far]; 50_000],
    });
    for model in &mut map.models {
        model.shape = Some(shape.clone());
    }
    let start = Instant::now();
    assert!(build(&map, &[], PREVIEW).is_err());
    let seconds = start.elapsed().as_secs_f32();

    assert!(seconds < 30.0, "{seconds}");
}

/// As the documentation of maps says about lanterns.
#[test]
fn a_lamp_in_a_closed_model_lights_nothing_outside() {
    let text = format!("light at 0 0 2 radius 10\n{GROUND}model a at 0 0 2");
    let size = Vec3::splat(0.2);
    let map = with_slab(&text, -size, size);
    let level = build(&map, &[], PREVIEW).unwrap();
    assert_eq!(floor(&level, 1.0, 1.0), 0.0);
    let bare = lit(&format!("light at 0 0 2 radius 10\n{GROUND}"));
    assert!(floor(&bare, 1.0, 1.0) > 0.01);
}

#[test]
fn a_shape_that_nobody_sees_has_no_triangles_no_light_and_no_shadow() {
    let usual = lit(ROOM);
    // The shelf is there twice, and there is one on the floor and one of a door.
    let more = lit(&format!(
        "{ROOM}
        box min -0.5 -0.5 1 max 0.5 0.5 1.2 texture shelf unseen
        box min 2 2 0 max 3 3 2 texture shelf unseen
        entity door name d
        box min -3 -3 0 max -2 -2 2 texture shelf entity d unseen"
    ));
    let triangles = |level: &Level| -> Vec<usize> {
        let parts = level.parts.iter();
        parts.map(|part| part.indices.len()).collect()
    };
    assert_eq!(triangles(&more), triangles(&usual));
    assert!(more.pages == usual.pages);
    assert!(light_at(&more, Vec3::new(2.5, 2.5, 2.0), Vec3::Z).is_none());
    assert!((floor(&more, 2.5, 2.5) - floor(&usual, 2.5, 2.5)).abs() < 1e-6);
    // Without the shelf that is drawn, nothing is left of it.
    let bare = ROOM.replace("texture shelf", "texture shelf unseen");
    let bare = lit(&bare);
    assert!(light_at(&bare, Vec3::new(0.0, 0.0, 1.2), Vec3::Z).is_none());
    assert!(floor(&bare, 0.0, 0.0) > floor(&usual, 0.0, 0.0) + 0.2);
    // A door that nobody sees and nothing else: it has no parts at all.
    assert!(more.parts.iter().all(|part| part.mover.is_none()));
}
