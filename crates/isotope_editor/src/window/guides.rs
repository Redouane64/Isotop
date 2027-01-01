// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Shows where the light that is selected shines, in its own colour: how far, and the
//! cone of a spotlight, or the way of the sun. It follows while someone changes that.

use super::light::SUN;
use super::marks::color_of_light;
use super::tool::Sight;
use super::views::{Canvas, LINE, REACH};
use super::*;
use editor_api::{Eye, Handle, Home, Line};
use map_text::{option, with_value};
use std::f32::consts::TAU;
use ui_egui::egui::{Color32, Painter, Pos2, Rect, Vec2};

/// How many straight lines a ring has.
const RING: usize = 64;
/// In metres.
const SUN_ARROW: f32 = 1.5;
const SUN_HEAD: f32 = 0.3;
/// Width of the rings that say how far a lamp shines, in points.
const THIN: f32 = 1.5;
/// How far the handle of a spotlight goes from its middle, in points.
pub const HANDLE: f32 = 5.0;

pub struct Guides {
    color: Color32,
    lines: Vec<[Vec3; 2]>,
    /// How far a lamp shines, seen along each axis. A 2D view shows only its own.
    rings: [Vec<[Vec3; 2]>; 3],
    /// The place that a spotlight points to.
    handle: Option<Vec3>,
}

impl Guides {
    fn sun(sun: &map_api::Sun, at: Vec3) -> Self {
        let way = sun.direction;
        let end = at + way * SUN_ARROW;
        let (right, up) = way.any_orthonormal_pair();
        let sides = [right, -right, up, -up];
        let head = sides.map(|side| [end, end + (side * 0.5 - way) * SUN_HEAD]);
        Self {
            color: color_of_light(sun.color),
            lines: [[at, end]].into_iter().chain(head).collect(),
            rings: Default::default(),
            handle: None,
        }
    }

    fn lamp(light: &map_api::Light, toward: Option<Vec3>) -> Self {
        let (at, radius) = (light.position, light.radius);
        let mut lines = Vec::new();
        if let (Some(cone), Some(toward)) = (light.cone, toward) {
            lines.push([at, toward]);
            // The edge ends beside the place that it points to, or where the light does.
            let edge = (at.distance(toward) / cone.edge.max(1e-6)).min(radius);
            let middle = at + cone.direction * edge * cone.edge;
            let wide = edge * (1.0 - cone.edge * cone.edge).max(0.0).sqrt();
            let (right, up) = cone.direction.any_orthonormal_pair();
            let end = ring(middle, right * wide, up * wide);
            lines.extend(end.iter().step_by(RING / 4).map(|[start, _]| [at, *start]));
            lines.extend(end);
        }
        let rings = [0, 1, 2].map(|axis| {
            let [right, up] = [1, 2].map(|i| Vec3::AXES[(axis + i) % 3] * radius);
            ring(at, right, up)
        });
        Self {
            color: color_of_light(light.color),
            lines,
            rings,
            handle: toward,
        }
    }

    pub fn draw(&self, painter: &Painter, sight: &Sight, canvases: &[Canvas]) {
        let color = self.color;
        let line = |ends: &[Vec3; 2]| Line { ends: *ends, color };
        let lines = self.lines.iter().map(|ends| (ends, LINE));
        let rings = self.rings.iter().flatten().map(|ends| (ends, THIN));
        for (ends, width) in lines.clone().chain(rings) {
            if let Some(ends) = sight.cut(&line(ends)) {
                painter.line_segment(ends, Stroke::new(width, color));
            }
        }
        if let Some(at) = self.handle.and_then(|place| sight.point(place)) {
            handle(painter, at, color);
        }
        for canvas in canvases {
            let ring = self.rings[canvas.along()].iter().map(|ends| (ends, THIN));
            for (ends, width) in lines.clone().chain(ring) {
                canvas.line(&line(ends), width);
            }
            if let Some(place) = self.handle {
                canvas.point(place, |painter, at| handle(painter, at, color));
            }
        }
    }
}

fn ring(middle: Vec3, right: Vec3, up: Vec3) -> Vec<[Vec3; 2]> {
    let point = |i: usize| {
        let (sin, cos) = (i as f32 / RING as f32 * TAU).sin_cos();
        middle + right * cos + up * sin
    };
    (0..RING).map(|i| [point(i), point(i + 1)]).collect()
}

/// One of a tool, in every view that shows it.
pub fn draw_handle(handle: &Handle, painter: &Painter, sight: &Sight, canvases: &[Canvas]) {
    let color = handle.color;
    // From where a direction goes.
    let arm = |at| match handle.home {
        Some(Home::Direction(from)) => Some(Line {
            ends: [from, at],
            color,
        }),
        _ => None,
    };
    if let Some(at) = handle.seen(Eye::Near(sight.eye()), sight.reach(REACH)) {
        if let Some(ends) = arm(at).and_then(|line| sight.cut(&line)) {
            painter.line_segment(ends, Stroke::new(LINE, color));
        }
        if let Some(at) = sight.point(at) {
            self::handle(painter, at, color);
        }
    }
    for canvas in canvases {
        if let Some(at) = handle.seen(Eye::Far(canvas.along()), canvas.reach()) {
            arm(at).iter().for_each(|line| canvas.line(line, LINE));
            canvas.point(at, |painter, at| self::handle(painter, at, color));
        }
    }
}

fn handle(painter: &Painter, at: Pos2, color: Color32) {
    let square = |size| Rect::from_center_size(at, Vec2::splat(size * 2.0));
    painter.rect_filled(square(HANDLE + 1.5), 0.0, Color32::BLACK);
    painter.rect_filled(square(HANDLE), 0.0, color);
}

impl Shown {
    /// Of the light that is selected.
    pub(super) fn guides(&self, map: &Map) -> Option<Guides> {
        if self.lights.world == Some(SUN) {
            let marks = editor_api::marks(map);
            let mark = marks.iter().find(|mark| mark.thing == Thing::Sun)?;
            let line = self.line_of_world_light()?;
            return self.read_light(line, |map, _| {
                Some(Guides::sun(map.sun.as_ref()?, mark.middle()))
            });
        }
        let line = self.line?;
        self.read_light(line, |map, text| {
            let toward = option(text, "toward").map(|words| {
                let number = |i: usize| words.get(i)?.parse().ok();
                Vec3::from_array([0, 1, 2].map(|i| number(i).unwrap_or_default()))
            });
            Some(Guides::lamp(map.lights.first()?, toward))
        })
    }

    /// Reads a line as it will be after a change that has begun, or else as it is.
    fn read_light(
        &self,
        line: usize,
        read: impl Fn(&Map, &str) -> Option<Guides>,
    ) -> Option<Guides> {
        let drafts = self.light_drafts();
        let draft = drafts.iter().find(|(other, _)| *other == line);
        let old = self.map_text.lines().nth(line - 1)?;
        let texts = [draft.map(|(_, new)| &new[..]), Some(old)];
        texts.into_iter().flatten().find_map(|text| {
            // Its entity is not there.
            let text = &with_value(text, "entity", None).unwrap_or_else(|_| text.into());
            let alone = format!("isotope-map 1\nspawn at 0 0 0\n{text}");
            read(&map_text::parse(alone.as_bytes()).ok()?, text)
        })
    }
}
