// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The hitboxes of the default player, `test-files/models/player.glb`.

use assets::{Assets, Clip, Embedded, Importers, Model, Offset, Playing, Shape};
use game_shared::Figure;
use glam::{Mat4, Vec2, Vec3, Vec3Swizzles, Vec4, vec3};
use hitboxes::{Body, BodyPart, Hit};
use rigid_api::{Around, Limits};
use std::f32::consts::{PI, TAU};

const PLAYER: &[u8] = include_bytes!("../../../test-files/models/player.glb");
const ANIMATIONS: [&str; 14] = [
    "idle",
    "walk",
    "run",
    "crouch_idle",
    "crouch_walk",
    "jump",
    "climb",
    "death",
    "carry",
    "hold",
    "fire",
    "swing",
    "throw",
    "reload",
];

fn assets(files: &'static [(&'static str, &'static [u8])]) -> Assets {
    let modules: [&dyn modules::Module; 2] = [&texture_png::PngModule, &model_gltf::GltfModule];
    let importers: Importers = modules::assemble(&modules).unwrap().take().unwrap();
    Assets::new(vec![Box::new(Embedded(files))], importers, None)
}

fn player() -> (std::sync::Arc<Model>, Body) {
    const BOXES: &[u8] = include_bytes!("../../../test-files/models/player.hitboxes.toml");
    let assets = assets(&[
        ("models/player.glb", PLAYER),
        ("models/player.hitboxes.toml", BOXES),
    ]);
    (
        animations::Look::load(&assets).model.unwrap(),
        Body::load(&assets),
    )
}

/// Not at the origin, and turned.
fn figure(name: &'static str, seconds: f32) -> Figure {
    Figure {
        position: vec3(5.0, -3.0, 2.0),
        yaw: 0.7,
        pitch: 0.0,
        ducked: name.starts_with("crouch"),
        animations: vec![Playing {
            clip: Clip {
                name,
                repeats: false,
            },
            seconds: seconds.into(),
            share: 1.0,
        }],
        acting: Vec::new(),
        item: None,
        limp: None,
    }
}

/// Every place of the model's surface that a renderer gets as a point, and the
/// middles of all edges.
fn surface(model: &Model, figure: &Figure) -> Vec<Vec3> {
    let skeleton = model.skeleton.as_ref().unwrap();
    let pose = skeleton.mixed_pose(&figure.animations);
    let bones = pose.matrices(skeleton);
    let mut found = Vec::new();
    for mesh in &model.meshes {
        let points = mesh.bent(&bones, &[]);
        let at = |i: u32| Vec3::from(points[i as usize].position);
        for [a, b, c] in &mesh.triangles {
            let [a, b, c] = [at(*a), at(*b), at(*c)];
            found.extend([a, b, c, (a + b) / 2.0, (b + c) / 2.0, (c + a) / 2.0]);
        }
    }
    let place = figure.place();
    found.iter().map(|at| place.transform_point3(*at)).collect()
}

fn times(model: &Model, name: &str) -> impl Iterator<Item = f32> + use<> {
    let skeleton = model.skeleton.as_ref().unwrap();
    let animation = skeleton.animations.iter().find(|a| a.name == name);
    let length = animation.expect(name).seconds();
    (0..=(length * 30.0).round() as usize).map(|frame| frame as f32 / 30.0)
}

/// How far a place is from the nearest hitbox.
fn outside(at: Vec3, body: &Body, places: &[(Mat4, Mat4)]) -> f32 {
    let away = body.hitboxes().iter().zip(places);
    let away = away.map(|(hitbox, (place, back))| {
        let inside = back.transform_point3(at).clamp(hitbox.min, hitbox.max);
        place.transform_point3(inside).distance(at)
    });
    away.fold(f32::INFINITY, f32::min)
}

#[test]
fn hitboxes_cover_the_visible_body_in_every_animation() {
    let (model, body) = player();
    for name in ANIMATIONS {
        let mut furthest = 0.0f32;
        let mut loose = 0.0f32;
        for seconds in times(&model, name) {
            let figure = figure(name, seconds);
            let places = body.places(&figure, None);
            let places: Vec<_> = places.iter().map(|p| (*p, p.inverse())).collect();
            let surface = surface(&model, &figure);
            for at in &surface {
                furthest = furthest.max(outside(*at, &body, &places));
            }
            for (hitbox, (place, _)) in body.hitboxes().iter().zip(&places) {
                for corner in 0..8 {
                    let side = |axis: usize| [hitbox.min, hitbox.max][corner >> axis & 1][axis];
                    let corner = place.transform_point3(vec3(side(0), side(1), side(2)));
                    let near = surface.iter().map(|at| at.distance(corner));
                    loose = loose.max(near.fold(f32::INFINITY, f32::min));
                }
            }
        }
        assert!(furthest < 0.01, "{name}: {furthest} m outside");
        assert!(loose < 0.15, "{name}: a corner is {loose} m from the body");
    }
}

/// What a player holds follows the hand, whatever they do.
#[test]
fn an_item_stays_in_the_hand_in_every_animation() {
    let (model, body) = player();
    let skeleton = model.skeleton.as_ref().unwrap();
    let hand = body
        .hitboxes()
        .iter()
        .position(|hitbox| skeleton.bones[usize::from(hitbox.bone)].name == "hand.R");
    let hand = hand.expect("the hand has a hitbox");
    let mut first = None;
    for name in ANIMATIONS {
        for seconds in times(&model, name) {
            let figure = figure(name, seconds);
            let pose = skeleton.mixed_pose(&figure.animations);
            let grip = figure.place() * pose.attachment(skeleton, "grip.R").unwrap();
            let places = body.places(&figure, None);
            let seen = places[hand].inverse() * grip;
            let hitbox = &body.hitboxes()[hand];
            let at = seen.w_axis.truncate();
            assert!(
                at.clamp(hitbox.min, hitbox.max).distance(at) < 0.01,
                "{name}: {at}"
            );
            let first = first.get_or_insert(seen);
            assert!(first.abs_diff_eq(seen, 1e-3), "{name} at {seconds}");
        }
    }
}

/// Straight at the front of a figure, `aside` to its left and this high.
fn shoot(body: &Body, figure: &Figure, aside: f32, height: f32) -> Option<Hit> {
    let ahead = Vec2::from_angle(figure.yaw).extend(0.0);
    let at = figure.position + ahead.cross(Vec3::NEG_Z) * aside + Vec3::Z * height;
    let hit = body.trace(figure, None, at + ahead * 20.0, at - ahead * 20.0)?;
    // On the way, and in front of the middle.
    let (middle, front) = (
        (hit.place - at).reject_from(ahead),
        (hit.place - at).dot(ahead),
    );
    assert!(
        middle.length() < 1e-4 && (-0.3..0.6).contains(&front),
        "{hit:?}"
    );
    assert!((hit.share * 40.0 - (20.0 - front)).abs() < 1e-3);
    Some(hit)
}

#[test]
fn shots_hit_the_part_that_they_seem_to_hit() {
    let (_, body) = player();
    let stands = figure("idle", 0.0);
    let part = |aside, height| shoot(&body, &stands, aside, height).map(|hit| hit.part);
    assert_eq!(part(0.0, 1.7), Some(BodyPart::Head));
    assert_eq!(part(0.0, 1.35), Some(BodyPart::Chest));
    assert_eq!(part(0.0, 1.05), Some(BodyPart::Stomach));
    for side in [1.0, -1.0] {
        assert_eq!(part(0.1 * side, 0.4), Some(BodyPart::Legs));
        assert_eq!(part(0.26 * side, 1.2), Some(BodyPart::Arms));
        assert_eq!(part(0.3 * side, 1.7), None);
    }
    assert_eq!(part(0.0, 1.9), None);
    // The head of someone who ducks is lower.
    let ducks = figure("crouch_idle", 0.0);
    assert_eq!(shoot(&body, &ducks, 0.0, 1.7), None);

    let head = stands.position + Vec3::Z * 1.7;
    let inside = body.trace(&stands, None, head, head + Vec3::X).unwrap();
    assert_eq!((inside.part, inside.share), (BodyPart::Head, 0.0));
    // It ends before it gets there, or goes the other way.
    let far = head + Vec3::X * 5.0;
    assert_eq!(body.trace(&stands, None, far, far - Vec3::X * 4.0), None);
    assert_eq!(body.trace(&stands, None, far, far + Vec3::X * 9.0), None);
    for bad in [f32::NAN, f32::INFINITY] {
        assert_eq!(body.trace(&stands, None, Vec3::splat(bad), head), None);
        assert_eq!(body.trace(&stands, None, head, Vec3::splat(bad)), None);
    }
}

#[test]
fn a_box_without_a_size_is_never_hit() {
    let (model, _) = player();
    let mut model = Model::clone(&model);
    for point in model.meshes.iter_mut().flat_map(|mesh| &mut mesh.points) {
        point.position = point.position.map(|n| n + 10.0);
    }
    // Allowed, but the corners of the boxes are no numbers.
    let huge = Vec3::MAX.extend(0.0);
    let huge = Mat4::from_cols(huge, -huge, Vec4::ZERO, Vec4::W);
    for bone in &mut model.skeleton.as_mut().unwrap().bones {
        bone.to_bone = huge;
    }
    let body = Body::new(&model);
    assert_eq!(shoot(&body, &figure("idle", 0.0), 0.0, 1.7), None);
}

#[test]
fn players_without_a_model_can_be_hit_as_well() {
    let body = Body::load(&assets(&[]));
    assert_eq!(body, Body::default());
    let mut simple = figure("idle", 0.0);
    let part = |figure: &Figure, height| shoot(&body, figure, 0.0, height).map(|hit| hit.part);
    assert_eq!(part(&simple, 1.6), Some(BodyPart::Head));
    assert_eq!(part(&simple, 0.5), Some(BodyPart::Legs));
    simple.ducked = true;
    assert_eq!(part(&simple, 1.6), None);
}

#[test]
fn a_text_file_changes_hitboxes() {
    let (_, found) = player();
    let mut body = found.clone();
    let file = b"[head]\nmin = [-0.1, -0.1, -0.1]\nmax = [0.1, 1.5, 0.1]\n
        [\"hand.L\"]\nskip = true\n[pelvis]\npart = \"legs\"
        [\"toe.R\"]\npart = \"legs\"\nmin = [0, 0, 0]\nmax = [0.1, 0.1, 0.1]";
    body.change(file).unwrap();
    // One is gone, and one is new.
    assert_eq!(body.hitboxes().len(), found.hitboxes().len());
    let large = |hitbox: &&hitboxes::Hitbox| hitbox.max.y == 1.5;
    let head = body.hitboxes().iter().find(large).unwrap();
    assert_eq!((head.part, head.min), (BodyPart::Head, Vec3::splat(-0.1)));
    let stands = figure("idle", 0.0);
    let part = |body| shoot(body, &stands, 0.0, 0.9).map(|hit| hit.part);
    assert_eq!(part(&found), Some(BodyPart::Stomach));
    assert_eq!(part(&body), Some(BodyPart::Legs));

    for (file, expected) in [
        ("[tail]\nskip = true", "no bone \"tail\""),
        ("[\"\\u0000\"]\nskip = true", "no bone \"\\0\""),
        ("[head]", "set part"),
        ("[head]\nskip = true\npart = \"head\"", "nothing else"),
        ("[head]\nmin = [0, 0, 0]", "only work together"),
        ("[head]\nmin = [0, 0, 0]\nmax = [1, 0, 1]", "less than"),
        ("[head]\nmin = [nan, 0, 0]\nmax = [1, 1, 1]", "1000"),
        ("[head]\npart = \"tail\"", "tail"),
        ("[head]\nsize = 1", "size"),
        ("[\"toe.R\"]\npart = \"legs\"", "no hitbox to change"),
        ("head", "="),
    ] {
        let mut same = found.clone();
        let error = same.change(file.as_bytes()).unwrap_err();
        assert!(error.message.contains(expected), "{file}: {error}");
        assert!(!error.message.contains('\0'));
        assert_eq!(same, found);
    }
}

#[test]
fn the_file_beside_the_model_is_read() {
    const NO_HEAD: &[u8] = b"[head]\nskip = true";
    let hits_head = |files| {
        let body = Body::load(&assets(files));
        shoot(&body, &figure("idle", 0.0), 0.0, 1.75).is_some()
    };
    assert!(!hits_head(&[
        ("models/player.glb", PLAYER),
        ("models/player.hitboxes.toml", NO_HEAD),
    ]));
    // A mistake changes nothing.
    assert!(hits_head(&[
        ("models/player.glb", PLAYER),
        ("models/player.hitboxes.toml", b"[head]\nskip = 7"),
    ]));
}

/// Half of a shape shows at rest, which makes everything wider.
#[test]
fn boxes_fit_the_shapes_that_show_at_rest() {
    let (model, _) = player();
    let (mut model, mut wide) = (Model::clone(&model), Model::clone(&model));
    model.skeleton.as_mut().unwrap().shapes = vec![Shape {
        name: "wide".into(),
        rest: 0.5,
    }];
    for (mesh, wide) in model.meshes.iter_mut().zip(&mut wide.meshes) {
        let points = mesh.points.iter().zip(0..);
        let offsets = points.map(|(at, point)| Offset {
            point,
            position: [at.position[0], 0.0, 0.0],
            normal: [0.0; 3],
        });
        mesh.shapes = vec![offsets.collect()];
        wide.points.iter_mut().for_each(|p| p.position[0] *= 1.5);
    }
    let (found, expected) = (Body::new(&model), Body::new(&wide));
    assert_eq!(found.hitboxes().len(), expected.hitboxes().len());
    for (found, expected) in found.hitboxes().iter().zip(expected.hitboxes()) {
        assert!(found.min.distance(expected.min) < 1e-5);
        assert!(found.max.distance(expected.max) < 1e-5);
    }
}

#[test]
fn the_default_player_becomes_a_ragdoll_of_a_person() {
    let (model, body) = player();
    let skeleton = model.skeleton.as_ref().unwrap();
    for name in ["idle", "run", "crouch_walk", "jump", "climb", "death"] {
        for seconds in times(&model, name) {
            let figure = figure(name, seconds);
            let assembly = body.assembly(&figure, None, Vec3::ZERO).unwrap();
            assert_eq!(assembly.parts.len(), body.hitboxes().len());
            let weight: f32 = assembly.parts.iter().map(|part| part.mass).sum();
            assert!((weight - 75.0).abs() < 2.0, "{weight} kg");
            let places: Vec<_> = assembly.parts.iter().map(|p| p.moving.place).collect();
            let limp = body.limp(&places).unwrap();
            for joint in &assembly.joints {
                let [a, b] = [0, 1].map(|i| places[joint.parts[i]].then(joint.frames[i]));
                assert!(a.position.distance(b.position) < 1e-4);
                let Limits::Hinge { least, most } = joint.limits else {
                    continue;
                };
                // Knees and elbows only bend as the animations bend them.
                let bone = &skeleton.bones[usize::from(limp.bones[joint.parts[1]].0)].name;
                let (axis, angle) = (a.turn.inverse() * b.turn).to_axis_angle();
                let bend = (angle * axis.x + PI).rem_euclid(TAU) - PI;
                let off = angle.sin() * axis.yz().length();
                assert!(off.abs() < 0.01, "{name}: {bone} turns aside by {off}");
                let range = least - 0.02..most + 0.15;
                assert!(range.contains(&bend), "{name}: {bone} bends by {bend}");
            }
        }
    }
}

/// Arms are then far beyond what their joints allow, and some parts begin in the wall.
#[test]
fn the_default_player_falls_from_any_pose_without_coming_apart() {
    let (_, body) = player();
    let air = |_: rigid_api::AssemblyId, _: Vec3| Around {
        gain: Vec3::NEG_Z * 20.32,
        ..Around::default()
    };
    for name in [
        "hold",
        "carry",
        "throw",
        "crouch_idle",
        "run",
        "jump",
        "climb",
    ] {
        for side in 0..6 {
            let mut rigid = (rigid_small::BACKEND.create)(&rigid_checks::room());
            let way = Vec2::from_angle(side as f32).extend(0.0);
            let fast = if name == "run" { 8.0 } else { 0.0 };
            let figure = Figure {
                // The wall is 11 centimetres from where their box could be.
                position: vec3(3.7, 0.0, 0.0),
                yaw: side as f32,
                ..figure(name, side as f32 * 0.13)
            };
            let assembly = body.assembly(&figure, None, way * fast).unwrap();
            let id = rigid.add(&assembly).unwrap();
            let mut ticks = 0;
            while !rigid.is_resting(id) {
                rigid.step(1.0 / 60.0, &air);
                ticks += 1;
                assert!(ticks < 600, "{name} {side} never rests");
                let parts = rigid.parts(id);
                for joint in &assembly.joints {
                    let ends =
                        [0, 1].map(|i| parts[joint.parts[i]].place.apply(joint.frames[i].position));
                    let apart = ends[0].distance(ends[1]);
                    assert!(apart < 0.12, "{name} {side}: {apart} m apart at {ticks}");
                }
            }
            for part in rigid.parts(id) {
                let at = part.place.position;
                let is_inside = at.xy().abs().max_element() < 4.0 && at.z > 0.0;
                assert!(is_inside, "{name} {side}: {at}");
            }
        }
    }
}
