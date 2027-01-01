// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use glam::{Quat, Vec3};
use map_api::Mover;
use physics_api::Pose;
use rigid_api::{Around, Assembly, AssemblyId, Place, Rigid, Solid};
use rigid_checks::{brush, crate_at, person, room};
use rigid_small::BACKEND;

#[test]
fn it_does_what_every_implementation_has_to_do() {
    rigid_checks::check(&BACKEND);
}

fn run(rigid: &mut dyn Rigid, steps: usize) {
    let air = |_, _: Vec3| Around {
        gain: Vec3::NEG_Z * 20.32,
        ..Around::default()
    };
    for _ in 0..steps {
        rigid.step(1.0 / 60.0, &air);
    }
}

fn place(rigid: &dyn Rigid, id: AssemblyId) -> Place {
    rigid.parts(id)[0].place
}

#[test]
fn what_lies_on_something_falls_when_that_is_removed() {
    let mut rigid = (BACKEND.create)(&room());
    let [low, high] = [0.3, 0.9].map(|z| {
        let at = Vec3::Z * z;
        rigid.add(&crate_at(at, Vec3::splat(0.3))).unwrap()
    });
    let far = rigid.add(&crate_at(Vec3::new(3.0, 3.0, 0.3), Vec3::splat(0.3)));
    run(rigid.as_mut(), 240);
    assert!(rigid.is_resting(low) && rigid.is_resting(high));
    rigid.remove(low);
    assert!(!rigid.is_resting(high));
    assert!(rigid.is_resting(far.unwrap()), "it touches neither");
    run(rigid.as_mut(), 240);
    assert!((place(rigid.as_ref(), high).position.z - 0.3).abs() < 0.01);
}

#[test]
fn what_falls_on_a_resting_heap_wakes_it() {
    let mut rigid = (BACKEND.create)(&room());
    let low = rigid.add(&person(Vec3::ZERO, 0.0, Vec3::ZERO)).unwrap();
    run(rigid.as_mut(), 480);
    assert!(rigid.is_resting(low));
    let middle = place(rigid.as_ref(), low).position;
    let falling = crate_at(middle + Vec3::Z * 1.5, Vec3::splat(0.2));
    let high = rigid.add(&falling).unwrap();
    run(rigid.as_mut(), 30);
    assert!(!rigid.is_resting(low));
    run(rigid.as_mut(), 600);
    assert!(rigid.is_resting(low) && rigid.is_resting(high));
}

/// A wedge, of two hulls that are one part: its weight is where that of the whole is.
#[test]
fn a_part_of_several_hulls_lies_on_its_heavy_side() {
    let mut rigid = (BACKEND.create)(&room());
    let wedge = |x: f32| {
        let corners = [[0.0, 0.0], [0.4, 0.0], [0.0, 0.4]];
        let all = corners.map(|[y, z]| [Vec3::new(x, y, z), Vec3::new(x + 0.3, y, z)]);
        Solid::Hull(all.into_iter().flatten().collect())
    };
    let mut assembly = crate_at(Vec3::Z * 0.5, Vec3::ONE);
    assembly.parts[0].solids = vec![wedge(-0.3), wedge(0.0)];
    assembly.parts[0].moving.place.turn = Quat::from_rotation_x(0.3);
    let id = rigid.add(&assembly).unwrap();
    run(rigid.as_mut(), 300);
    assert!(rigid.is_resting(id));
    let place = place(rigid.as_ref(), id);
    assert!(place.position.z.abs() < 0.01, "{place:?}");
    assert!((place.turn * Vec3::Z).z > 0.999, "{place:?}");
}

#[test]
fn a_turning_platform_takes_along_what_lies_on_it() {
    let mut map = room();
    map.movers.push(Mover {
        entity: 0,
        brushes: vec![brush(Vec3::new(-2.0, -2.0, 0.0), Vec3::new(2.0, 2.0, 0.2))],
        shadows: Vec::new(),
    });
    let mut rigid = (BACKEND.create)(&map);
    let half = Vec3::splat(0.2);
    let id = rigid
        .add(&crate_at(Vec3::new(1.0, 0.0, 0.4), half))
        .unwrap();
    run(rigid.as_mut(), 120);
    let turn = |tick: usize| Quat::from_rotation_z(tick as f32 / 120.0);
    for tick in 1..=240 {
        rigid.move_mover(0, Pose::new(Vec3::ZERO, turn(tick), Vec3::ZERO).unwrap());
        run(rigid.as_mut(), 1);
    }
    run(rigid.as_mut(), 120);
    let place = place(rigid.as_ref(), id);
    let wanted = turn(240) * Vec3::X + Vec3::Z * 0.4;
    assert!(place.position.distance(wanted) < 0.05, "{place:?}");
    assert!(place.turn.angle_between(turn(240)) < 0.05, "{place:?}");
}

/// At every speed and from every side, against walls as thin as 10 centimetres.
#[test]
fn nothing_leaves_a_room_however_fast_it_is() {
    for i in 0..60 {
        let mut rigid = (BACKEND.create)(&room());
        let n = |k: usize| ((i * 7919 + k * 104_729) % 1000) as f32 / 500.0 - 1.0;
        let velocity = Vec3::new(n(1), n(2), n(3)).normalize() * (10.0 + 0.5 * i as f32);
        let assembly: Assembly = match i % 2 {
            0 => person(Vec3::Z, n(4) * 3.0, velocity),
            _ => {
                let mut thrown = crate_at(Vec3::Z * 2.0, Vec3::new(0.02, 0.1, 0.2));
                thrown.parts[0].moving.velocity = velocity;
                thrown.parts[0].moving.spin = Vec3::new(n(5), n(6), n(7)) * 30.0;
                thrown
            }
        };
        let id = rigid.add(&assembly).unwrap();
        run(rigid.as_mut(), 480);
        for (part, moving) in rigid.parts(id).iter().enumerate() {
            let at = moving.place.position;
            let is_inside = at.truncate().abs().max_element() < 4.0 && (0.0..4.0).contains(&at.z);
            assert!(is_inside, "throw {i}: part {part} is at {at}");
        }
    }
}
