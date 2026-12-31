// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Turns a spotlight by the place that it points to. The window draws a handle there.

use crate::Shared;
use crate::aim::{aimed_at, hits};
use crate::line::ShapeLine;
use editor_api::{At, Mouse};
use glam::Vec3;
use map_api::Map;

/// While someone holds the handle.
pub struct Turning {
    start: Mouse,
    /// Until then, this can still be a click.
    pub is_drag: bool,
    /// The new place, once there is one.
    pub to: Option<Vec3>,
}

impl Turning {
    /// None if the mouse is not on the handle, or closer to the mark of the light.
    pub fn new(mouse: &Mouse, (line, light): (usize, &ShapeLine)) -> Option<Self> {
        let (at, toward) = light.spot()?;
        let off = |place| aimed_at(mouse, line, place).map(|(off, _)| off);
        let to_handle = off(toward)?;
        let is_closer = off(at).is_none_or(|to_mark| to_handle < to_mark);
        is_closer.then_some(Self {
            start: *mouse,
            is_drag: false,
            to: None,
        })
    }

    pub fn drag(&mut self, mouse: &Mouse, map: &Map, light: &ShapeLine, shared: &Shared) {
        let way = match (self.start.at, mouse.at) {
            (At::Ray { direction: a, .. }, At::Ray { direction: b, .. }) => a.distance(b),
            (At::Flat { point: a, .. }, At::Flat { point: b, .. }) => a.distance(b),
            _ => return,
        };
        self.is_drag |= way > self.start.reach;
        if self.is_drag {
            self.to = place(mouse, map, light, shared).or(self.to);
        }
    }
}

/// On the surface under the pointer, or as deep in a 2D view as before. None in the sky,
/// and where the light itself is.
fn place(mouse: &Mouse, map: &Map, light: &ShapeLine, shared: &Shared) -> Option<Vec3> {
    let (at, toward) = light.spot()?;
    let (exact, across) = match mouse.at {
        At::Flat { mut point, along } => {
            point[along] = toward[along];
            (point, along)
        }
        At::Ray { .. } => {
            let hits = hits(map, mouse);
            let hit = hits.first()?;
            (hit.point, hit.surface().axis)
        }
    };
    let mut place = shared.snap(exact);
    place[across] = exact[across];
    (place.distance(at) > 0.001).then_some(place)
}
