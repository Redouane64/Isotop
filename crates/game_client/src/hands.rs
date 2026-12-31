// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How what the player holds moves in first person.
//!
//! All of it turns around the eyes, so that the model never comes closer to them.

use crate::item_file::ItemPlace;
use animations::AnimationSet;
use assets::Playing;
use camera_api::Axes;
use glam::{Mat3, Mat4, Vec2, Vec3, vec2};
use render_api::Camera;
use std::f32::consts::{PI, TAU};
use std::time::Duration;
use world::Item;

/// How long it takes to put something away, and to take something, in seconds.
const RAISE_SECONDS: f32 = 0.3;
/// How far down something is before it is taken, in radians. This is below the picture.
const LOWERED: f32 = 1.05;
/// How fast it catches up with the camera: what is left falls to a third in a twelfth of
/// a second.
const CATCH_UP: f32 = 12.0;
/// How far it is behind the camera at most, in radians.
const MAX_BEHIND: f32 = 0.09;
/// How far it swings to the sides and up while walking, in radians.
const SWING: Vec2 = Vec2::new(0.016, 0.008);

/// How much space there always is around the eyes of a player, who is wider than this
/// and higher, also while ducking. In metres along the axes of the world.
const ROOM: (Vec3, Vec3) = (Vec3::splat(-0.4), Vec3::new(0.4, 0.4, 0.14));

/// What the player holds, and how it follows them.
#[derive(Default)]
pub struct Hands {
    /// What is shown. It is put away before anything else is taken.
    item: Option<Item>,
    /// From 0, below the picture, to 1.
    raised: f32,
    /// How far the camera has turned to the left and up without it, in radians.
    behind: Vec2,
    last: Option<Last>,
}

struct Last {
    at: Duration,
    yaw: f32,
    pitch: f32,
}

impl Hands {
    /// Call it for every picture, or at least that often. `item` is what the player
    /// holds, who looks there.
    pub fn follow(&mut self, item: Option<&Item>, yaw: f32, pitch: f32, now: Duration) {
        let new = Last {
            at: now,
            yaw,
            pitch,
        };
        let last = self.last.replace(new);
        let Some(last) = last else { return };
        let seconds = now.saturating_sub(last.at).as_secs_f32();
        self.raise(item, seconds / RAISE_SECONDS);

        let turned = (yaw - last.yaw + PI).rem_euclid(TAU) - PI;
        let turned = vec2(turned, pitch - last.pitch);
        // Exact for a camera that turns evenly, however many pictures that takes.
        let caught = CATCH_UP * seconds;
        let left = (-caught).exp();
        let share = if caught > 0.0 {
            (1.0 - left) / caught
        } else {
            1.0
        };
        self.behind = self.behind * left + turned * share;
    }

    fn raise(&mut self, item: Option<&Item>, mut by: f32) {
        if self.item.as_ref() != item {
            if by < self.raised {
                self.raised -= by;
                return;
            }
            by -= self.raised;
            self.raised = 0.0;
            self.item = item.cloned();
        }
        if self.item.is_some() {
            self.raised = (self.raised + by).min(1.0);
        }
    }

    pub fn item(&self) -> Option<&Item> {
        self.item.as_ref().filter(|_| self.raised > 0.0)
    }

    /// How far it is turned around the eyes, to the left and up, in radians.
    /// `playing` are the animations of the player, whose steps it swings with.
    fn turn(&self, playing: &[Playing], animations: &AnimationSet) -> Vec2 {
        let mut swing = Vec2::ZERO;
        for Playing {
            clip,
            seconds,
            share,
        } in playing
        {
            let way = animations.way(clip.name);
            // Only what has a speed gets the player anywhere.
            let steps = if way.speed > 0.0 {
                let round = (seconds / way.seconds).fract() as f32 * TAU;
                vec2(round.sin(), (2.0 * round).cos()) * SWING
            } else {
                Vec2::ZERO
            };
            swing = swing.lerp(steps, *share);
        }
        let late = self.behind.map(|a| (a / MAX_BEHIND).tanh() * MAX_BEHIND);
        let raised = self.raised * self.raised * (3.0 - 2.0 * self.raised);
        swing - late - Vec2::Y * LOWERED * (1.0 - raised)
    }

    /// Where the model is in the world. `bounds` are the corners of the box around it.
    pub(crate) fn place(
        &self,
        camera: &Camera,
        at: &ItemPlace,
        bounds: [Vec3; 2],
        playing: &[Playing],
        animations: &AnimationSet,
    ) -> Mat4 {
        let turn = self.turn(playing, animations);
        // To the right, ahead and up. The front of a model is -Y.
        let seen = Mat4::from_rotation_z(turn.x)
            * Mat4::from_rotation_x(turn.y)
            * Mat4::from_translation(at.place)
            * Mat4::from_rotation_z(at.turn.to_radians() + PI);
        let Axes { forward, right, up } = Axes::new(camera.yaw, camera.pitch);
        let turned = Mat4::from_mat3(Mat3::from_cols(right, forward, up)) * seen;
        // Smaller and closer by the same share, it looks the same but never reaches
        // into a wall.
        let fits = |i: usize| {
            let corner = Vec3::from_array(std::array::from_fn(|axis| bounds[i >> axis & 1][axis]));
            let away = turned.transform_point3(corner);
            let most = (away / ROOM.0).max(away / ROOM.1).max_element();
            1.0 / most.max(1.0)
        };
        let size = (0..8).map(fits).fold(1.0, f32::min);
        Mat4::from_translation(camera.position) * Mat4::from_scale(Vec3::splat(size)) * turned
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene;
    use assets::Clip;

    fn item(name: &str) -> Item {
        Item::new(name).unwrap()
    }

    /// Someone who turns, takes a wrench after 100 ms and a saw 1 s later.
    fn play(pictures: u32) -> Hands {
        let mut hands = Hands::default();
        hands.follow(None, 6.0, 0.0, Duration::ZERO);
        for i in 1..=pictures {
            let share = i as f32 / pictures as f32;
            let now = Duration::from_secs_f32(1.35 * share);
            let taken = match now.as_millis() {
                0..=100 => None,
                101..=1100 => Some(item("wrench")),
                _ => Some(item("saw")),
            };
            let yaw = (6.0 + share).rem_euclid(TAU);
            hands.follow(taken.as_ref(), yaw, share * -0.5, now);
        }
        hands
    }

    fn near(a: Vec2, b: Vec2, most: f32) {
        assert!(a.distance(b) < most, "{a} and {b}");
    }

    #[test]
    fn it_moves_the_same_with_any_number_of_pictures() {
        let turn = |hands: &Hands| hands.turn(&[], &AnimationSet::default());
        let many = play(5400);
        // 0.25 of 0.3 seconds have passed: the wrench is nearly out of the picture.
        assert_eq!(many.item(), Some(&item("wrench")));
        assert!(many.raised < 0.2, "{}", many.raised);
        for pictures in [270, 81, 27] {
            let few = play(pictures);
            assert_eq!(few.item(), many.item());
            near(few.behind, many.behind, 1e-3);
            near(turn(&few), turn(&many), 1e-2);
        }
    }

    #[test]
    fn one_thing_goes_down_before_the_next_comes_up() {
        let (wrench, saw) = (item("wrench"), item("saw"));
        let mut hands = Hands::default();
        let mut now = Duration::ZERO;
        let mut seen = Vec::new();
        let mut hold = |item: Option<&Item>| {
            let mut heights = Vec::new();
            for _ in 0..50 {
                now += Duration::from_millis(20);
                hands.follow(item, 0.0, 0.0, now);
                heights.push(hands.turn(&[], &AnimationSet::default()).y);
                let shown = hands.item().map(|item| item.name().to_owned());
                if seen.last() != Some(&shown) {
                    seen.push(shown);
                }
            }
            heights
        };
        hold(None);
        let up = hold(Some(&wrench));
        assert!(up.is_sorted() && up[0] < -0.9 && up[49] == 0.0, "{up:?}");
        let change = hold(Some(&saw));
        assert!(change.iter().any(|y| *y < -0.9) && change[49] == 0.0);
        let down = hold(None);
        assert!(down.is_sorted_by(|a, b| a >= b) && down[49] == -LOWERED);
        let names = ["", "wrench", "saw", ""].map(|name| (!name.is_empty()).then(|| name.into()));
        assert_eq!(seen, names);
    }

    #[test]
    fn it_follows_the_camera_a_little_late() {
        let mut hands = Hands {
            item: Some(item("wrench")),
            raised: 1.0,
            ..Hands::default()
        };
        let wrench = item("wrench");
        let mut turn = |yaw, pitch, milliseconds| {
            let now = Duration::from_millis(milliseconds);
            hands.follow(Some(&wrench), yaw, pitch, now);
            hands.turn(&[], &AnimationSet::default())
        };
        assert_eq!(turn(0.1, 0.0, 0), Vec2::ZERO);
        // To the right through 0, and up.
        let late = turn(TAU - 0.1, 0.1, 20);
        assert!(late.x > 0.05 && late.y < -0.05, "{late}");
        let far = turn(3.0, 0.1, 40);
        assert!(far.x.abs() <= MAX_BEHIND, "{far}");
        near(turn(3.0, 0.1, 1000), Vec2::ZERO, 1e-3);
    }

    #[test]
    fn it_swings_with_the_steps() {
        let hands = Hands {
            raised: 1.0,
            ..Hands::default()
        };
        let set = AnimationSet::default();
        let playing = |name, seconds, share| Playing {
            clip: Clip {
                name,
                repeats: true,
            },
            seconds,
            share,
        };
        let turn = |playing: &[Playing]| hands.turn(playing, &set);
        let stands = playing("idle", 0.4, 1.0);
        assert_eq!(turn(&[stands]), Vec2::ZERO);
        // One side with each foot.
        let left = turn(&[stands, playing("walk", 0.9 * 0.25, 1.0)]);
        let right = turn(&[stands, playing("walk", 0.9 * 7.75, 1.0)]);
        near(left, SWING * vec2(1.0, -1.0), 1e-5);
        near(right, SWING * vec2(-1.0, -1.0), 1e-5);
        let half = turn(&[stands, playing("walk", 0.9 * 0.25, 0.5)]);
        near(half, left / 2.0, 1e-5);
    }

    #[test]
    fn it_looks_the_same_but_stays_in_the_space_around_the_eyes() {
        let hands = Hands {
            raised: 1.0,
            ..Hands::default()
        };
        let bounds = [Vec3::new(-0.1, -0.6, -0.1), Vec3::new(0.1, 0.3, 0.2)];
        let place = |yaw, pitch, bounds| {
            let camera = scene::camera(Vec3::new(3.0, -2.0, 1.0), yaw, pitch);
            let at = ItemPlace::default();
            let place = hands.place(&camera, &at, bounds, &[], &AnimationSet::default());
            move |point| place.transform_point3(point) - camera.position
        };
        for (yaw, pitch) in (0..200).map(|i| (i as f32 * 0.4, (i as f32).sin() * 1.5)) {
            let small = place(yaw, pitch, bounds);
            // A model without any size is only a point, and near enough.
            let large = place(yaw, pitch, [Vec3::ZERO; 2]);
            for i in 0..8 {
                let corner = Vec3::from_array([0, 1, 2].map(|axis| bounds[i >> axis & 1][axis]));
                let at = small(corner);
                assert!(at.cmpge(ROOM.0 - 1e-5).all() && at.cmple(ROOM.1 + 1e-5).all());
                let apart = at.normalize().distance(large(corner).normalize());
                assert!(apart < 1e-4, "{apart}");
            }
        }
    }
}
