// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The default player looks at what moves around it, and stands on uneven ground.

use animations::{Acting, Adjustments, AnimationSet, Ground, Situation, Surface};
use assets::{Clip, Importers, Playing, Skeleton};
use body_poses::BodyPosesModule;
use glam::{Mat4, Quat, Vec3};
use std::f32::consts::PI;

const FILE: &[u8] = include_bytes!("../../../test-files/models/player.animations.toml");

fn skeleton() -> Skeleton {
    let modules: [&dyn modules::Module; 2] = [&texture_png::PngModule, &BodyPosesModule];
    let importers: Importers = modules::assemble(&modules).unwrap().take().unwrap();
    let file = include_bytes!("../../../test-files/models/player.glb");
    let model = model_gltf::import(file, &importers).unwrap();
    model.skeleton.unwrap()
}

fn known() -> Adjustments {
    let mut known = Adjustments::default();
    for adjustment in body_poses::ADJUSTMENTS {
        known.add(adjustment).unwrap();
    }
    known
}

struct Player {
    skeleton: Skeleton,
    set: AnimationSet,
}

impl Player {
    fn new() -> Self {
        let skeleton = skeleton();
        let mut set = AnimationSet::default();
        set.change(FILE).unwrap();
        assert_eq!(set.fit(&skeleton), [""; 0]);
        assert_eq!(set.fit_adjustments(&skeleton, &known()), [""; 0]);
        Self { skeleton, set }
    }

    fn bone(&self, name: &str) -> usize {
        let mut bones = self.skeleton.bones.iter();
        bones.position(|bone| bone.name == name).unwrap()
    }

    fn places(&self, playing: &[Playing], acting: &[Acting], about: Situation) -> Vec<Mat4> {
        let pose = self
            .set
            .adjusted_pose(&self.skeleton, playing, acting, about);
        pose.places(&self.skeleton)
    }

    /// Where the head looks, and how far each joint is bent compared with `before`, in
    /// radians.
    fn look(&self, places: &[Mat4]) -> Vec3 {
        let head = self.bone("head");
        let rest = self.skeleton.bones[head].to_bone;
        (places[head] * rest).transform_vector3(Vec3::NEG_Y)
    }

    fn joint(&self, places: &[Mat4], bone: usize) -> Quat {
        let parent = self.skeleton.bones[bone].parent.unwrap();
        let [parent, own] = [usize::from(parent), bone].map(|bone| rotation(places[bone]));
        parent.inverse() * own
    }
}

fn rotation(place: Mat4) -> Quat {
    place.to_scale_rotation_translation().1
}

fn playing(name: &'static str, seconds: f64) -> Playing {
    Playing {
        clip: Clip {
            name,
            repeats: true,
        },
        seconds,
        share: 1.0,
    }
}

const MOVES: [&str; 5] = ["idle", "walk", "run", "crouch_idle", "crouch_walk"];

/// As high as a formula says, and only the part of it that is not steep.
struct Hills<F>(F);

impl<F: Fn(f32, f32) -> Option<f32>> Ground for Hills<F> {
    fn below(&self, from: Vec3, down: f32) -> Option<Surface> {
        let height = (self.0)(from.x, from.y)?;
        let near = |x: f32, y: f32| (self.0)(from.x + x, from.y + y).unwrap_or(height);
        let slope = Vec3::new(height - near(1e-3, 0.0), height - near(0.0, 1e-3), 1e-3);
        let is_edge = slope.truncate().length() > 2e-3;
        let normal = if is_edge { Vec3::Z } else { slope.normalize() };
        let is_near = height <= from.z && height >= from.z - down;
        is_near.then_some(Surface {
            place: from.with_z(height),
            normal,
        })
    }
}

#[test]
fn the_head_follows_what_goes_around_within_its_limits_and_the_joints_stay_natural() {
    let player = Player::new();
    for name in MOVES {
        let mut last: Option<Vec3> = None;
        // Twice around, up and down, and through behind the back.
        for i in 0..=720 {
            let share = i as f32 / 720.0;
            let (left, up) = (share * 4.0 * PI, (share * 40.0).sin() * 1.0);
            let about = Situation {
                look: [left, up],
                ground: None,
            };
            let second = f64::from(share) * 7.0;
            let before = player.places(&[playing(name, second)], &[], Situation::default());
            let places = player.places(&[playing(name, second)], &[], about);
            let look = player.look(&places);
            let target = Vec3::new(left.sin() * up.cos(), -left.cos() * up.cos(), up.sin());
            let side = (left + PI).rem_euclid(2.0 * PI) - PI;
            if side.abs() < 69f32.to_radians() {
                let off = look.angle_between(target).to_degrees();
                assert!(off < 0.5, "{name} {side} {up}: {off}");
            }
            assert!(look.angle_between(Vec3::NEG_Y) < 82f32.to_radians());
            if let Some(last) = last {
                assert!(look.angle_between(last) < 9f32.to_radians(), "{name} {i}");
            }
            last = Some(look);
            for bone in 1..player.skeleton.bones.len() {
                let [old, new] = [&before, &places].map(|places| player.joint(places, bone));
                let most = match &*player.skeleton.bones[bone].name {
                    "head" => 50f32,
                    "spine" | "chest" | "neck" => 25.0,
                    _ => 0.3,
                };
                let angle = old.angle_between(new).to_degrees();
                let joint = &player.skeleton.bones[bone].name;
                assert!(angle < most, "{name} {joint} {angle}");
                // No bone gets longer.
                let parent = usize::from(player.skeleton.bones[bone].parent.unwrap());
                let length = |places: &[Mat4]| {
                    let [a, b] = [parent, bone].map(|bone| places[bone].w_axis);
                    a.distance(b)
                };
                assert!((length(&before) - length(&places)).abs() < 1e-4);
            }
        }
    }
}

#[test]
fn what_an_arm_holds_points_up_as_far_as_the_head() {
    let player = Player::new();
    let hold = player.set.action_number("hold").unwrap();
    let arm = |acting: &[Acting], up: f32, name: &str| {
        let about = Situation {
            look: [0.0, up],
            ground: None,
        };
        let places = player.places(&[playing("idle", 0.3)], acting, about);
        rotation(places[player.bone(name)])
    };
    let holds = [Acting {
        action: hold,
        seconds: 0.2,
        share: 1.0,
    }];
    for (acting, name, expected) in [
        (&holds[..], "hand.R", 1.0),
        (&holds, "hand.L", 0.4),
        (&[], "hand.R", 0.4),
    ] {
        let turned = arm(acting, 0.8, name).angle_between(arm(acting, 0.0, name));
        assert!((turned - 0.8 * expected).abs() < 0.01, "{name} {turned}");
    }
}

/// The lowest point of a boot above the ground, and the highest of its heel and tip.
fn soles(player: &Player, places: &[Mat4], ground: &dyn Ground) -> [[f32; 2]; 2] {
    ["L", "R"].map(|side| {
        let heights = ["foot", "toe"].map(|name| {
            let bone = player.bone(&format!("{name}.{side}"));
            let rest = player.skeleton.bones[bone].to_bone.inverse().w_axis.z;
            let place = places[bone].w_axis.truncate();
            // The point of the sole below the bone while it stands.
            let to_bone = player.skeleton.bones[bone].to_bone;
            let down = places[bone].transform_vector3(to_bone.transform_vector3(Vec3::NEG_Z));
            let sole = place + down * rest;
            let found = ground.below(sole.with_z(0.8), 1.6);
            found.map_or(0.0, |found| sole.z - found.place.z)
        });
        [heights[0].min(heights[1]), heights[0].max(heights[1])]
    })
}

#[test]
fn both_feet_stand_on_steps_and_slopes() {
    let player = Player::new();
    let stand = |ground: &dyn Ground, name| {
        let about = Situation {
            look: [0.0; 2],
            ground: Some(ground),
        };
        let places = player.places(&[playing(name, 0.4)], &[], about);
        soles(&player, &places, ground)
    };
    let stands = |ground: &dyn Ground, name, lowest: f32, highest: f32| {
        for [low, high] in stand(ground, name) {
            assert!(low > lowest && high < highest, "{name} {low} {high}");
        }
    };
    for name in ["idle", "crouch_idle"] {
        let flat = stand(&Hills(|_, _| Some(0.0)), name);
        let most = flat
            .iter()
            .flatten()
            .fold(0.0f32, |most, h| most.max(h.abs()));
        assert!(most < 0.1, "{flat:?}");
        // Sideways on a stair, with either foot on the lower step.
        for (side, step) in [(1.0, 0.2), (-1.0, 0.2), (1.0, 0.64)] {
            let stair = Hills(move |x: f32, _| Some(if x * side > 0.0 { -step } else { 0.0 }));
            stands(&stair, name, -0.03, most + 0.03);
        }
        // Slopes in each direction, as steep as players can walk on.
        for i in 0..8 {
            let (sin, cos) = (i as f32 * PI / 4.0).sin_cos();
            let slope = Hills(move |x: f32, y: f32| Some((x * cos + y * sin) * 0.6 - 0.2));
            stands(&slope, name, -0.04, most + 0.04);
        }
    }
    // Without ground below one foot, or both, they stay as they are.
    let place = |ground: &dyn Ground| {
        let about = Situation {
            look: [0.0; 2],
            ground: Some(ground),
        };
        player.places(&[playing("idle", 0.4)], &[], about)
    };
    let flat = place(&Hills(|_, _| Some(0.0)));
    let apart = |a: &[Mat4], b: &[Mat4]| {
        let ways = a.iter().zip(b).map(|(a, b)| a.w_axis.distance(b.w_axis));
        ways.fold(0.0, f32::max)
    };
    assert!(apart(&flat, &place(&Hills(|_, _| None))) < 1e-4);
    assert!(apart(&flat, &place(&Hills(|x: f32, _| (x > 0.0).then_some(0.0)))) < 1e-4);
}

#[test]
fn moving_feet_stay_as_they_are_on_flat_ground_and_hardly_go_into_stairs() {
    let player = Player::new();
    let speeds = [
        ("walk", 1.33, 0.9),
        ("run", 8.13, 0.6),
        ("crouch_walk", 2.71, 0.6),
    ];
    for (name, speed, round) in speeds {
        for i in 0..240 {
            let second = f64::from(i) * round / 60.0;
            let plain = player.places(&[playing(name, second)], &[], Situation::default());
            let about = |ground| Situation {
                look: [0.0; 2],
                ground: Some(ground),
            };
            let flat = Hills(|_, _| Some(0.0));
            let same = player.places(&[playing(name, second)], &[], about(&flat));
            for (foot, own) in ["foot.L", "foot.R"]
                .map(|n| player.bone(n))
                .map(|b| (same[b], plain[b]))
            {
                assert!(foot.w_axis.distance(own.w_axis) < 0.05, "{name} {i}");
            }
            // Forward is -Y. The player stands on the highest step below the box.
            let way = second as f32 * speed;
            let step = |y: f32| ((y / 0.3).floor() * 0.15).clamp(-9.0, 999.0);
            let body = step(way + 0.4);
            let stair = Hills(move |_, y: f32| Some(step(way - y) - body));
            let places = player.places(&[playing(name, second)], &[], about(&stair));
            let allowed = soles(&player, &plain, &flat);
            for ([low, _], [own, _]) in soles(&player, &places, &stair).iter().zip(allowed) {
                assert!(*low > own.min(0.0) - 0.05, "{name} {i} {low} {own}");
            }
        }
    }
}

#[test]
fn mistakes_are_explained_and_turn_off_only_their_entry() {
    let skeleton = skeleton();
    for (entry, expected) in [
        ("kind = \"fly\"", "only [\"aim\", \"feet\"]"),
        ("kind = \"aim\"", "`front`"),
        ("kind = \"aim\"\nfront = \"head\"", "`bones`"),
        (
            "kind = \"aim\"\nfront = \"nose\"\nbones = { head = 1 }",
            "nose",
        ),
        (
            "kind = \"aim\"\nfront = \"head\"\nbones = { head = 0.6, spine = 0.6 }",
            "more than 1",
        ),
        (
            "kind = \"aim\"\nfront = \"head\"\nbones = { head = nan }",
            "invalid",
        ),
        (
            "kind = \"aim\"\nfront = \"head\"\nbones = { head = 1 }\nup = 90",
            "89",
        ),
        ("kind = \"aim\"\nfont = \"head\"", "font"),
        ("kind = \"feet\"\nlegs = []", "from 1"),
        ("kind = \"feet\"\nlegs = [[\"foot.L\"]]", "a thigh"),
        (
            "kind = \"feet\"\nlegs = [[\"thigh.L\", \"shin.R\", \"foot.R\"]]",
            "hang on",
        ),
        (
            "kind = \"feet\"\nlegs = [[\"root\", \"shin.R\", \"foot.R\"]]",
            "another bone",
        ),
    ] {
        let mut set = AnimationSet::default();
        let file = [b"[[adjust]]\n", entry.as_bytes(), b"\n", FILE].concat();
        set.change(&file).unwrap();
        let mistakes = set.fit_adjustments(&skeleton, &known());
        assert_eq!(mistakes.len(), 1, "{entry}");
        assert!(mistakes[0].contains(expected), "{entry}: {mistakes:?}");
        let about = Situation {
            look: [0.5, 0.0],
            ground: None,
        };
        let pose = |about| set.adjusted_pose(&skeleton, &[playing("idle", 0.0)], &[], about);
        assert!(pose(about) != pose(Situation::default()), "{entry}");
    }
}

/// How far a foot gets at most between two pictures while the player moves ahead.
fn fastest(player: &Player, name: &'static str, ground: impl Fn(f32, f32) -> f32) -> f32 {
    let (speed, round) = match name {
        "walk" => (1.33, 0.9),
        "run" => (8.13, 0.6),
        _ => (2.71, 0.6),
    };
    let feet = ["foot.L", "foot.R"].map(|name| player.bone(name));
    let (mut last, mut most) = (None::<[Vec3; 2]>, 0.0f32);
    for i in 0..600 {
        let second = f64::from(i) * round / 300.0;
        let way = second as f32 * speed;
        let below = Hills(|_, y: f32| Some(ground(way, way - y)));
        let about = Situation {
            look: [0.0; 2],
            ground: Some(&below),
        };
        let places = player.places(&[playing(name, second)], &[], about);
        let now = feet.map(|foot| places[foot].w_axis.truncate());
        if let Some(last) = last {
            most = most.max(now[0].distance(last[0]).max(now[1].distance(last[1])));
        }
        last = Some(now);
    }
    most
}

#[test]
fn no_foot_jumps_onto_what_the_player_cannot_step_on() {
    let player = Player::new();
    for name in ["walk", "run", "crouch_walk"] {
        let flat = fastest(&player, name, |_, _| 0.0);
        // A crate right in front of the box around the player.
        let high = fastest(
            &player,
            name,
            |way, y| if y - way > 0.42 { 0.65 } else { 0.0 },
        );
        assert!(high < flat + 0.01, "{name} {high} {flat}");
    }
}

#[test]
fn both_fade_with_the_animations_and_actions() {
    let mut player = Player::new();
    // A whole fall belongs to its animation.
    player
        .set
        .change(&[FILE, b"\n[actions.death]\n"].concat())
        .unwrap();
    player.set.fit(&player.skeleton);
    player.set.fit_adjustments(&player.skeleton, &known());
    let death = player.set.action_number("death").unwrap();
    let stair = Hills(|x: f32, _| Some(if x > 0.0 { -0.3 } else { 0.0 }));
    let about = Situation {
        look: [0.0, 0.8],
        ground: Some(&stair),
    };
    let apart = |playing: &[Playing], acting: &[Acting]| {
        let plain = player.places(playing, acting, Situation::default());
        let places = player.places(playing, acting, about);
        ["head", "foot.L"].map(|name| {
            let bone = player.bone(name);
            let moved = places[bone].w_axis.distance(plain[bone].w_axis);
            moved.max(rotation(places[bone]).angle_between(rotation(plain[bone])))
        })
    };
    // Feet are free in a jump.
    let mut before: Option<[f32; 2]> = None;
    for i in 0..=100 {
        let share = i as f32 / 100.0;
        let jump = Playing {
            share,
            ..playing("jump", 0.1)
        };
        let [head, foot] = apart(&[playing("idle", 0.0), jump], &[]);
        assert!(head > 0.6);
        if let Some(before) = before {
            assert!((foot - before[1]).abs() < 0.03, "{i}");
        }
        before = Some([head, foot]);
    }
    assert!(before.unwrap()[1] < 1e-3, "{before:?}");
    // A layer with nothing below it counts as a whole one.
    let alone = Playing {
        share: 0.3,
        ..playing("idle", 0.0)
    };
    assert_eq!(apart(&[alone], &[]), apart(&[playing("idle", 0.0)], &[]));
    let falls = |share| {
        let acting = [Acting {
            action: death,
            seconds: 0.5,
            share,
        }];
        let plain = player.places(&[playing("idle", 0.0)], &acting, Situation::default());
        let places = player.places(&[playing("idle", 0.0)], &acting, about);
        let head = player.bone("head");
        rotation(places[head]).angle_between(rotation(plain[head]))
    };
    assert!(falls(0.0) > 0.7 && falls(1.0) < 1e-3);
    assert!((falls(0.5) - falls(0.51)).abs() < 0.03);
}

/// Models come from strangers, and only have to have finite numbers.
#[test]
fn huge_models_change_nothing_instead_of_a_crash() {
    for size in [1e10, 1e19, 1e25, 1e30, 1e38] {
        let mut player = Player::new();
        for name in ["shin.L", "foot.L", "spine", "toe.R"] {
            let bone = player.bone(name);
            player.skeleton.bones[bone].rest.position = Vec3::new(size, -size, 0.1);
        }
        player.set.fit_adjustments(&player.skeleton, &known());
        let slope = Hills(|x: f32, _| Some(x.clamp(-1.0, 1.0) * 0.3));
        let about = Situation {
            look: [0.3, 0.5],
            ground: Some(&slope),
        };
        let still = player.set.adjusted_pose(&player.skeleton, &[], &[], about);
        assert!(still.bones().iter().all(|bone| bone.matrix().is_finite()));
        player.places(&[playing("walk", 0.2)], &[], about);
    }
}
