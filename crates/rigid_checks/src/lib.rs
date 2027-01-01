// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What everything that implements `rigid_api` has to do. The tests of its module give it
//! to [`check`].

use glam::{Quat, Vec3, Vec4};
use map_api::{Brush, Map, Mover, Paint, Plane};
use physics_api::Pose;
use rigid_api::{
    Around, Assembly, AssemblyId, Backend, Joint, Limits, Moving, Part, Place, Rigid, STILL, Solid,
};
use std::f32::consts::FRAC_PI_2;

const SECONDS: f32 = 1.0 / 60.0;
const GRAVITY: Vec3 = Vec3::new(0.0, 0.0, -20.32);
/// Everything has come to rest after this many steps.
const SETTLED: usize = 8 * 60;
/// How far something may be inside a floor or a wall, in metres.
const SUNK: f32 = 0.03;
/// Nobody looks at it.
const PAINT: Paint = Paint {
    texture: 0,
    u: Vec4::X,
    v: Vec4::Y,
};
/// How far a joint may come apart.
const APART: f32 = 0.03;

/// Panics if the implementation does something wrong.
pub fn check(backend: &Backend) {
    a_box_falls_and_lies_flat(backend);
    a_tower_stands(backend);
    a_thrown_box_tumbles_and_stays_in_the_room(backend);
    ragdolls_come_to_rest_without_shaking(backend);
    ragdolls_rest_on_steps_and_slopes(backend);
    a_lift_carries_what_lies_on_it(backend);
    a_closing_door_breaks_nothing(backend);
    a_mover_to_pass_through_is_no_obstacle(backend);
    a_part_that_starts_inside_a_wall_gets_out_gently(backend);
    water_lets_it_float(backend);
    pushes_wake_it_up(backend);
    wind_wakes_it_up(backend);
    the_same_calls_give_the_same_result(backend);
    what_makes_no_sense_is_refused(backend);
}

/// An upright box.
pub fn brush(min: Vec3, max: Vec3) -> Brush {
    let side = |normal: Vec3, distance: f32| (Plane { normal, distance }, PAINT);
    Brush::new(&[
        side(Vec3::X, max.x),
        side(Vec3::NEG_X, -min.x),
        side(Vec3::Y, max.y),
        side(Vec3::NEG_Y, -min.y),
        side(Vec3::Z, max.z),
        side(Vec3::NEG_Z, -min.z),
    ])
    .expect("a box is solid")
}

/// A closed room of 8 by 8 by 4 metres with thin walls, whose floor is at 0.
pub fn room() -> Map {
    let wall = |min: [f32; 3], max: [f32; 3]| brush(min.into(), max.into());
    Map {
        brushes: vec![
            wall([-4.1, -4.1, -0.1], [4.1, 4.1, 0.0]),
            wall([-4.1, -4.1, 4.0], [4.1, 4.1, 4.1]),
            wall([-4.1, -4.1, 0.0], [-4.0, 4.1, 4.0]),
            wall([4.0, -4.1, 0.0], [4.1, 4.1, 4.0]),
            wall([-4.0, -4.1, 0.0], [4.0, -4.0, 4.0]),
            wall([-4.0, 4.0, 0.0], [4.0, 4.1, 4.0]),
        ],
        ..Map::default()
    }
}

fn with_mover(mut map: Map, min: Vec3, max: Vec3) -> Map {
    map.movers.push(Mover {
        entity: 0,
        brushes: vec![brush(min, max)],
        shadows: Vec::new(),
    });
    map
}

/// A single box with this half size.
pub fn crate_at(position: Vec3, half: Vec3) -> Assembly {
    Assembly {
        parts: vec![Part {
            solids: vec![Solid::Box {
                half,
                place: Place::HOME,
            }],
            mass: 20.0,
            moving: Moving {
                place: Place::at(position),
                ..Moving::default()
            },
        }],
        ..Assembly::default()
    }
}

/// Someone who stands at a place, with 11 parts. Seen from above they are turned by `yaw`.
pub fn person(feet: Vec3, yaw: f32, velocity: Vec3) -> Assembly {
    let whole = Place {
        position: feet,
        turn: Quat::from_rotation_z(yaw),
    };
    // The lower or inner end of each, half its size, and its mass. The first is the pelvis.
    let parts: [([f32; 3], [f32; 3], f32); 11] = [
        ([0.0, 0.0, 1.0], [0.17, 0.11, 0.1], 12.0),
        ([0.0, 0.0, 1.3], [0.19, 0.12, 0.2], 25.0),
        ([0.0, 0.0, 1.65], [0.1, 0.11, 0.13], 5.0),
        ([0.36, 0.0, 1.43], [0.15, 0.05, 0.05], 2.5),
        ([0.65, 0.0, 1.43], [0.14, 0.045, 0.045], 2.0),
        ([-0.36, 0.0, 1.43], [0.15, 0.05, 0.05], 2.5),
        ([-0.65, 0.0, 1.43], [0.14, 0.045, 0.045], 2.0),
        ([0.1, 0.0, 0.69], [0.08, 0.08, 0.2], 8.0),
        ([0.1, 0.0, 0.25], [0.06, 0.07, 0.24], 5.0),
        ([-0.1, 0.0, 0.69], [0.08, 0.08, 0.2], 8.0),
        ([-0.1, 0.0, 0.25], [0.06, 0.07, 0.24], 5.0),
    ];
    let ball = |swing: f32, twist: f32| Limits::Ball { swing, twist };
    let knee = Limits::Hinge {
        least: 0.0,
        most: 2.3,
    };
    let elbow = Limits::Hinge {
        least: 0.0,
        most: 2.4,
    };
    let (up, down) = (
        Quat::from_rotation_y(-FRAC_PI_2),
        Quat::from_rotation_y(FRAC_PI_2),
    );
    let (left, right) = (Quat::IDENTITY, Quat::from_rotation_z(2.0 * FRAC_PI_2));
    let joints = [
        ([0, 1], [0.0, 0.0, 1.1], up, ball(0.5, 0.4)),
        ([1, 2], [0.0, 0.0, 1.5], up, ball(0.7, 0.9)),
        ([1, 3], [0.2, 0.0, 1.43], left, ball(1.3, 0.8)),
        (
            [3, 4],
            [0.51, 0.0, 1.43],
            Quat::from_rotation_y(FRAC_PI_2),
            elbow,
        ),
        ([1, 5], [-0.2, 0.0, 1.43], right, ball(1.3, 0.8)),
        (
            [5, 6],
            [-0.51, 0.0, 1.43],
            Quat::from_rotation_y(-FRAC_PI_2),
            elbow,
        ),
        ([0, 7], [0.1, 0.0, 0.9], down, ball(1.0, 0.4)),
        ([7, 8], [0.1, 0.0, 0.49], Quat::IDENTITY, knee),
        ([0, 9], [-0.1, 0.0, 0.9], down, ball(1.0, 0.4)),
        ([9, 10], [-0.1, 0.0, 0.49], Quat::IDENTITY, knee),
    ];
    let middle = |part: usize| Vec3::from(parts[part].0);
    let joints = joints.map(|(between, at, turn, limits)| Joint {
        parts: between,
        frames: between.map(|part| Place {
            position: Vec3::from(at) - middle(part),
            turn,
        }),
        limits,
    });
    let parts = parts.map(|(at, half, mass)| Part {
        solids: vec![Solid::Box {
            half: half.into(),
            place: Place::HOME,
        }],
        mass,
        moving: Moving {
            place: whole.then(Place::at(at.into())),
            velocity,
            spin: Vec3::ZERO,
        },
    });
    Assembly {
        parts: parts.into(),
        joints: joints.into(),
        mover: None,
    }
}

fn air(_: AssemblyId, _: Vec3) -> Around {
    Around {
        gain: GRAVITY,
        ..Around::default()
    }
}

fn run(rigid: &mut dyn Rigid, steps: usize) {
    for _ in 0..steps {
        rigid.step(SECONDS, &air);
    }
}

fn places(rigid: &dyn Rigid, id: AssemblyId) -> Vec<Place> {
    let parts = rigid.parts(id);
    assert!(
        parts.iter().all(|part| part.place.is_finite()
            && part.velocity.is_finite()
            && part.spin.is_finite())
    );
    parts.iter().map(|part| part.place).collect()
}

/// The corners of a part that is one box.
fn corners(part: &Part, place: Place) -> Vec<Vec3> {
    let [Solid::Box { half, place: inner }] = part.solids.as_slice() else {
        panic!("only single boxes");
    };
    let signs = [-1.0, 1.0];
    let all = signs.into_iter().flat_map(|x| {
        signs
            .into_iter()
            .flat_map(move |y| signs.into_iter().map(move |z| Vec3::new(x, y, z)))
    });
    let place = place.then(*inner);
    all.map(|sign| place.apply(*half * sign)).collect()
}

fn lowest(assembly: &Assembly, places: &[Place]) -> f32 {
    let parts = assembly.parts.iter().zip(places);
    let corners = parts.flat_map(|(part, place)| corners(part, *place));
    corners.map(|corner| corner.z).fold(f32::INFINITY, f32::min)
}

fn assert_in_room(assembly: &Assembly, places: &[Place], what: &str) {
    for (i, (part, place)) in assembly.parts.iter().zip(places).enumerate() {
        for corner in corners(part, *place) {
            let is_inside = corner.x.abs() < 4.0 + SUNK
                && corner.y.abs() < 4.0 + SUNK
                && (-SUNK..4.0 + SUNK).contains(&corner.z);
            assert!(is_inside, "{what}: part {i} has a corner at {corner}");
        }
    }
}

fn assert_together(assembly: &Assembly, places: &[Place], most: f32, what: &str) {
    for (i, joint) in assembly.joints.iter().enumerate() {
        let ends = [0, 1].map(|end| places[joint.parts[end]].apply(joint.frames[end].position));
        let apart = ends[0].distance(ends[1]);
        assert!(apart < most, "{what}: joint {i} is {apart} metres apart");
    }
}

/// It has come to rest, and nothing of it moves for 5 seconds.
fn assert_still(rigid: &mut dyn Rigid, id: AssemblyId, what: &str) {
    assert!(rigid.is_resting(id), "{what}: it has not come to rest");
    let before = places(rigid, id);
    for _ in 0..5 * 60 {
        rigid.step(SECONDS, &air);
        for (i, (a, b)) in before.iter().zip(places(rigid, id)).enumerate() {
            let moved = a.position.distance(b.position);
            let turned = a.turn.angle_between(b.turn);
            assert!(
                moved < STILL && turned < 0.01,
                "{what}: part {i} at rest moved by {moved} metres and {turned}"
            );
        }
    }
}

fn a_box_falls_and_lies_flat(backend: &Backend) {
    let mut rigid = (backend.create)(&room());
    let mut falling = crate_at(Vec3::new(0.0, 0.0, 2.0), Vec3::splat(0.3));
    falling.parts[0].moving.place.turn = Quat::from_rotation_x(0.5) * Quat::from_rotation_y(0.3);
    let id = rigid.add(&falling).unwrap();
    // Gravity alone: half of 20.32 for a quarter of a second.
    run(rigid.as_mut(), 15);
    let fallen = 2.0 - rigid.parts(id)[0].place.position.z;
    assert!((0.55..0.72).contains(&fallen), "fell {fallen} metres");
    run(rigid.as_mut(), SETTLED);
    let places = places(rigid.as_ref(), id);
    assert_in_room(&falling, &places, "a box");
    assert!((places[0].position.z - 0.3).abs() < SUNK, "{places:?}");
    assert_still(rigid.as_mut(), id, "a box");
}

fn a_tower_stands(backend: &Backend) {
    let mut rigid = (backend.create)(&room());
    let boxes: Vec<_> = (0..4)
        .map(|i| {
            let at = Vec3::new(0.02 * i as f32, 0.0, 0.25 + 0.505 * i as f32);
            rigid.add(&crate_at(at, Vec3::splat(0.25))).unwrap()
        })
        .collect();
    run(rigid.as_mut(), SETTLED);
    for (i, id) in boxes.iter().enumerate() {
        let at = places(rigid.as_ref(), *id)[0].position;
        let height = 0.25 + 0.5 * i as f32;
        assert!(
            (at.z - height).abs() < SUNK,
            "box {i} of a tower is at {at}"
        );
        assert!(
            (at.x - 0.02 * i as f32).abs() < 0.05,
            "box {i} slid to {at}"
        );
    }
    assert_still(rigid.as_mut(), boxes[3], "the top of a tower");
}

fn a_thrown_box_tumbles_and_stays_in_the_room(backend: &Backend) {
    for (i, direction) in [Vec3::X, Vec3::NEG_Y, Vec3::Z, Vec3::new(1.0, 1.0, 0.3)]
        .into_iter()
        .enumerate()
    {
        let mut rigid = (backend.create)(&room());
        let mut thrown = crate_at(Vec3::Z * 1.5, Vec3::new(0.05, 0.1, 0.15));
        thrown.parts[0].moving.velocity = direction.normalize() * 35.0;
        thrown.parts[0].moving.spin = Vec3::new(3.0, 11.0, -7.0);
        let id = rigid.add(&thrown).unwrap();
        for _ in 0..SETTLED {
            rigid.step(SECONDS, &air);
            let at = places(rigid.as_ref(), id)[0].position;
            assert!(
                at.abs().max_element() < 4.0,
                "throw {i} left the room: {at}"
            );
        }
        assert_in_room(&thrown, &places(rigid.as_ref(), id), "a thrown box");
        assert_still(rigid.as_mut(), id, "a thrown box");
    }
}

fn ragdolls_come_to_rest_without_shaking(backend: &Backend) {
    for i in 0..12 {
        let mut rigid = (backend.create)(&room());
        let yaw = i as f32 * 0.7;
        let speed = (i % 4) as f32 * 4.0;
        let velocity = Quat::from_rotation_z(i as f32 * 1.9) * Vec3::X * speed;
        let at = Vec3::new(i as f32 % 3.0 - 1.0, 0.0, 0.05 + 0.3 * (i % 3) as f32);
        let person = person(at, yaw, velocity);
        let id = rigid.add(&person).unwrap();
        let what = format!("ragdoll {i}");
        for _ in 0..SETTLED {
            rigid.step(SECONDS, &air);
            // While it hits the floor, a joint may give a little.
            assert_together(&person, &places(rigid.as_ref(), id), 3.0 * APART, &what);
        }
        let places = places(rigid.as_ref(), id);
        assert_in_room(&person, &places, &what);
        assert_together(&person, &places, APART, &what);
        assert!(places[0].position.z < 0.5, "{what} still stands");
        assert_still(rigid.as_mut(), id, &what);
    }
}

fn ragdolls_rest_on_steps_and_slopes(backend: &Backend) {
    let mut map = room();
    for i in 0..8 {
        let x = -2.0 + 0.3 * i as f32;
        let top = 0.2 * (8 - i) as f32;
        map.brushes
            .push(brush(Vec3::new(x, -3.0, 0.0), Vec3::new(x + 0.3, 0.0, top)));
    }
    // A slope of 20 degrees, which friction holds.
    let (sin, cos) = 20f32.to_radians().sin_cos();
    let side = |normal: Vec3, distance: f32| (Plane { normal, distance }, PAINT);
    let slope = Brush::new(&[
        side(Vec3::new(sin, 0.0, cos), 0.8 * cos),
        side(Vec3::X, 2.0),
        side(Vec3::NEG_X, 2.0),
        side(Vec3::Y, 3.0),
        side(Vec3::NEG_Y, -1.0),
        side(Vec3::NEG_Z, 0.0),
    ]);
    map.brushes.push(slope.unwrap());
    for (i, at) in [
        Vec3::new(-1.5, -1.5, 1.7),
        Vec3::new(-0.7, -1.5, 1.2),
        Vec3::new(-1.0, 2.0, 1.3),
        Vec3::new(0.5, 2.0, 0.7),
    ]
    .into_iter()
    .enumerate()
    {
        let mut rigid = (backend.create)(&map);
        let person = person(at, i as f32, Vec3::X * 2.0);
        let id = rigid.add(&person).unwrap();
        run(rigid.as_mut(), SETTLED);
        let what = format!("ragdoll {i} on steps and slopes");
        let places = places(rigid.as_ref(), id);
        assert_in_room(&person, &places, &what);
        assert_together(&person, &places, APART, &what);
        assert_still(rigid.as_mut(), id, &what);
    }
}

fn a_lift_carries_what_lies_on_it(backend: &Backend) {
    let map = with_mover(room(), Vec3::new(-1.5, -1.5, 0.0), Vec3::new(1.5, 1.5, 0.2));
    let mut rigid = (backend.create)(&map);
    let person = person(Vec3::Z * 0.25, 0.3, Vec3::ZERO);
    let id = rigid.add(&person).unwrap();
    let of = crate_at(Vec3::new(1.0, 1.0, 0.5), Vec3::splat(0.2));
    let other = rigid.add(&of).unwrap();
    run(rigid.as_mut(), SETTLED);
    assert!(rigid.is_resting(other));
    for tick in 1..=120 {
        rigid.move_mover(0, Pose::from(Vec3::Z * tick as f32 / 60.0));
        rigid.step(SECONDS, &air);
    }
    run(rigid.as_mut(), SETTLED);
    for (what, assembly, id) in [("a ragdoll", &person, id), ("a box", &of, other)] {
        let what = format!("{what} on a lift");
        let low = lowest(assembly, &places(rigid.as_ref(), id));
        assert!((low - 2.2).abs() < SUNK, "{what} is at {low}");
        assert_still(rigid.as_mut(), id, &what);
    }
    // The lift disappears below them.
    rigid.move_mover(0, Pose::GONE);
    run(rigid.as_mut(), SETTLED);
    let low = lowest(&person, &places(rigid.as_ref(), id));
    assert!(low.abs() < SUNK, "without its lift, a ragdoll is at {low}");
}

/// Squeezing someone in a door can't work out, but must do no harm.
fn a_closing_door_breaks_nothing(backend: &Backend) {
    let map = with_mover(room(), Vec3::new(-1.0, -1.0, 2.5), Vec3::new(1.0, 1.0, 2.7));
    let mut rigid = (backend.create)(&map);
    let person = person(Vec3::ZERO, 0.0, Vec3::ZERO);
    let id = rigid.add(&person).unwrap();
    run(rigid.as_mut(), SETTLED);
    assert_eq!(rigid.squeezed_by(id), None);
    let mut squeezes = false;
    for tick in 1..=150 {
        rigid.move_mover(0, Pose::from(Vec3::NEG_Z * tick as f32 / 60.0));
        rigid.step(SECONDS, &air);
        places(rigid.as_ref(), id);
        squeezes |= rigid.squeezed_by(id) == Some(0);
    }
    assert!(squeezes, "nobody can tell the door to stop");
    for tick in (0..150).rev() {
        rigid.move_mover(0, Pose::from(Vec3::NEG_Z * tick as f32 / 60.0));
        rigid.step(SECONDS, &air);
    }
    run(rigid.as_mut(), SETTLED);
    let places = places(rigid.as_ref(), id);
    assert_together(&person, &places, APART, "after a door");
    let middle = places[0].position;
    assert!(
        middle.abs().max_element() < 4.1,
        "a door threw it to {middle}"
    );
}

/// A box comes up through what stands on it, and not through the same thing later.
fn a_mover_to_pass_through_is_no_obstacle(backend: &Backend) {
    let map = with_mover(room(), Vec3::new(-1.0, -1.0, 1.0), Vec3::new(1.0, 1.0, 1.2));
    let mut rigid = (backend.create)(&map);
    let id = rigid
        .add(&crate_at(Vec3::new(0.0, 0.0, 2.0), Vec3::splat(0.25)))
        .unwrap();
    for (movers, height) in [(&[][..], 1.45), (&[0][..], 0.25)] {
        rigid.pass(id, movers);
        rigid.push(id, None, Vec3::Z);
        run(rigid.as_mut(), SETTLED);
        let z = places(rigid.as_ref(), id)[0].position.z;
        assert!((z - height).abs() < SUNK, "{z} is not {height}");
    }
}

/// The arms of someone who stands at a wall can be in it.
fn a_part_that_starts_inside_a_wall_gets_out_gently(backend: &Backend) {
    let mut rigid = (backend.create)(&room());
    let person = person(Vec3::new(3.6, 0.0, 0.02), 0.0, Vec3::ZERO);
    let id = rigid.add(&person).unwrap();
    for _ in 0..SETTLED {
        rigid.step(SECONDS, &air);
        let fastest = rigid
            .parts(id)
            .iter()
            .map(|p| p.velocity.length())
            .fold(0.0, f32::max);
        assert!(
            fastest < 12.0,
            "a wall threw it at {fastest} metres a second"
        );
    }
    let places = places(rigid.as_ref(), id);
    assert_together(&person, &places, APART, "from inside a wall");
    assert!(
        places.iter().all(|p| p.position.x < 4.0),
        "it is behind the wall: {places:?}"
    );
    assert_still(rigid.as_mut(), id, "from inside a wall");
}

fn water_lets_it_float(backend: &Backend) {
    let mut rigid = (backend.create)(&room());
    let id = rigid
        .add(&crate_at(Vec3::Z * 0.5, Vec3::splat(0.2)))
        .unwrap();
    let water = |_, at: Vec3| Around {
        gain: if at.z < 2.0 { -GRAVITY * 0.3 } else { GRAVITY },
        drag: if at.z < 2.0 { 3.0 } else { 0.0 },
        current: Vec3::X * 0.5,
    };
    for _ in 0..4 * 60 {
        rigid.step(SECONDS, &water);
    }
    let at = rigid.parts(id)[0].place.position;
    assert!((at.z - 2.0).abs() < 0.3, "it floats at {at}");
    assert!(at.x > 0.5, "the current left it at {at}");
}

fn pushes_wake_it_up(backend: &Backend) {
    let mut rigid = (backend.create)(&room());
    let person = person(Vec3::ZERO, 0.0, Vec3::ZERO);
    let id = rigid.add(&person).unwrap();
    run(rigid.as_mut(), SETTLED);
    assert!(rigid.is_resting(id));
    let before = places(rigid.as_ref(), id);
    rigid.push(id, None, Vec3::new(2.0, 0.0, 4.0));
    assert!(!rigid.is_resting(id));
    run(rigid.as_mut(), 10);
    let after = places(rigid.as_ref(), id);
    assert!(after[1].position.z > before[1].position.z + 0.2);
    run(rigid.as_mut(), SETTLED);
    // A blow at one part moves mostly that one, and turns it.
    let head = places(rigid.as_ref(), id)[2].position;
    rigid.push(
        id,
        Some((2, head + Vec3::Z * 0.1)),
        Vec3::new(0.0, 3.0, 2.0),
    );
    let parts = rigid.parts(id);
    assert!(parts[2].velocity.length() > 1.0 && parts[2].spin.length() > 0.5);
    run(rigid.as_mut(), SETTLED);
    assert_still(rigid.as_mut(), id, "after a blow");
    // As a saved game does.
    rigid.set_parts(
        id,
        &person.parts.iter().map(|p| p.moving).collect::<Vec<_>>(),
    );
    assert!(!rigid.is_resting(id));
    run(rigid.as_mut(), SETTLED);
    assert_still(rigid.as_mut(), id, "after it was put back");
}

fn wind_wakes_it_up(backend: &Backend) {
    let mut rigid = (backend.create)(&room());
    let id = rigid
        .add(&crate_at(Vec3::Z * 0.5, Vec3::splat(0.2)))
        .unwrap();
    run(rigid.as_mut(), SETTLED);
    assert!(rigid.is_resting(id));
    let wind = |id, at| Around {
        gain: air(id, at).gain + Vec3::X * 30.0,
        ..Around::default()
    };
    for _ in 0..30 {
        rigid.step(SECONDS, &wind);
    }
    assert!(!rigid.is_resting(id));
    assert!(rigid.parts(id)[0].place.position.x > 0.5);
    run(rigid.as_mut(), SETTLED);
    assert!(rigid.is_resting(id));
}

fn the_same_calls_give_the_same_result(backend: &Backend) {
    let play = || {
        let map = with_mover(room(), Vec3::new(1.0, -1.0, 0.0), Vec3::new(1.5, 1.0, 2.0));
        let mut rigid = (backend.create)(&map);
        let ids: Vec<_> = (0..6)
            .map(|i| {
                let at = Vec3::new(-2.0 + 0.5 * i as f32, 0.1, 0.3 * i as f32);
                let person = person(at, i as f32, Vec3::new(5.0, 1.0, 0.0));
                rigid.add(&person).unwrap()
            })
            .collect();
        for tick in 0..200 {
            rigid.move_mover(0, Pose::from(Vec3::X * (tick as f32 / 40.0).sin()));
            if tick == 50 {
                rigid.remove(ids[2]);
            }
            rigid.step(SECONDS, &air);
        }
        ids.iter()
            .flat_map(|id| rigid.parts(*id))
            .collect::<Vec<_>>()
    };
    let first = play();
    assert_eq!(first.len(), 5 * 11);
    assert!(first == play(), "the same calls gave something else");
}

fn what_makes_no_sense_is_refused(backend: &Backend) {
    let mut rigid = (backend.create)(&room());
    let good = person(Vec3::ZERO, 0.0, Vec3::ZERO);
    let change = |change: &dyn Fn(&mut Assembly)| {
        let mut bad = good.clone();
        change(&mut bad);
        bad
    };
    for bad in [
        Assembly::default(),
        change(&|a| a.parts[3].mass = 0.0),
        change(&|a| a.parts[3].moving.velocity.x = f32::NAN),
        change(&|a| a.parts[3].moving.place.turn = Quat::from_xyzw(0.0, 0.0, 0.0, 0.0)),
        change(&|a| a.parts[3].solids.clear()),
        change(&|a| a.joints[2].parts = [1, 11]),
        change(&|a| a.joints[2].parts = [1, 1]),
    ] {
        assert_eq!(rigid.add(&bad), None);
    }
    let unknown = AssemblyId(u32::MAX);
    rigid.remove(unknown);
    rigid.push(unknown, None, Vec3::X);
    rigid.set_parts(unknown, &[]);
    rigid.move_mover(7, Pose::HOME);
    assert!(rigid.parts(unknown).is_empty() && !rigid.is_resting(unknown));
    let first = rigid.add(&good).unwrap();
    rigid.remove(first);
    assert_ne!(rigid.add(&good), Some(first));
    run(rigid.as_mut(), 1);
}
