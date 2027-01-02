// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use glam::Vec3;
use map_api::Map;
use map_visibility::{Visibility, find_leak, reached};

/// Four rooms of 4 metres in a row, with doorways at opposite sides. A straight
/// line leads through two of them, but not through all three.
const ROOMS: &str = "isotope-map 1
spawn at 2 2 0
box min -0.5 -0.5 -0.5 max 18 4.5 0 texture floor
box min -0.5 -0.5 3 max 18 4.5 3.5 texture floor
box min -0.5 -0.5 0 max 0 4.5 3 texture wall
box min 17.5 -0.5 0 max 18 4.5 3 texture wall
box min 0 -0.5 0 max 17.5 0 3 texture wall
box min 0 4 0 max 17.5 4.5 3 texture wall
box min 4 0 0 max 4.5 3 3 texture wall
box min 4 3 2 max 4.5 4 3 texture wall
box min 8.5 1 0 max 9 4 3 texture glass
box min 8.5 0 2 max 9 1 3 texture wall
box min 13 0 0 max 13.5 3 3 texture glass
box min 13 3 2 max 13.5 4 3 texture wall";

const MIDDLES: [Vec3; 4] = [
    Vec3::new(2.0, 2.0, 1.0),
    Vec3::new(6.5, 2.0, 1.0),
    Vec3::new(11.0, 2.0, 1.0),
    Vec3::new(15.5, 2.0, 1.0),
];

fn parse(text: &str) -> Map {
    map_text::parse(text.as_bytes()).unwrap()
}

/// Which of the rooms see each other.
fn rooms(visibility: &Visibility) -> [[bool; 4]; 4] {
    MIDDLES.map(|eye| MIDDLES.map(|p| visibility.sees_box(eye, p - 0.3, p + 0.3)))
}

/// Whether rooms hide each other as they should. From anywhere in the second one, the
/// fourth can be seen, but not from its middle.
fn is_in_a_row(visibility: &Visibility, place: impl Fn(Vec3) -> Vec3) -> bool {
    let areas = MIDDLES.map(|p| visibility.area(place(p)).unwrap());
    let all = areas.map(|a| areas.map(|b| visibility.visible(a).has(b)));
    let sees = |a: usize, b: usize| {
        let (eye, p) = (place(MIDDLES[a]), place(MIDDLES[b]));
        visibility.sees_box(eye, p - 0.3, p + 0.3)
    };
    let pairs = || (0..4).flat_map(|a| (0..4).map(move |b| (a, b)));
    all == IN_A_ROW
        && pairs().all(|(a, b)| IN_A_ROW[a][b] || !sees(a, b))
        && pairs().all(|(a, b)| a.abs_diff(b) > 1 || sees(a, b))
}

const IN_A_ROW: [[bool; 4]; 4] = [
    [true, true, true, false],
    [true; 4],
    [true; 4],
    [false, true, true, true],
];

#[test]
fn rooms_around_corners_are_hidden() {
    let map = parse(ROOMS);
    let visibility = Visibility::new(&map, &[]);
    assert_eq!(visibility.areas(), 4);
    assert!(is_in_a_row(&visibility, |p| p));
    assert!(!rooms(&visibility)[1][3]);
    let [first, .., last] = MIDDLES.map(|p| visibility.area(p).unwrap());
    assert!(!visibility.visible(first).has(last));
    // A box that reaches into a visible room counts, and so does all of it from
    // outside of the map.
    let (min, max) = (Vec3::new(12.0, 3.0, 1.0), Vec3::new(16.0, 3.5, 2.0));
    assert!(visibility.sees_box(MIDDLES[0], min, max));
    assert!(visibility.sees_box(Vec3::splat(-9.0), MIDDLES[3], MIDDLES[3]));
    assert_eq!(visibility.area(Vec3::splat(-9.0)), None);
    // The floor is in all rooms, and a wall between two of them in both.
    let floor = map.brushes[0].faces().iter().map(|f| f.corners());
    let most = floor.map(|corners| visibility.areas_of(corners).count());
    assert_eq!(most.max(), Some(4));

    // Through two walls of glass, the last room is visible.
    let glass = map.textures.iter().map(|t| t == "glass");
    let visibility = Visibility::new(&map, &glass.collect::<Vec<_>>());
    assert_eq!(rooms(&visibility), [[true; 4]; 4]);

    // One such side is enough, whichever it is.
    for side in ["-x", "+y"] {
        let map = parse(&ROOMS.replace("texture glass", &format!("texture wall on {side} glass")));
        let glass = map.textures.iter().map(|t| t == "glass");
        let visibility = Visibility::new(&map, &glass.collect::<Vec<_>>());
        assert_eq!(rooms(&visibility), [[true; 4]; 4], "{side}");
    }
}

/// From where a player will be soon, but not through walls.
#[test]
fn a_box_around_an_eye_sees_more() {
    let map = parse(ROOMS);
    let visibility = Visibility::new(&map, &[]);
    let [eye, _, _, last] = MIDDLES;
    let sees = |visibility: &Visibility, eye: Vec3, by: Vec3, p: Vec3, half: f32| {
        let areas = visibility.seen_around(eye, eye.min(eye + by), eye.max(eye + by));
        visibility.shows_box(&areas, p - half, p + half)
    };
    let hidden = |by| !sees(&visibility, eye, by, last, 0.3);
    assert!(hidden(Vec3::ZERO) && hidden(Vec3::X * 2.0));
    // Not even from the next room, except from a corner of it.
    assert!(hidden(Vec3::X * 2.5) && !hidden(Vec3::new(4.8, -1.9, 0.0)));
    // The last room is not visible from here, so nobody gets there at once.
    let first = visibility.area(eye).unwrap();
    let all = visibility.seen_around(eye, eye, last);
    assert_eq!(
        all,
        visibility.seen_around(eye, eye, MIDDLES[2] + Vec3::X * 2.0)
    );
    assert_ne!(all, *visibility.visible(first));

    let high = last + Vec3::Z * 0.5;
    // Walls close all sides of this map, so an arm in them changes nothing.
    assert!(hidden(Vec3::new(-9.0, -9.0, 9.0)));
    assert!(!sees(&visibility, eye, Vec3::ZERO, high, 2.2));
    // It can be seen through a window, or over the edge.
    let window = map.textures.iter().map(|t| t == "wall");
    let window = Visibility::new(&map, &window.collect::<Vec<_>>());
    let ceiling = "box min -0.5 -0.5 3 max 18 4.5 3.5 texture floor";
    let open = parse(&ROOMS.replace(ceiling, "box min -0.5 -0.5 3 max 17 4.5 3.5 texture floor"));
    let open = Visibility::new(&open, &[]);
    let (read, _) = Visibility::decode(&visibility.encode()).unwrap();
    assert!(sees(&window, eye, Vec3::ZERO, high, 2.2));
    for visibility in [open, read] {
        assert!(sees(&visibility, eye, Vec3::ZERO, high, 2.2));
        assert!(sees(&visibility, eye, Vec3::Z * 9.0, last, 0.3));
    }
    // Whoever is outside sees everything.
    let outside = Vec3::splat(-9.0);
    assert!(sees(&visibility, outside, Vec3::ZERO, last, 0.3));
    for odd in [f32::NAN, f32::INFINITY] {
        assert!(!hidden(Vec3::splat(odd)));
        assert!(sees(&visibility, eye, Vec3::ZERO, last, odd));
    }
}

#[test]
fn walls_that_stand_at_an_angle_hide_as_well() {
    // The same rooms, but every shape is turned around the same point.
    let turned = ROOMS.lines().map(|line| {
        let numbers: Vec<f32> = line.split(' ').filter_map(|w| w.parse().ok()).collect();
        let [a, b, c, d, e, f] = numbers[..] else {
            return line.to_owned();
        };
        let (min, max) = (Vec3::new(a, b, c), Vec3::new(d, e, f));
        let middle = (min + max) / 2.0;
        let shift = turn(middle) - middle;
        let numbers = [min + shift, max + shift].map(|p| format!("{} {} {}", p.x, p.y, p.z));
        let [min, max] = numbers;
        format!("box min {min} max {max} texture wall turn 30")
    });
    let map = parse(&turned.collect::<Vec<_>>().join("\n"));
    let visibility = Visibility::new(&map, &[]);
    assert!(is_in_a_row(&visibility, turn));
}

/// Too many in a row to follow a line through all of them.
#[test]
fn a_hundred_rooms_in_line_see_each_other() {
    let mut text = String::from(
        "isotope-map 1\nspawn at 2 2 0
        box min 0 0 -1 max 400 4 0 texture floor
        box min 0 0 3 max 400 4 4 texture floor
        box min 0 -1 -1 max 400 0 4 texture wall
        box min 0 4 -1 max 400 5 4 texture wall",
    );
    for x in (0..=400).step_by(4) {
        let door = if x % 400 == 0 { 1 } else { 2 };
        text += &format!(
            "\nbox min {x} 0 0 max {x}.5 1 3 texture wall
            box min {x} {door} 0 max {x}.5 4 3 texture wall"
        );
    }
    let visibility = Visibility::new(&parse(&text), &[]);
    assert!(visibility.areas() >= 100);
    let far = Vec3::new(398.0, 1.5, 1.0);
    assert!(visibility.sees_box(Vec3::new(2.0, 1.5, 1.0), far, far));
}

fn turn(p: Vec3) -> Vec3 {
    glam::Quat::from_rotation_z(30f32.to_radians()) * p
}

#[test]
fn a_leak_is_found_where_it_is() {
    assert_eq!(find_leak(&parse(ROOMS)), None);
    // A window in the last room, and a missing ceiling.
    let window = ROOMS.replace(
        "box min 17.5 -0.5 0 max 18 4.5 3 texture wall",
        "box min 17.5 -0.5 0 max 18 4.5 1 texture wall
        box min 17.5 -0.5 1.5 max 18 4.5 3 texture wall
        box min 17.5 -0.5 1 max 18 3 1.5 texture wall
        box min 17.5 3.5 1 max 18 4.5 1.5 texture wall",
    );
    let hole = Vec3::new(17.75, 3.25, 1.25);
    let leak = find_leak(&parse(&window)).unwrap();
    assert!(leak.distance(hole) < 0.6, "{leak}");
    let open = ROOMS.replace("max 18 4.5 3.5", "max 13 4.5 3.5");
    let leak = find_leak(&parse(&open)).unwrap();
    assert!((13.0..18.0).contains(&leak.x) && leak.z > 2.5, "{leak}");
    // The rooms still hide each other.
    let visibility = Visibility::new(&parse(&window), &[]);
    assert!(!rooms(&visibility)[0][3]);
    // Nothing surrounds a map that is meant to be open.
    let plain = "isotope-map 1\nspawn at 0 0 0\nbox min -9 -9 -1 max 9 9 0 texture grass";
    assert_eq!(find_leak(&parse(plain)), None);
}

#[test]
fn only_where_spawns_lead_to_matters() {
    let at = |place: &str| ROOMS.replace("at 2 2 0", place);
    let [a, b] = [ROOMS.to_owned(), at("at 15 2 0 facing 9")].map(|text| parse(&text));
    assert!(reached(&a) == reached(&b));
    let file = |map| Visibility::new(map, &[]).encode();
    assert!(file(&a) == file(&b));
    // A place where a script may put a camera does outside of the rooms, but not in one.
    let wide = ROOMS.replace("max 18 4.5 0 texture", "max 18 9 0 texture");
    let with = |place: &str| parse(&format!("{wide}\nentity watcher  camera \"{place}\""));
    let [none, inside, outside] = ["", "2 2 1", "2 6 1"].map(|place| reached(&with(place)));
    assert!(inside == none && outside != none);
    // Without its doorway, the last room is one that nobody gets into.
    let closed = ROOMS.replace("13 3 2 max", "13 3 0 max");
    let inside = closed.replace("at 2 2 0", "at 15 2 0");
    assert!(reached(&parse(&closed)) != reached(&parse(&inside)));
}

#[test]
fn damaged_files_are_refused() {
    let good = Visibility::new(&parse(ROOMS), &[]).encode();
    let with_rest = [&good[..], b"rest"].concat();
    let (read, rest) = Visibility::decode(&with_rest).unwrap();
    assert!(read.encode() == good && rest == b"rest");
    assert!((0..good.len()).all(|len| Visibility::decode(&good[..len]).is_err()));

    // The box, the number of areas, 3 nodes of 24 bytes, and 4 rows of a byte. For the
    // places where someone can be, 4 boxes of 36 bytes, and a row for each half of them.
    assert_eq!(good.len(), 28 + 3 * 24 + 4 + 4 * 36 + 8);
    let number = |n: f32| n.to_le_bytes();
    for (at, bytes, why) in [
        (0, number(f32::NAN), "size"),
        (0, number(500.0), "size"),
        (24, 0u32.to_le_bytes(), "areas"),
        (24, 1025u32.to_le_bytes(), "areas"),
        (28, number(9.0), "plane"),
        (40, number(f32::INFINITY), "plane"),
        // A node that is its own child, one that does not exist, and an area that
        // has two parents.
        (44, 0u32.to_le_bytes(), "order"),
        (44, 8u32.to_le_bytes(), "order"),
        (44, 9u32.to_le_bytes(), "order"),
        (92, good[96..100].try_into().unwrap(), "order"),
        // A fifth area, and one that does not see itself.
        (100, [0b11111, good[101], good[102], good[103]], "exist"),
        (100, [0b1110, good[101], good[102], good[103]], "itself"),
        (248, [0b11111, good[249], good[250], good[251]], "exist"),
        (248, [0b1110, good[249], good[250], good[251]], "itself"),
        // Places for eyes in a box without size, and in too many.
        (104, number(f32::NAN), "impossible"),
        (104, number(99.0), "impossible"),
        (128, u32::MAX.to_le_bytes(), "impossible"),
        (128, 5000u32.to_le_bytes(), "impossible"),
    ] {
        let mut bad = good.clone();
        bad[at..at + 4].copy_from_slice(&bytes);
        let error = Visibility::decode(&bad).unwrap_err();
        assert!(error.contains(why), "at {at}: {error}");
    }
}

/// Two yards with walls of different height, each below a lid that nobody gets through, and
/// a cellar between them.
const YARDS: &str = "isotope-map 1
spawn at 5 5 0
spawn at 25 5 0
box min -1 -1 -1 max 31 11 0 texture floor
box min -1 -1 0 max 0 11 8 texture wall
box min 30 -1 0 max 31 11 8 texture wall
box min 0 -1 0 max 30 0 8 texture wall
box min 0 10 0 max 30 11 8 texture wall
box min 10 0 0 max 11 10 6 texture wall
box min 19 0 0 max 20 10 6 texture wall
box min 11 0 2 max 19 10 2.5 texture wall
box min 0 0 5.5 max 10 10 6 texture lid
box min 20 0 5.5 max 30 10 6 texture lid";

/// People in an open yard see the sky, but not down into what is beyond its walls.
#[test]
fn a_yard_hides_the_rest_of_the_map() {
    let map = parse(YARDS);
    let lid: Vec<bool> = map.textures.iter().map(|t| t == "lid").collect();
    let (visibility, unseen) = Visibility::find(&map, &lid);
    let (here, there) = (Vec3::new(5.0, 5.0, 1.8), Vec3::new(25.0, 5.0, 1.8));
    assert!(!visibility.sees_box(here, there - 0.5, there + 0.5));
    // From above the lids, everything is visible.
    assert!(visibility.sees_box(here.with_z(7.0), there - 0.5, there + 0.5));
    assert_eq!(visibility.seen(here.with_z(7.0)), None);
    assert!(unseen.is_inside(&visibility, here) && !unseen.is_inside(&visibility, here * 9.0));

    let hidden = |corners: [[f32; 3]; 4], normal: Vec3| {
        unseen.hides(&visibility, &corners.map(Vec3::from), normal)
    };
    let side = |x: f32| [[x, 2.0, 3.0], [x, 8.0, 3.0], [x, 8.0, 5.0], [x, 2.0, 5.0]];
    // The wall of the yard, from inside and from outside.
    assert!(!hidden(side(10.0), Vec3::NEG_X) && hidden(side(11.0), Vec3::X));
    // The roof between the yards, and the lower side of the floor.
    let level = |z: f32| {
        [
            [12.0, 2.0, z],
            [18.0, 2.0, z],
            [18.0, 8.0, z],
            [12.0, 8.0, z],
        ]
    };
    assert!(hidden(level(2.5), Vec3::Z) && hidden(level(-1.0), Vec3::NEG_Z));
    // Something may bring players into the closed room below it.
    assert!(!hidden(level(2.0), Vec3::NEG_Z) && !hidden(level(0.0), Vec3::Z));

    // A script may show players what a camera above the roof sees.
    let watched = format!("{YARDS}\nentity watcher  camera \"15 5 5\"");
    let (visibility, unseen) = Visibility::find(&parse(&watched), &lid);
    let roof = level(2.5).map(Vec3::from);
    assert!(!unseen.hides(&visibility, &roof, Vec3::Z));

    // Over a low wall, the roof shows.
    let low = YARDS.replace(
        "box min 10 0 0 max 11 10 6 texture wall",
        "box min 10 0 0 max 11 10 1 texture wall",
    );
    let low = low.replace(
        "max 10 10 6 texture lid",
        "max 10 10 6 texture lid\nbox min 10 0 1 max 11 10 6 texture lid",
    );
    let map = parse(&low);
    let (visibility, unseen) = Visibility::find(&map, &lid);
    let roof = level(2.5).map(Vec3::from);
    assert!(!unseen.hides(&visibility, &roof, Vec3::Z));
}

/// A crack that nobody fits through doesn't make the space around the map a place for eyes.
#[test]
fn a_crack_leads_nobody_out() {
    let cracked = ROOMS.replace(
        "box min 0 4 0 max 17.5 4.5 3 texture wall",
        "box min 0 4 0 max 9 4.5 3 texture wall\nbox min 9.05 4 0 max 17.5 4.5 3 texture wall",
    );
    let wide = cracked.replace("max 18 4.5 0 texture", "max 18 9 0 texture");
    for text in [cracked, wide] {
        let map = parse(&text);
        let (visibility, unseen) = Visibility::find(&map, &[]);
        assert!(is_in_a_row(&visibility, |p| p));
        assert!(MIDDLES.iter().all(|&p| unseen.is_inside(&visibility, p)));
        let outside = Vec3::new(3.0, 6.0, 1.0);
        assert!(!unseen.is_inside(&visibility, outside), "{text}");
    }
}

#[test]
fn a_shape_that_nobody_sees_hides_nothing_and_closes_nothing() {
    // They fill the doorways, and one cuts the first room in two.
    let blocked = format!(
        "{ROOMS}
box min 4 3 0 max 4.5 4 2 texture wall unseen
box min 8.5 0 0 max 9 1 2 texture wall unseen
box min 13 3 0 max 13.5 4 2 texture wall unseen
box min 3 0 0 max 3.5 4 3 texture wall unseen"
    );
    let (open, blocked) = (parse(ROOMS), parse(&blocked));
    assert_eq!(reached(&open), reached(&blocked));
    let (usual, same) = (Visibility::new(&open, &[]), Visibility::new(&blocked, &[]));
    assert_eq!(same.areas(), usual.areas());
    assert!(is_in_a_row(&same, |p| p));
    assert_eq!(rooms(&same), rooms(&usual));
    // Nor does one close a map that is open.
    let hole = "box min 4 3 0 max 4.5 4 2 texture wall unseen";
    let mut lines: Vec<&str> = ROOMS.lines().collect();
    lines[4] = "box min -0.5 -0.5 0 max 0 4.5 1 texture wall";
    let leaking = lines.join("\n");
    assert!(find_leak(&parse(&leaking)).is_some());
    let patched = format!("{leaking}\nbox min -0.5 -0.5 1 max 0 4.5 3 texture wall unseen\n{hole}");
    assert!(find_leak(&parse(&patched)).is_some());
}

#[test]
fn exterior_seeds_and_faces_near_splitting_planes_stay_visible() {
    // A light just below the floor sits outside the static brush bounds, yet inside
    // Space's grid; the exterior it reaches must also count as inside and seen.
    let wide = ROOMS.replace("max 18 4.5 0 texture", "max 18 9 0 texture");
    let exterior = Vec3::new(3.0, 6.0, 1.0);
    let outer_wall = [
        [1.0, 4.5, 0.5],
        [3.0, 4.5, 0.5],
        [3.0, 4.5, 2.5],
        [1.0, 4.5, 2.5],
    ]
    .map(Vec3::from);
    let (visibility, unseen) = Visibility::find(&parse(&wide), &[]);
    assert!(!unseen.is_inside(&visibility, exterior));
    assert!(unseen.hides(&visibility, &outer_wall, Vec3::Y));

    let seeded = format!("{wide}\nlight at 2 2 -0.58 radius 5");
    let (visibility, unseen) = Visibility::find(&parse(&seeded), &[]);
    assert!(unseen.is_inside(&visibility, exterior));
    assert!(!unseen.hides(&visibility, &outer_wall, Vec3::Y));

    // A visible face 1.2 mm behind a splitting plane lifts across it (LIFT = 1.5 mm)
    // and must still be checked against the area on the other side.
    let jamb_map = parse(
        "isotope-map 1
spawn at 2 2 0
box min -0.5 -0.5 -0.5 max 9 4.5 0 texture floor
box min -0.5 -0.5 3 max 9 4.5 3.5 texture floor
box min -0.5 -0.5 0 max 0 4.5 3 texture wall
box min 8.5 -0.5 0 max 9 4.5 3 texture wall
box min 0 -0.5 0 max 8.5 0 3 texture wall
box min 0 4 0 max 8.5 4.5 3 texture wall
box min 4 0 0 max 4.5 3 3 texture wall
box min 4 3 2 max 4.5 4 3 texture wall
box min 4 3 0 max 4.2488 3.5 2 texture wall",
    );
    let (visibility, unseen) = Visibility::find(&jamb_map, &[]);
    let jamb = [
        [4.2488, 3.0, 0.0],
        [4.2488, 3.5, 0.0],
        [4.2488, 3.5, 2.0],
        [4.2488, 3.0, 2.0],
    ]
    .map(Vec3::from);
    assert_eq!(visibility.areas(), 2);
    assert_eq!(visibility.areas_of(&jamb).count(), 1);
    assert!(!unseen.hides(&visibility, &jamb, Vec3::X));
}
