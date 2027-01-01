// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::Bounds;
use crate::motion::{MAX_PLACE, in_reach};
use glam::{Mat4, Quat, Vec3};

/// Where something that moves is now, and how it is turned, compared with where the map
/// puts it: turned around a point, and then moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    place: Vec3,
    turn: Quat,
    /// The point it is turned around, where the map puts it. Means nothing without a turn.
    pivot: Vec3,
}

impl Default for Pose {
    fn default() -> Self {
        Self::HOME
    }
}

/// Moved this far, and not turned.
impl From<Vec3> for Pose {
    fn from(place: Vec3) -> Self {
        Self {
            place: in_reach(place),
            ..Self::HOME
        }
    }
}

impl Pose {
    /// Where the map puts it.
    pub const HOME: Self = Self {
        place: Vec3::ZERO,
        turn: Quat::IDENTITY,
        pivot: Vec3::ZERO,
    };

    /// Where nobody can see or touch it.
    pub const GONE: Self = Self {
        place: Vec3::splat(-MAX_PLACE),
        turn: Quat::IDENTITY,
        pivot: Vec3::ZERO,
    };

    /// `None` if it leads out of reach or `turn` is not 1 long.
    pub fn new(place: Vec3, turn: Quat, pivot: Vec3) -> Option<Self> {
        let is_turn = (turn.length_squared() - 1.0).abs() < 1e-4;
        let is_near = place == in_reach(place) && pivot == in_reach(pivot);
        (is_turn && is_near).then_some(Self { place, turn, pivot })
    }

    /// How far its pivot is from where the map puts it. Without a turn, this is how far
    /// all of it is.
    pub fn place(self) -> Vec3 {
        self.place
    }

    pub fn turn(self) -> Quat {
        self.turn
    }

    pub fn pivot(self) -> Vec3 {
        self.pivot
    }

    pub fn is_turned(self) -> bool {
        self.turn != Quat::IDENTITY
    }

    pub fn is_gone(self) -> bool {
        self == Self::GONE
    }

    /// Turned in the same way, but moved this far more.
    pub fn moved(self, by: Vec3) -> Self {
        Self {
            place: in_reach(self.place + by),
            ..self
        }
    }

    /// Turned in the same way, with its pivot this far from where the map puts it.
    pub fn moved_to(self, place: Vec3) -> Self {
        Self {
            place: in_reach(place),
            ..self
        }
    }

    /// Turned in another way, with its pivot at the same place.
    pub(crate) fn turned_to(self, turn: Quat) -> Self {
        Self { turn, ..self }
    }

    /// The same, told with another pivot.
    pub fn around(self, pivot: Vec3) -> Self {
        Self {
            place: in_reach(self.apply(pivot) - pivot),
            pivot: in_reach(pivot),
            ..self
        }
    }

    /// Where a point of it is now, from where the map puts that point.
    pub fn apply(self, point: Vec3) -> Vec3 {
        if self.is_turned() {
            self.pivot + self.place + self.turn * (point - self.pivot)
        } else {
            point + self.place
        }
    }

    /// The same as `apply`, for drawing.
    pub fn matrix(self) -> Mat4 {
        if self.is_turned() {
            Mat4::from_rotation_translation(self.turn, self.apply(Vec3::ZERO))
        } else {
            Mat4::from_translation(self.place)
        }
    }

    /// Where the map puts the point that is here now.
    pub fn undo(self, point: Vec3) -> Vec3 {
        if self.is_turned() {
            self.pivot + self.turn.inverse() * (point - self.pivot - self.place)
        } else {
            point - self.place
        }
    }

    /// Where a point that keeps its place on it gets to when it goes on to `to`.
    pub fn carry(self, to: Self, point: Vec3) -> Vec3 {
        if self.turn == to.turn && self.pivot == to.pivot {
            point + (to.place - self.place)
        } else {
            to.apply(self.undo(point))
        }
    }

    /// How far that is from where the point was.
    pub fn carry_by(self, to: Self, point: Vec3) -> Vec3 {
        if self.turn == to.turn && self.pivot == to.pivot {
            to.place - self.place
        } else {
            to.apply(self.undo(point)) - point
        }
    }

    /// The upright box around a part of it, whose box is `bounds` where the map puts it.
    pub fn bounds(self, bounds: Bounds) -> Bounds {
        let Bounds { min, max } = bounds;
        if !self.is_turned() {
            return Bounds {
                min: min + self.place,
                max: max + self.place,
            };
        }
        let (middle, half) = (self.apply((min + max) / 2.0), (max - min) / 2.0);
        let half = Vec3::AXES
            .into_iter()
            .map(|axis| (self.turn * (axis * half)).abs())
            .sum::<Vec3>();
        Bounds {
            min: middle - half,
            max: middle + half,
        }
    }

    /// Whether a part of it, whose box is `part` where the map puts it, now reaches into an
    /// upright box. Touching is not enough.
    pub fn reaches(self, part: Bounds, space: &Bounds) -> bool {
        if self.is_gone() || !self.bounds(part).overlaps(space) {
            return false;
        }
        if !self.is_turned() {
            return true;
        }
        let half = (space.max - space.min) / 2.0;
        let half_part = (part.max - part.min) / 2.0;
        let apart = self.apply((part.min + part.max) / 2.0) - (space.min + space.max) / 2.0;
        let sides = Vec3::AXES.map(|axis| self.turn * axis);
        // Two boxes are apart if they are along one of these lines. Those of the upright one
        // were looked at above.
        let edges = sides.iter().flat_map(|a| Vec3::AXES.map(|b| a.cross(b)));
        let mut lines = sides.into_iter().chain(edges);
        !lines.any(|line| {
            let reach = half.dot(line.abs())
                + sides
                    .iter()
                    .zip(half_part.to_array())
                    .map(|(side, half)| side.dot(line).abs() * half)
                    .sum::<f32>();
            // Parallel edges make no line.
            line.length_squared() > 1e-6 && apart.dot(line).abs() >= reach
        })
    }

    /// How far it is turned to the left, seen from above, in radians, from -PI to PI.
    pub fn yaw(self) -> f32 {
        let ahead = self.turn * Vec3::X;
        ahead.y.atan2(ahead.x)
    }

    /// How far it turns to the left until it is at `to`, seen from above, from -PI to PI.
    /// Whoever stands on it turns with it by this much.
    pub fn yaw_to(self, to: Self) -> f32 {
        let turn = to.turn * self.turn.inverse();
        let side = if turn.w < 0.0 { -1.0 } else { 1.0 };
        2.0 * (turn.z * side).atan2(turn.w * side)
    }

    /// The way between two poses. The turn takes the short way around.
    pub fn lerp(self, to: Self, share: f32) -> Self {
        if self.turn == to.turn && self.pivot == to.pivot {
            // Exact for what stands still: some places have a meaning.
            return Self {
                place: self.place + (to.place - self.place) * share,
                ..self
            };
        }
        let from = self.around(to.pivot);
        Self {
            place: from.place.lerp(to.place, share),
            turn: from.turn.slerp(to.turn, share).normalize(),
            pivot: to.pivot,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

    fn quarter() -> Pose {
        let turn = Quat::from_rotation_z(FRAC_PI_2);
        Pose::new(Vec3::Z, turn, Vec3::new(10.0, 0.0, 0.0)).unwrap()
    }

    #[test]
    fn a_pose_turns_around_its_pivot_and_can_be_undone() {
        let (pose, point) = (quarter(), Vec3::new(12.0, 0.0, 0.0));
        let there = pose.apply(point);
        assert!(there.distance(Vec3::new(10.0, 2.0, 1.0)) < 1e-5);
        assert!(pose.undo(there).distance(point) < 1e-5);
        let drawn = pose.matrix().transform_point3(point);
        assert!(drawn.distance(there) < 1e-5);
        let other = pose.around(Vec3::new(-3.0, 4.0, 5.0));
        assert!(other.apply(point).distance(there) < 1e-5);
        assert!((pose.yaw() - FRAC_PI_2).abs() < 1e-5);
        // Whoever stood there comes along.
        let carried = Pose::HOME.carry(pose, point);
        assert!(carried.distance(there) < 1e-5);
    }

    #[test]
    fn a_turned_box_reaches_what_it_has_points_in() {
        let part = Bounds {
            min: Vec3::new(-2.0, -0.5, -0.25),
            max: Vec3::new(2.0, 0.5, 0.25),
        };
        let (mut near, mut far) = (0, 0);
        for i in 0..400 {
            let n = |k: u32| ((i * k) % 97) as f32 / 97.0;
            let turn = Quat::from_euler(glam::EulerRot::XYZ, n(13) * 6.0, n(29) * 6.0, n(41) * 6.0);
            let pose = Pose::new(Vec3::X, turn, Vec3::Y).unwrap();
            let middle = Vec3::new(n(7), n(11), n(17)) * 5.0 - 2.0;
            let space = Bounds {
                min: middle - 0.4,
                max: middle + 0.4,
            };
            // Points of the one that are in the other.
            let step = |n: i32| (n as f32 + 0.5) / 40.0;
            let size = part.max - part.min;
            let mut points = (0..40 * 40 * 40).map(|n| {
                let share = Vec3::new(step(n % 40), step(n / 40 % 40), step(n / 1600));
                pose.apply(part.min + size * share)
            });
            let is_in = |p: Vec3| p.cmpgt(space.min).all() && p.cmplt(space.max).all();
            let has_point = points.any(is_in);
            let reaches = pose.reaches(part, &space);
            // They can also meet between two points.
            assert!(reaches || !has_point, "{i}");
            let smaller = Bounds {
                min: space.min + 0.11,
                max: space.max - 0.11,
            };
            assert!(has_point || !pose.reaches(part, &smaller), "{i}");
            (near, far) = (near + i32::from(has_point), far + i32::from(!reaches));
        }
        assert!(near > 30 && far > 100, "{near} {far}");
        let touching = Bounds {
            min: Vec3::new(2.0, 0.0, 0.0),
            max: Vec3::splat(3.0),
        };
        assert!(!Pose::HOME.reaches(part, &touching));
        assert!(!Pose::GONE.reaches(part, &touching));
    }

    #[test]
    fn only_a_turn_to_the_sides_turns_who_stands_on_it() {
        let turned = |turn| Pose::new(Vec3::X, turn, Vec3::Y).unwrap();
        let of = |yaw| turned(Quat::from_rotation_z(yaw));
        for (from, to, yaw) in [(0.5, 0.8, 0.3), (0.8, 0.5, -0.3), (3.1, -3.1, 0.0832)] {
            let told = of(from).yaw_to(of(to));
            assert!((told - yaw).abs() < 1e-3, "{told} is not {yaw}");
        }
        let tilted = turned(Quat::from_rotation_y(2.0));
        assert!(Pose::HOME.yaw_to(tilted).abs() < 1e-6);
    }

    #[test]
    fn the_box_around_a_turned_box_has_its_corners() {
        let bounds = Bounds {
            min: Vec3::new(9.0, -1.0, 0.0),
            max: Vec3::new(13.0, 1.0, 2.0),
        };
        let turned = quarter().bounds(bounds);
        assert!(turned.min.distance(Vec3::new(9.0, -1.0, 1.0)) < 1e-5);
        assert!(turned.max.distance(Vec3::new(11.0, 3.0, 3.0)) < 1e-5);
    }

    #[test]
    fn halfway_is_between_and_nothing_changes_what_stands_still() {
        let half = Pose::HOME.lerp(quarter(), 0.5);
        assert!((half.yaw() - FRAC_PI_4).abs() < 1e-5);
        assert!((half.apply(quarter().pivot()).z - 0.5).abs() < 1e-5);
        for share in [0.0, 0.3, 1.0] {
            assert_eq!(Pose::GONE.lerp(Pose::GONE, share), Pose::GONE);
            assert_eq!(quarter().lerp(quarter(), share), quarter());
        }
    }

    #[test]
    fn numbers_from_outside_are_checked() {
        let turn = Quat::from_rotation_x(1.0);
        assert!(Pose::new(Vec3::ZERO, turn, Vec3::ONE).is_some());
        assert_eq!(Pose::new(Vec3::NAN, turn, Vec3::ONE), None);
        assert_eq!(Pose::new(Vec3::ZERO, turn, Vec3::splat(1e9)), None);
        for wrong in [
            Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
            turn * 1.1,
            turn * f32::NAN,
        ] {
            assert_eq!(Pose::new(Vec3::ZERO, wrong, Vec3::ZERO), None);
        }
        assert!(!Pose::from(Vec3::NAN).place().is_nan());
    }
}
