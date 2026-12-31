// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The default player, `examples/test-level/models/player.glb`.

use assets::{Animation, Clip, Importers, Model, Playback, Playing};
use glam::{Mat4, Quat, Vec3};
use physics_api::{DUCKED_HEIGHT, STANDING_HEIGHT};

const FILE: &[u8] = include_bytes!("../../../examples/test-level/models/player.glb");
const FRAME: f32 = 1.0 / 30.0;

fn player() -> Model {
    let mut modules = modules::assemble(&[&texture_png::PngModule]).unwrap();
    let importers: Importers = modules.take().unwrap();
    model_gltf::import(FILE, &importers).unwrap()
}

fn animation<'a>(model: &'a Model, name: &str) -> &'a Animation {
    let mut all = model.skeleton.iter().flat_map(|s| &s.animations);
    all.find(|a| a.name == name).expect(name)
}

fn points(model: &Model, animation: &Animation, seconds: f32) -> Vec<Vec3> {
    let skeleton = model.skeleton.as_ref().unwrap();
    let bones = skeleton.matrices(Some(animation), seconds);
    let bent = model.meshes.iter().flat_map(|mesh| mesh.bent(&bones, &[]));
    bent.map(|point| point.position.into()).collect()
}

fn frames(animation: &Animation) -> impl Iterator<Item = f32> + use<> {
    let count = (animation.seconds() / FRAME).round() as usize;
    (0..=count).map(|frame| frame as f32 * FRAME)
}

#[test]
fn the_player_stays_within_the_limits_of_a_character() {
    let model = player();
    let triangles: usize = model.meshes.iter().map(|m| m.triangles.len()).sum();
    assert!(triangles <= 5000, "{triangles}");
    assert!(model.skeleton.as_ref().unwrap().bones.len() <= 64);
    assert_eq!(model.textures.len(), 1);
    let texture = &model.textures[0];
    assert!(texture.width <= 1024 && texture.height <= 1024);
}

#[test]
fn the_player_fits_the_height_of_its_box_and_stays_above_the_ground() {
    let model = player();
    for (name, height) in [
        ("idle", STANDING_HEIGHT),
        ("walk", STANDING_HEIGHT),
        ("run", STANDING_HEIGHT),
        ("jump", STANDING_HEIGHT),
        ("climb", STANDING_HEIGHT),
        ("death", STANDING_HEIGHT),
        ("crouch_idle", DUCKED_HEIGHT),
        ("crouch_walk", DUCKED_HEIGHT),
    ] {
        let animation = animation(&model, name);
        for seconds in frames(animation) {
            for point in points(&model, animation, seconds) {
                assert!(point.z < height, "{name} at {seconds}: {point}");
                assert!(point.z > -0.025, "{name} at {seconds}: {point}");
            }
        }
    }
}

#[test]
fn repeating_animations_end_as_they_start() {
    let model = player();
    for name in ["idle", "walk", "run", "crouch_idle", "crouch_walk", "climb"] {
        let animation = animation(&model, name);
        let start = points(&model, animation, 0.0);
        let end = points(&model, animation, animation.seconds());
        for (a, b) in start.iter().zip(end) {
            assert!(a.distance(b) < 1e-3, "{name}: {a} and {b}");
        }
    }
}

/// At the speeds that docs/models.md gives, what touches the ground stays there.
#[test]
fn feet_do_not_slide() {
    let model = player();
    for (name, speed) in [("walk", 1.33), ("run", 8.13), ("crouch_walk", 2.71)] {
        let animation = animation(&model, name);
        let times: Vec<f32> = frames(animation).collect();
        let mut touching = 0;
        for pair in times.windows(2) {
            let before = points(&model, animation, pair[0]);
            let after = points(&model, animation, pair[1]);
            for (a, b) in before.iter().zip(after) {
                if a.z < 0.003 && b.z < 0.003 {
                    let slid = b.y - a.y - speed * FRAME;
                    assert!(slid.abs() < 0.005, "{name} at {}: {slid} m", pair[0]);
                    touching += 1;
                }
            }
        }
        assert!(touching > 10, "{name}");
    }
}

/// How each bone is turned and where it is, seen from its parent.
fn bones(model: &Model, playing: &[Playing]) -> Vec<(Quat, Vec3)> {
    let skeleton = model.skeleton.as_ref().unwrap();
    let places = skeleton.mixed_pose(playing).places(skeleton);
    let bones = skeleton.bones.iter().zip(&places).map(|(bone, place)| {
        let parent = bone.parent.map(|parent| places[usize::from(parent)]);
        let from_parent = parent.unwrap_or(Mat4::IDENTITY).inverse() * place;
        let (_, rotation, position) = from_parent.to_scale_rotation_translation();
        (rotation, position)
    });
    bones.collect()
}

fn bones_at(model: &Model, playback: &Playback, time: f64) -> Vec<(Quat, Vec3)> {
    bones(model, &playback.at(time).collect::<Vec<_>>())
}

const FADE: f64 = 0.2;

/// One of the 343 ways to choose three animations of a player.
fn clips(i: usize) -> [Clip; 3] {
    const NAMES: [&str; 7] = [
        "idle",
        "walk",
        "run",
        "crouch_idle",
        "crouch_walk",
        "jump",
        "climb",
    ];
    [i, i / 7, i / 49].map(|i| Clip {
        name: NAMES[i % 7],
        repeats: NAMES[i % 7] != "jump",
    })
}

/// Every animation fades into every other one, which is interrupted halfway by a
/// third. From one frame to the next, no bone may turn or move further than the
/// fastest of the animations does alone, and its part of the way between them.
#[test]
fn no_bone_jumps_while_animations_fade() {
    let model = player();
    let distances = |a: &[(Quat, Vec3)], b: &[(Quat, Vec3)]| -> Vec<[f32; 2]> {
        let pairs = a.iter().zip(b);
        let distances = pairs.map(|(a, b)| [a.0.angle_between(b.0), a.1.distance(b.1)]);
        distances.collect()
    };
    for (frames, i) in [20.0, 144.0]
        .iter()
        .flat_map(|f| (0..343).map(move |i| (f, i)))
    {
        let clips = clips(i);
        let [first, second, third] = clips;
        let mut playback = Playback::new(first, 0.3, 0.0);
        let mut single = clips.map(|clip| Playback::new(clip, 0.3, 0.0));
        let mut starts = [(1, second, 0.1), (2, third, 0.2)].into_iter().peekable();
        let mut last: Option<(Vec<_>, [Vec<_>; 3])> = None;
        for frame in 0..=(0.5 * frames) as u32 {
            let time = f64::from(frame) / frames;
            while let Some((n, clip, start)) = starts.next_if(|start| start.2 <= time) {
                playback.play(clip, 0.0, FADE, start);
                single[n] = Playback::new(clip, 0.0, start);
                // It is not seen before.
                let begin = bones_at(&model, &single[n], start);
                last.as_mut().unwrap().1[n] = begin;
            }
            let shown = bones_at(&model, &playback, time);
            let alone = single.each_ref().map(|p| bones_at(&model, p, time));
            if let Some((shown_before, alone_before)) = &last {
                let moved = distances(&shown, shown_before);
                let own = [0, 1, 2].map(|n| distances(&alone[n], &alone_before[n]));
                let apart = [(0, 1), (1, 2), (2, 0)].map(|(a, b)| distances(&alone[a], &alone[b]));
                // How much shares change in a frame at most: one by up to 1.5 / FADE a
                // second, and a bit more while two change at once.
                let change = (2.0 / (FADE * frames)) as f32;
                // The next test looks at the root.
                for (bone, moved) in moved.iter().enumerate().skip(1) {
                    for kind in 0..2 {
                        let most = |all: &[Vec<[f32; 2]>; 3]| {
                            all.iter().map(|d| d[bone][kind]).fold(0.0, f32::max)
                        };
                        let allowed = most(&own) + most(&apart) * change + 0.002;
                        assert!(
                            moved[kind] <= allowed,
                            "{clips:?} at {time}: bone {bone} by {} and not {allowed}",
                            moved[kind]
                        );
                    }
                }
            }
            last = Some((shown, alone));
        }
    }
}

/// No animation moves the root, which only lifts the player to keep the feet on
/// the ground. That can be fast, as from ducking to running, but never at once: a
/// thousandth of a second later, it is less than a centimetre away.
#[test]
fn the_ground_lifts_players_without_a_jump() {
    let model = player();
    let mut highest = 0.0f32;
    for i in 0..343 {
        let [first, second, third] = clips(i);
        let mut playback = Playback::new(first, 0.3, 0.0);
        playback.play(second, 0.0, FADE, 0.0);
        let mut last = 0.0;
        for frame in 0..=300 {
            if frame == 100 {
                playback.play(third, 0.0, FADE, 0.1);
            }
            let time = f64::from(frame) / 1000.0;
            let root = bones_at(&model, &playback, time)[0].1.z;
            let moved = (root - last).abs();
            assert!(moved < 0.01, "{:?} at {time}: {moved}", clips(i));
            last = root;
            highest = highest.max(root);
        }
    }
    assert!(highest > 0.05, "{highest}");
}

/// How fast what touches the ground slides on average, as a share of the speed of
/// the player, halfway from walking to running. `late` is how many rounds the
/// steps of one are behind those of the other.
fn slide(model: &Model, late: f64) -> f32 {
    const FRAMES: u32 = 100;
    let skeleton = model.skeleton.as_ref().unwrap();
    // Seconds of a round, and the speed that each was made for.
    let (walk, run) = ((0.9, 1.33), (0.6, 8.13));
    let metres = (walk.0 * walk.1 + run.0 * run.1) / 2.0 / f64::from(FRAMES);
    let points = |frame: u32| -> Vec<Vec3> {
        let round = f64::from(frame) / f64::from(FRAMES);
        let playing = |name, seconds, share| Playing {
            clip: Clip {
                name,
                repeats: true,
            },
            seconds,
            share,
        };
        let pose = skeleton.mixed_pose(&[
            playing("walk", round * walk.0, 1.0),
            playing("run", (round - late) * run.0, 0.5),
        ]);
        let bones = pose.matrices(skeleton);
        let bent = model.meshes.iter().flat_map(|mesh| mesh.bent(&bones, &[]));
        bent.map(|point| point.position.into()).collect()
    };
    let (mut sum, mut touching) = (0.0, 0);
    for frame in 0..FRAMES {
        let (before, after) = (points(frame), points(frame + 1));
        let ground = before.iter().map(|p| p.z).fold(f32::MAX, f32::min) + 0.005;
        // Otherwise both feet are in the air.
        if ground < 0.03 {
            for (a, b) in before.iter().zip(after) {
                if a.z < ground && b.z < ground {
                    sum += ((b.y - a.y) / metres as f32 - 1.0).abs();
                    touching += 1;
                }
            }
        }
    }
    assert!(touching > 100);
    sum / touching as f32
}

/// They still slide a bit, because the hips and knees are mixed and not the feet.
#[test]
fn feet_slide_less_when_steps_stay_together() {
    let model = player();
    let together = slide(&model, 0.0);
    assert!(together < 0.25, "{together}");
    // A quarter of a round, and the wrong foot.
    for late in [-0.25, 0.5] {
        let apart = slide(&model, late);
        assert!(apart > together * 2.0, "{apart} and {together}");
    }
}

/// Bent and straight legs are not as long in between as the hips are high.
#[test]
fn nobody_sinks_into_the_ground_while_ducking() {
    let model = player();
    let skeleton = model.skeleton.as_ref().unwrap();
    for percent in 0..=100u8 {
        let playing = [("idle", 1.0), ("crouch_idle", f32::from(percent) / 100.0)];
        let playing = playing.map(|(name, share)| Playing {
            clip: Clip {
                name,
                repeats: true,
            },
            seconds: 0.0,
            share,
        });
        let bones = skeleton.mixed_pose(&playing).matrices(skeleton);
        let bent = model.meshes.iter().flat_map(|mesh| mesh.bent(&bones, &[]));
        let low = bent.map(|p| p.position[2]).fold(f32::MAX, f32::min);
        assert!(low.abs() < 0.03, "{low} m at {percent}%");
    }
}
