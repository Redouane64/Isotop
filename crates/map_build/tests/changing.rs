// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Light that can change while the game runs, mixed from its layers, must be what a map
//! has that is made that way from the start.

use assets::Asset;
use glam::Vec3;
use map_build::{Level, Mixer, PAGE_SIZE, Quality, Settings, Surface, build};
use render_api::MAX_LIGHT;

const SETTINGS: Settings = Settings {
    quality: Quality::Full,
    threads: 2,
};

/// Two rooms with a doorway of 1.2 by 2.4 metres in the wall between them.
const ROOMS: &str = "box min -4 -3 -0.2 max 4 3 0 texture wall
    box min -4 -3 3 max 4 3 3.2 texture wall
    box min -4.2 -3 0 max -4 3 3 texture wall
    box min 4 -3 0 max 4.2 3 3 texture wall
    box min -4 -3.2 0 max 4 -3 3 texture wall
    box min -4 3 0 max 4 3.2 3 texture wall
    box min -0.1 -3 0 max 0.1 -0.6 3 texture wall
    box min -0.1 0.6 0 max 0.1 3 3 texture wall
    box min -0.1 -0.6 2.4 max 0.1 0.6 3 texture wall\n";
const DOOR: &str = "entity door name gate\n\
    box min -0.05 -0.6 0 max 0.05 0.6 2.4 texture door entity gate shadow\n";
const LAMP: &str = "light at -2 0 2.5 radius 9 brightness 3";

fn lit_with(text: &str, surfaces: &[Surface]) -> Level {
    let text = format!("isotope-map 1\nspawn at -3 0 0\n{text}");
    let map = map_text::parse(text.as_bytes()).unwrap();
    build(&map, surfaces, SETTINGS).unwrap()
}

fn lit(text: &str) -> Level {
    lit_with(text, &[])
}

/// With so much of each layer, both on the surfaces and in the air.
fn mix(level: &Level, shares: &[f32]) -> Level {
    let mut level = level.clone();
    let mut mixer = Mixer::new(&level.pages, &level.layers).unwrap();
    mixer.set(shares);
    level.pages = mixer.pages().to_vec();
    level.air.set(shares);
    level
}

/// The square root of the light in the middle of places on the floor, half a metre apart
/// and not too close to walls, from -3.5 to 3.5.
fn floor(level: &Level) -> Vec<(f32, f32, f32)> {
    let places = (0..15).flat_map(|x| [-2.0f32, -0.3, 0.3, 1.5].map(|y| (x as f32 * 0.5 - 3.5, y)));
    let places = places.filter(|(x, y)| x.abs() > 0.4 || y.abs() < 0.4);
    places
        .map(|(x, y)| (x, y, light_at(level, Vec3::new(x, y, 0.0))))
        .collect()
}

fn light_at(level: &Level, place: Vec3) -> f32 {
    for part in level.parts.iter().filter(|part| part.mover.is_none()) {
        for triangle in part.indices.as_chunks::<3>().0 {
            let corners = triangle.map(|i| part.vertices[i as usize]);
            let [a, b, c] = corners.map(|v| Vec3::from(v.position));
            let area = (b - a).cross(c - a);
            if area.normalize().z < 0.999 || (place - a).z.abs() > 1e-3 {
                continue;
            }
            let shares = [(b, c), (c, a), (a, b)].map(|(from, to)| {
                (to - from).cross(place - from).dot(area) / area.length_squared()
            });
            if shares.iter().any(|share| *share < -1e-5) {
                continue;
            }
            let at = |axis: usize| {
                let uv = shares
                    .iter()
                    .zip(corners)
                    .map(|(share, v)| share * v.light_uv[axis]);
                (uv.sum::<f32>() * PAGE_SIZE as f32) as usize
            };
            let pixel = (at(1) * PAGE_SIZE as usize + at(0)) * 4;
            return f32::from(level.pages[part.page][pixel]) / 255.0 * MAX_LIGHT;
        }
    }
    panic!("there is no floor at {place}");
}

/// The most and the average that the floors differ.
fn apart(a: &Level, b: &Level) -> (f32, f32) {
    let pairs = floor(a).into_iter().zip(floor(b));
    let apart: Vec<f32> = pairs.map(|(a, b)| (a.2 - b.2).abs()).collect();
    let most = apart.iter().copied().fold(0.0, f32::max);
    (most, apart.iter().sum::<f32>() / apart.len() as f32)
}

fn in_air(level: &Level, place: Vec3) -> f32 {
    level.air.light(place).unwrap()[4].x
}

#[test]
fn a_switched_lamp_gives_the_light_of_another_one_and_none_when_it_is_off() {
    let others = format!("{ROOMS}light at 2 1 2 radius 6 color 255 120 60\n");
    let level = lit(&format!(
        "{others}entity lamp name lamps\n{LAMP} entity lamps"
    ));
    let [layer] = &level.layers[..] else {
        panic!("{} layers", level.layers.len());
    };
    assert_eq!((layer.lamp, layer.blocker), (Some(0), None));
    let on = mix(&level, &[1.0]);
    let always = lit(&format!("{others}{LAMP}"));
    let (most, average) = apart(&on, &always);
    assert!(most < 0.04 && average < 0.01, "{most} {average}");
    let dark = lit(&others);
    assert_eq!(apart(&level, &dark), (0.0, 0.0));
    assert!(apart(&on, &dark).1 > 0.2);
    for x in [-2.0, 1.0, 3.0] {
        let place = Vec3::new(x, 0.3, 1.0);
        let [on, always] = [&on, &always].map(|level| in_air(level, place));
        assert!((on - always).abs() < 0.04, "{on} {always} at {x}");
        assert_eq!(in_air(&level, place), in_air(&dark, place));
        assert!(always > in_air(&dark, place));
    }
}

#[test]
fn a_closed_door_keeps_the_light_out() {
    let level = lit(&format!("{ROOMS}{DOOR}{LAMP}"));
    let [layer] = &level.layers[..] else {
        panic!("{} layers", level.layers.len());
    };
    assert_eq!((layer.lamp, layer.blocker), (None, Some(0)));
    // To the last bit, also right behind it.
    for (x, y, light) in floor(&level).into_iter().filter(|(x, ..)| *x > 0.0) {
        assert_eq!(light, 0.0, "{x} {y}");
    }
    let near = light_at(&level, Vec3::new(0.06, 0.0, 0.0));
    assert_eq!(near, 0.0);
    assert!(light_at(&level, Vec3::new(-0.07, 0.0, 0.0)) > 0.1);
    assert_eq!(in_air(&level, Vec3::new(1.0, 0.0, 1.0)), 0.0);
    let open = mix(&level, &[1.0]);
    // The wall between the rooms is cut at the door, so points are not quite the same.
    let (most, average) = apart(&open, &lit(&format!("{ROOMS}{LAMP}")));
    assert!(most < 0.08 && average < 0.02, "{most} {average}");
    assert!(light_at(&open, Vec3::new(1.0, 0.0, 0.0)) > 0.1);
    assert!(light_at(&open, Vec3::ZERO) > 0.1, "under the door");
    assert!(in_air(&open, Vec3::new(1.0, 0.0, 1.0)) > 0.1);
}

#[test]
fn a_switched_lamp_shines_through_a_door_only_if_both_are_on_and_open() {
    let level = lit(&format!(
        "{ROOMS}{DOOR}entity lamp name lamps\n{LAMP} entity lamps"
    ));
    let lamp = |layer: &map_build::Layer| (layer.lamp, layer.blocker);
    let layers: Vec<_> = level.layers.iter().map(lamp).collect();
    assert_eq!(
        layers,
        [(Some(0), None), (None, Some(0)), (Some(0), Some(0))]
    );
    let behind = Vec3::new(1.0, 0.0, 0.0);
    let light = |shares: [f32; 3]| light_at(&mix(&level, &shares), behind);
    assert_eq!(light([1.0, 0.0, 0.0]), 0.0);
    assert_eq!(light([0.0, 1.0, 0.0]), 0.0);
    assert!(light([1.0, 1.0, 1.0]) > 0.1);
}

#[test]
fn the_sky_comes_in_through_a_door() {
    // Only the first room has a roof.
    let rooms = ROOMS.replace("min -4 -3 3 max 4 3 3.2", "min -4 -3 3 max 0 3 3.2");
    let text = format!("{rooms}sky brightness 1\nsun direction -1 0 -0.6 brightness 2\n");
    let level = lit(&(text.clone() + DOOR));
    let inside = Vec3::new(-1.0, 0.0, 0.0);
    assert!(light_at(&level, inside) < 0.01);
    let open = mix(&level, &[1.0]);
    let (most, average) = apart(&open, &lit(&text));
    assert!(most < 0.1 && average < 0.02, "{most} {average}");
    assert!(light_at(&open, inside) > 0.1);
}

#[test]
fn shapes_of_a_lamp_shine_with_it() {
    let shining = Surface {
        light: 8.0,
        ..Surface::default()
    };
    let surfaces = [Surface::default(), shining];
    let panel = "box min -2.5 -0.5 2.9 max -1.5 0.5 3 texture bright";
    let with = |rest: &str| lit_with(&format!("{ROOMS}{rest}"), &surfaces);
    // The light itself is faint, but makes it a lamp.
    let level = with(&format!(
        "entity lamp name l\nlight at -2 0 1 radius 0.1 brightness 0.01 entity l\n{panel} entity l"
    ));
    assert!(floor(&level).iter().all(|(.., light)| *light == 0.0));
    let (most, average) = apart(&mix(&level, &[1.0]), &with(panel));
    assert!(most < 0.05 && average < 0.01, "{most} {average}");
}

#[test]
fn light_that_changes_can_be_kept() {
    let level = lit(&format!(
        "{ROOMS}{DOOR}entity lamp name lamps\n{LAMP} entity lamps"
    ));
    let bytes = level.encode();
    let again = Level::decode(&bytes).unwrap();
    assert!(again.layers == level.layers && again.encode() == bytes);
    // What it looks like now is not part of it.
    assert!(mix(&level, &[1.0; 3]).air.light(Vec3::Z) != level.air.light(Vec3::Z));
    let mut changed = level.clone();
    changed.air.set(&[1.0; 3]);
    assert!(changed.encode() == bytes);
    for (i, wrong) in [(0, u32::MAX), (1, 0), (3, 4000)] {
        let mut wrong_level = level.clone();
        let patch = &mut wrong_level.layers[0].patches[0];
        match i {
            0 => patch.page = 60,
            1 => (patch.width, patch.rgb) = (1, Vec::new()),
            _ => patch.x = wrong,
        }
        assert!(Level::decode(&wrong_level.encode()).is_err(), "{i}");
    }
}

#[test]
fn a_part_of_a_door_inside_a_wall_gets_the_light_of_switched_lamps_too() {
    // Its left side stands inside the wall, until it slides out.
    let door = "entity door name gate\n\
        box min -0.05 0.2 0 max 0.05 1.4 2.4 texture door entity gate\n";
    let lamp = "entity lamp name hall\nlight at -2 -1 2.5 radius 9 brightness 3 entity hall";
    let level = lit(&format!("{ROOMS}{door}{lamp}"));
    let layer = &level.layers[0];
    for part in level.parts.iter().filter(|part| part.mover.is_some()) {
        for vertex in &part.vertices {
            let [u, v] = vertex.light_uv.map(|c| c * PAGE_SIZE as f32);
            let is_lit = layer.patches.iter().any(|patch| {
                let (x, y) = (u - patch.x as f32, v - patch.y as f32);
                let height = patch.rgb.len() as f32 / 3.0 / patch.width as f32;
                let is_in = (0.0..patch.width as f32).contains(&x) && (0.0..height).contains(&y);
                patch.page == part.page && is_in
            });
            // What faces away from the lamp gets light from the walls.
            assert!(is_lit, "{:?}", vertex.position);
        }
    }
}

#[test]
fn what_shines_behind_a_door_comes_through() {
    // Too large to be a lamp, and light goes through it.
    let glow = "box min 2 -2.9 0.1 max 2.1 2.9 2.9 texture glow\n";
    let glowing = Surface {
        light: 40.0,
        alpha: 0.5,
        transparency: assets::Transparency::Blended,
        ..Surface::default()
    };
    let surfaces = [Surface::default(), glowing];
    let level = lit_with(&format!("{ROOMS}{glow}{DOOR}"), &surfaces);
    let place = Vec3::new(-1.0, 0.0, 0.0);
    assert_eq!(light_at(&level, place), 0.0);
    let open = mix(&level, &[1.0]);
    let (most, average) = apart(&open, &lit_with(&format!("{ROOMS}{glow}"), &surfaces));
    assert!(most < 0.08 && average < 0.02, "{most} {average}");
    assert!(light_at(&open, place) > 0.05, "{}", light_at(&open, place));
}

#[test]
fn a_huge_lamp_that_switches_takes_little_memory() {
    let huge = "box min -1000 -1000 10 max 1000 1000 11 texture lamp entity hall
        entity lamp name hall
        light at 0 0 5 radius 4 entity hall";
    let map =
        format!("isotope-map 1\nspawn at 0 0 0\nbox min -3 -3 -1 max 3 3 0 texture a\n{huge}");
    let map = map_text::parse(map.as_bytes()).unwrap();
    // It may refuse the map.
    let _ = build(&map, &[], Settings::new(Quality::Preview));
}
