// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::Eye;
use crate::gizmo::SIZE;
use egui::Color32;
use glam::Vec3;

/// A small square at a place in the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Handle {
    pub at: Vec3,
    pub color: Color32,
    pub home: Option<Home>,
}

/// What a handle belongs to, if that matters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Home {
    /// Where people drag something else, such as the middle of a circle. A view in which
    /// the handle would lie on it doesn't show the handle.
    Place(Vec3),
    /// The handle shows only a direction from here, with a line. It is equally far away on
    /// the screen in every view, just past the arrows of a gizmo.
    Direction(Vec3),
}

/// How far a handle is from its home at least, in units of `Mouse::reach`.
const NEAR: f32 = 2.5;
/// How far one is that shows a direction.
const FAR: f32 = SIZE * 1.3;

impl Handle {
    pub fn new(at: Vec3, color: Color32) -> Self {
        let home = None;
        Self { at, color, home }
    }

    /// Where a view shows it, whose `reach` is that of `Mouse` there. None if it doesn't.
    /// Ask this in `Tool::mouse` too, so that nobody drags what they can't see.
    pub fn seen(&self, eye: Eye, reach: f32) -> Option<Vec3> {
        let Some(Home::Place(home) | Home::Direction(home)) = self.home else {
            return Some(self.at);
        };
        let (look, distance) = match eye {
            Eye::Near(eye) => ((home - eye).try_normalize()?, home.distance(eye)),
            Eye::Far(along) => (Vec3::AXES[along], 1.0),
        };
        let unit = reach * distance;
        let at = match self.home {
            Some(Home::Direction(_)) => home + (self.at - home).try_normalize()? * unit * FAR,
            _ => self.at,
        };
        // As it looks from there, also if it is much closer than its home.
        let off = match eye {
            Eye::Near(eye) => (at - eye).try_normalize()?.cross(look).length() * distance,
            Eye::Far(_) => (at - home).reject_from_normalized(look).length(),
        };
        (off >= unit * NEAR).then_some(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_hides_a_handle_that_lies_on_its_home() {
        let mut handle = Handle::new(Vec3::new(1.0, 2.0, 5.0), Color32::WHITE);
        let views = [
            Eye::Far(0),
            Eye::Far(2),
            Eye::Near(Vec3::new(1.0, 2.0, 9.0)),
        ];
        let seen = |handle: Handle| views.map(|eye| handle.seen(eye, 0.01).is_some());
        assert_eq!(seen(handle), [true; 3]);
        handle.home = Some(Home::Place(Vec3::new(1.0, 2.0, 3.0)));
        assert_eq!(seen(handle), [true, false, false]);
        assert_eq!(handle.seen(Eye::Far(0), 0.01), Some(handle.at));
        // The whole circle is as small as the handle.
        assert_eq!(handle.seen(Eye::Far(0), 1.0), None);
    }

    #[test]
    fn a_direction_is_as_long_in_every_view() {
        let mut handle = Handle::new(Vec3::new(1.0, 7.0, 0.0), Color32::WHITE);
        handle.home = Some(Home::Direction(Vec3::X));
        assert_eq!(handle.seen(Eye::Far(1), 0.01), None);
        let from_above = handle.seen(Eye::Far(2), 0.01).unwrap();
        assert!(from_above.distance(Vec3::new(1.0, 0.01 * FAR, 0.0)) < 1e-5);
        let eye = Eye::Near(Vec3::new(1.0, 0.0, 10.0));
        let from_there = handle.seen(eye, 0.01).unwrap();
        assert!(from_there.distance(Vec3::new(1.0, 0.1 * FAR, 0.0)) < 1e-5);
    }
}
