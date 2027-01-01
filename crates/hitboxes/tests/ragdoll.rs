// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Hitboxes that become the parts of a ragdoll, and what the ragdoll does to them.

use std::sync::Arc;

use assets::{
    Animation, Asset, Bone, Clip, Model, Playing, Skeleton, Skin, Track, Transform, Values,
};
use game_shared::{Figure, Limp, split};
use glam::{Mat4, Quat, Vec3, vec3};
use hitboxes::{Body, BodyPart};
use rigid_api::{Limits, MAX_PARTS, Place, Solid};

/// The leg comes before the hip that it hangs on, because its name does. The foot has no
/// box, and the arm hangs on no bone with a box.
const BOXES: &str = r#"
    [root]
    skip = true
    [a_leg]
    part = "legs"
    min = [-0.1, -0.1, -0.5]
    max = [0.1, 0.1, 0]
    joint = { bend = [-10, 90], around = "-x" }
    [hip]
    part = "stomach"
    min = [-0.2, -0.1, -0.1]
    max = [0.2, 0.1, 0.5]
    [toe]
    part = "legs"
    min = [-0.05, -0.2, -0.05]
    max = [0.05, 0, 0.05]
    joint = { swing = 30 }
    [arm]
    part = "arms"
    min = [0, -0.05, -0.05]
    max = [0.6, 0.05, 0.05]
"#;
const PARTS: [&str; 4] = ["a_leg", "arm", "hip", "toe"];

fn skeleton() -> Skeleton {
    let bone = |name: &str, parent, position, scale: f32| Bone {
        name: name.into(),
        parent,
        rest: Transform {
            position,
            rotation: Quat::from_rotation_z(0.2),
            scale: Vec3::splat(scale),
        },
        to_bone: Mat4::IDENTITY,
    };
    let turn = |bone, axis| Track {
        bone,
        step: false,
        times: vec![0.0, 1.0],
        values: Values::Rotation(vec![Quat::IDENTITY, Quat::from_axis_angle(axis, 1.0)]),
    };
    Skeleton {
        bones: vec![
            bone("root", None, Vec3::ZERO, 1.0),
            bone("hip", Some(0), Vec3::Z, 0.5),
            bone("a_leg", Some(1), vec3(0.2, 0.0, -0.2), 2.0),
            bone("foot", Some(2), vec3(0.0, 0.0, -0.5), 1.0),
            bone("toe", Some(3), vec3(0.0, -0.1, 0.0), 1.0),
            bone("arm", Some(0), vec3(0.2, 0.0, 1.5), 1.0),
        ],
        animations: vec![Animation {
            name: "kick".into(),
            repeats: false,
            events: Vec::new(),
            tracks: vec![turn(1, Vec3::Z), turn(2, Vec3::NEG_X), turn(5, Vec3::Y)],
            shapes: Vec::new(),
            looks: Vec::new(),
        }],
        ..Skeleton::still()
    }
}

fn body() -> Body {
    body_of(skeleton(), BOXES)
}

fn body_of(skeleton: Skeleton, boxes: &str) -> Body {
    let mut model = Model::placeholder();
    for mesh in &mut model.meshes {
        mesh.skins = vec![Skin::one(0); mesh.points.len()];
    }
    model.skeleton = Some(skeleton);
    let mut body = Body::new(&model);
    body.change(boxes.as_bytes()).unwrap();
    body
}

fn kicking() -> Figure {
    Figure {
        position: vec3(5.0, -3.0, 2.0),
        yaw: 0.7,
        pitch: 0.3,
        ducked: false,
        animations: vec![Playing {
            clip: Clip {
                name: "kick",
                repeats: false,
            },
            seconds: 0.8,
            share: 1.0,
        }],
        acting: Vec::new(),
        item: None,
        limp: None,
    }
}

/// Where the corners of all boxes are in the world.
fn corners(body: &Body, figure: &Figure) -> Vec<Vec3> {
    let places = body.places(figure, None);
    let boxes = body.hitboxes().iter().zip(&places);
    let corners = boxes.flat_map(|(hitbox, place)| {
        [hitbox.min, hitbox.max].map(|corner| place.transform_point3(corner))
    });
    corners.collect()
}

fn assert_near(a: &[Vec3], b: &[Vec3]) {
    assert_eq!(a.len(), b.len());
    for (a, b) in a.iter().zip(b) {
        assert!(a.distance(*b) < 0.001, "{a} {b}");
    }
}

fn limp(figure: &Figure, limp: Limp) -> Figure {
    Figure {
        limp: Some(Arc::new(limp)),
        ..figure.clone()
    }
}

#[test]
fn parts_are_exactly_where_their_bones_are() {
    let (body, figure, skeleton) = (body(), kicking(), skeleton());
    let speed = vec3(1.0, 2.0, 3.0);
    let assembly = body.assembly(&figure, None, speed).unwrap();
    assert!(assembly.is_possible());
    assert_eq!(assembly.parts.len(), body.part_count());
    let bones = figure
        .pose(body.animations(), &skeleton, None)
        .places(&skeleton);
    for (part, name) in assembly.parts.iter().zip(PARTS) {
        let bone = skeleton.bones.iter().position(|bone| bone.name == name);
        let (place, _) = split(figure.place() * bones[bone.unwrap()]);
        assert!(part.moving.place.position.distance(place.position) < 1e-4);
        assert!(part.moving.place.turn.angle_between(place.turn) < 1e-3);
        assert_eq!(
            (part.moving.velocity, part.moving.spin),
            (speed, Vec3::ZERO)
        );
    }
    // The scale of the hip is in its box.
    let Solid::Box { half, .. } = assembly.parts[2].solids[0] else {
        panic!("its bone has no shear");
    };
    assert!((half.z - 0.15).abs() < 1e-4 && half.x < 0.1);
}

#[test]
fn joints_hold_where_bones_meet_and_reach_every_part() {
    let assembly = body().assembly(&kicking(), None, Vec3::ZERO).unwrap();
    let joints: Vec<_> = assembly.joints.iter().map(|joint| joint.parts).collect();
    // Hanging on the first part: the hip above it, the arm with nothing above it, and the toe
    // without the foot.
    assert_eq!(joints, [[0, 1], [0, 2], [0, 3]]);
    for joint in &assembly.joints {
        let [a, b] = [0, 1].map(|i| {
            let place = assembly.parts[joint.parts[i]].moving.place;
            place.apply(joint.frames[i].position)
        });
        // The animation moved the arm by itself, because it hangs on another bone.
        assert!(a.distance(b) < 1e-4 || joint.parts == [0, 1], "{joint:?}");
    }
    // A hinge that was given from the hip to the leg bends the same way from the leg.
    let Limits::Hinge { least, most } = assembly.joints[1].limits else {
        panic!("{:?}", assembly.joints[1]);
    };
    assert!((least.to_degrees() + 90.0).abs() < 0.01 && (most.to_degrees() - 10.0).abs() < 0.01);
    let Limits::Ball { swing, twist } = assembly.joints[2].limits else {
        panic!("{:?}", assembly.joints[2]);
    };
    assert!((swing.to_degrees() - 30.0).abs() < 0.01 && (twist.to_degrees() - 20.0).abs() < 0.01);
    for joint in &assembly.joints {
        let [a, b] = joint.parts.map(|part| assembly.parts[part].mass);
        assert!(a / b < 8.01 && b / a < 8.01);
    }
}

#[test]
fn a_hinge_turns_in_the_direction_that_the_file_says() {
    let (body, figure) = (body(), kicking());
    let assembly = body.assembly(&figure, None, Vec3::ZERO).unwrap();
    // The leg turned by 0.8 around -X, and its rest was 0.2 around Z.
    let joint = assembly.joints[1];
    let [leg, hip] = [0, 1].map(|i| {
        let place = assembly.parts[joint.parts[i]].moving.place;
        place.then(joint.frames[i]).turn
    });
    let from_hip = hip.inverse() * leg;
    let (axis, angle) = from_hip.to_axis_angle();
    assert!((angle * axis.x - 0.8).abs() < 0.1, "{axis} {angle}");
}

#[test]
fn a_ragdoll_that_has_not_moved_looks_as_before() {
    let (body, figure) = (body(), kicking());
    let assembly = body.assembly(&figure, None, Vec3::ZERO).unwrap();
    let parts: Vec<Place> = assembly.parts.iter().map(|p| p.moving.place).collect();
    let figure_now = limp(&figure, body.limp(&parts).unwrap());
    assert_near(&corners(&body, &figure_now), &corners(&body, &figure));
    // It can become one again from there.
    let again = body.assembly(&figure_now, None, Vec3::ZERO).unwrap();
    for (a, b) in again.parts.iter().zip(&parts) {
        assert!(a.moving.place.position.distance(b.position) < 1e-3);
    }
}

#[test]
fn the_turns_of_all_parts_say_where_they_are() {
    let body = body();
    let assembly = body.assembly(&kicking(), None, Vec3::ZERO).unwrap();
    // All parts turn in their own way, while the joints hold.
    let mut parts: Vec<Place> = (0..4)
        .map(|i| Place {
            position: vec3(50.0, -20.0, 3.0),
            turn: Quat::from_rotation_y(i as f32) * Quat::from_rotation_x(1.0),
        })
        .collect();
    for joint in &assembly.joints {
        let [a, b] = joint.parts;
        let at = parts[a].apply(joint.frames[0].position);
        parts[b].position = at - parts[b].turn * joint.frames[1].position;
    }
    let turns: Vec<Quat> = parts.iter().map(|part| part.turn).collect();
    let full = body.limp(&parts).unwrap();
    let short = body.limp_from_turns(parts[0].position, &turns).unwrap();
    assert!(full.position.distance(short.position) < 1e-4);
    let [full, short] = [full, short].map(|limp| self::limp(&kicking(), limp));
    assert_near(&corners(&body, &short), &corners(&body, &full));

    assert_eq!(body.limp(&parts[1..]), None);
    assert_eq!(body.limp_from_turns(Vec3::ZERO, &turns[1..]), None);
    assert_eq!(body.limp_from_turns(Vec3::NAN, &turns), None);
    assert_eq!(body.limp(&[]), None);
}

#[test]
fn a_ragdoll_is_hit_where_it_lies() {
    // Without a model, all of it is one part. It lies on its back, far from where it stood.
    let (body, standing) = (Body::default(), kicking());
    let lies = Place {
        position: vec3(20.0, 0.0, 0.2),
        turn: Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
    };
    let ducked = Figure {
        ducked: true,
        ..limp(&standing, body.limp(&[lies]).unwrap())
    };
    let down = |x, y| {
        let at = vec3(x, y, 5.0);
        let hit = body.trace(&ducked, None, at, at - Vec3::Z * 10.0);
        hit.map(|hit| hit.part)
    };
    assert_eq!(down(20.0, 0.4), Some(BodyPart::Legs));
    assert_eq!(down(20.0, 1.6), Some(BodyPart::Head));
    assert_eq!(down(20.0, -0.1), None);
    assert_eq!(down(standing.position.x, standing.position.y), None);
    let (min, max) = ducked.around();
    for corner in corners(&body, &ducked) {
        assert!(corner.cmpge(min).all() && corner.cmple(max).all());
    }
}

#[test]
fn a_model_with_more_boxes_than_parts_keeps_the_largest() {
    let mut long = Skeleton::still();
    let mut boxes = String::from("[\"(still)\"]\nskip = true\n");
    for i in 1..50u8 {
        long.bones.push(Bone {
            name: format!("b{i:02}"),
            parent: Some(i - 1),
            rest: Transform {
                position: Vec3::Z * 0.1,
                ..Transform::NONE
            },
            to_bone: Mat4::IDENTITY,
        });
        let size = if i % 2 == 0 {
            0.1
        } else {
            0.2 + f32::from(i) * 0.001
        };
        boxes += &format!(
            "[b{i:02}]\npart = \"chest\"\nmin = [0, 0, 0]\nmax = [{size}, {size}, {size}]\n"
        );
    }
    let body = body_of(long, &boxes);
    assert_eq!((body.hitboxes().len(), body.part_count()), (49, MAX_PARTS));
    let assembly = body.assembly(&kicking(), None, Vec3::ZERO).unwrap();
    assert!(assembly.is_possible() && assembly.joints.len() == MAX_PARTS - 1);
}

#[test]
fn mistakes_in_joints_are_explained() {
    let found = body();
    for (joint, expected) in [
        ("{}", "set swing and twist, or bend and around"),
        ("{ swing = 200 }", "0 to 180"),
        ("{ bend = [0, 90] }", "only work together"),
        ("{ around = \"x\" }", "only work together"),
        ("{ swing = 1, around = \"x\" }", "either"),
        ("{ bend = [90, 0], around = \"x\" }", "first number of bend"),
        ("{ bend = [0, 190], around = \"x\" }", "-180 to 180"),
        ("{ bend = [0, 90], around = \"up\" }", "three numbers"),
        ("{ bend = [0, 90], around = [0, 0, 0] }", "three numbers"),
        ("{ bend = [0, 90], around = [1, 0] }", "three numbers"),
        ("{ bend = [0, 90], around = [1, 0, 0, 0] }", "three numbers"),
        ("{ stiff = true }", "stiff"),
    ] {
        let mut same = found.clone();
        let file = format!("[a_leg]\njoint = {joint}");
        let error = same.change(file.as_bytes()).unwrap_err();
        assert!(error.message.contains(expected), "{file}: {error}");
        assert_eq!(same, found);
    }
    for (file, expected) in [
        ("[hip]\njoint = { swing = 1 }", "\"hip\" hangs on no other"),
        ("[foot]\njoint = { swing = 1 }", "no hitbox to change"),
        ("[toe]\nskip = true\njoint = { swing = 1 }", "nothing else"),
    ] {
        let error = found.clone().change(file.as_bytes()).unwrap_err();
        assert!(error.message.contains(expected), "{file}: {error}");
    }
    let mut body = found.clone();
    let joint = b"[a_leg]\njoint = { bend = [0, 90], around = [0, 2, 0] }";
    body.change(joint).unwrap();
    assert_ne!(body, found);
}
