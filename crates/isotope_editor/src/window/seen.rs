// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Tells an agent what the person sees. `view.rs` has the command for that.

use super::*;
use crate::maps::rounded;
use crate::view::{Kind, Met, Owner, Thing, View as Seen, failed};
use editor_api::{At, Thing as Marked, marks};
use map_api::MAX_COORDINATE;

/// Neither side of the view may be smaller, in pixels.
const MIN_SIZE: u32 = 32;
/// Pictures are halved, or more, until they are no larger.
const MAX_SIZE: [u32; 2] = [1920, 1200];
/// Of what is selected.
const MAX_THINGS: usize = 100;

/// The 3D view in the window, in points.
pub struct Sees<'a> {
    pub look: &'a Look,
    pub sight: Sight,
    /// The part that no panel covers.
    pub free: egui::Rect,
    /// If it is in that part.
    pub pointer: Option<egui::Pos2>,
    pub has_2d_views: bool,
}

/// Why nothing can be seen while a file is in front of the map.
pub fn hidden() -> Error {
    failed(
        "the person has a file open in front of the map",
        "ask them to choose the tab 3D view, or try again later",
    )
}

impl Shown {
    pub(super) fn seen(&self, sees: &Sees) -> Result<Seen, Error> {
        let Some(map) = &self.map else {
            let why = self.broken.as_deref().unwrap_or("it is still being read");
            return Err(failed(
                &format!("the window does not show the map {} yet: {why}", self.name),
                "wait a moment, or repair the map",
            ));
        };
        let met = |p| self.met(map, sees, p);
        let (selection, selected_count) = self.selected_things(map);
        let has_light = self.preparing.is_none();
        let is_drawn = has_light || matches!(self.preparing, Some(FINAL_LIGHT | STOPPED));
        Ok(Seen {
            folder: self.project.clone().unwrap_or_default(),
            map: self.name.clone(),
            revision: self.map_revision.clone(),
            position: rounded(sees.look.eye),
            facing: thousandths(sees.look.yaw.to_degrees()),
            pitch: thousandths(sees.look.pitch.to_degrees()),
            selection,
            selected_count,
            middle: met(sees.free.center()),
            pointer: sees.pointer.and_then(met),
            is_newest: is_drawn && self.broken.is_none(),
            is_light_final: has_light && self.broken.is_none(),
            state: self.doing(),
            problem: self.broken.clone(),
            has_2d_views: sees.has_2d_views,
        })
    }

    /// The last ones of what is selected, and how many there are.
    pub(super) fn selected_things(&self, map: &Map) -> (Vec<Thing>, usize) {
        // What Properties shows. The line of the tool can be of something else.
        let own = |line: &usize| self.entity.is_none() || entity_on(map, *line) == self.entity;
        let lines = if let Some(line) = self.line_of_world_light() {
            vec![line]
        } else if self.line.filter(own).is_some() {
            self.selected_lines()
        } else {
            let entity = self.entity.and_then(|i| map.entities.get(i));
            entity.and_then(|entity| entity.line).into_iter().collect()
        };
        let last = &lines[lines.len().saturating_sub(MAX_THINGS)..];
        let things = last.iter().filter_map(|line| self.thing(map, *line));
        (things.collect(), lines.len())
    }

    /// What is nearest at a point of the window: a shape, or the mark of something that
    /// players can't see. Marks behind a shape don't count, although they shine through.
    fn met(&self, map: &Map, sees: &Sees, p: egui::Pos2) -> Option<Met> {
        let shape = self.shape_at(map, sees, p);
        let mark = self.marks.pick(&sees.sight, p, |_| false).and_then(|mark| {
            let middle = mark.middle();
            let distance = middle.distance(sees.look.eye);
            let line = match mark.thing {
                Marked::Sun => light::find_world(&self.map_text, light::SUN)?.0,
                _ => mark.line?,
            };
            Some(Met {
                thing: self.thing(map, line)?,
                point: rounded(middle),
                distance: thousandths(distance),
                side: None,
                texture: None,
            })
        });
        let distance = |met: &Option<Met>| met.as_ref().map_or(f64::INFINITY, |met| met.distance);
        if distance(&mark) < distance(&shape) {
            mark
        } else {
            shape
        }
    }

    fn shape_at(&self, map: &Map, sees: &Sees, p: egui::Pos2) -> Option<Met> {
        let At::Ray { from, direction } = sees.sight.at(p) else {
            return None;
        };
        let far = direction * 4.0 * MAX_COORDINATE;
        let moving = map.movers.iter().flat_map(|mover| &mover.brushes);
        let brushes = map.brushes.iter().chain(moving);
        let shapes = brushes.filter_map(|brush| {
            let (share, normal) = brush.hit(from, far)?;
            let mut faces = brush.faces().iter();
            let face = faces.find(|face| face.plane.normal == normal);
            Some((share, brush.line, face))
        });
        // As a click, so through the gaps of a chair. A model has no sides.
        let models = map.models.iter();
        let models = models.filter_map(|m| Some((m.hit(from, far)?.0, m.line, None)));
        let hits = shapes.chain(models);
        let (share, line, face) = hits.min_by(|a, b| a.0.total_cmp(&b.0))?;
        Some(Met {
            thing: self.thing(map, line?)?,
            point: rounded(from + far * share),
            distance: thousandths(far.length() * share),
            side: face.and_then(|face| face.side.as_deref().map(String::from)),
            texture: face.and_then(|face| map.textures.get(face.paint.texture).cloned()),
        })
    }

    /// What a line of the map makes.
    fn thing(&self, map: &Map, line: usize) -> Option<Thing> {
        let at = Some(line);
        let owner = entity_on(map, line).map(|i| &map.entities[i]);
        let mark = marks(map).into_iter().find(|mark| mark.line == at);
        let kind = match mark.map(|mark| mark.thing) {
            Some(Marked::Light(_)) => Kind::Light,
            Some(Marked::Spawn(_)) => Kind::Spawn,
            Some(Marked::Entity(_)) => Kind::Entity,
            Some(Marked::Ladder(_) | Marked::Force(_) | Marked::Sun | Marked::Path(_)) => {
                Kind::Shape
            }
            Some(Marked::Model(_)) => Kind::Model,
            None if self.is_world_light(line) => Kind::Light,
            None if owner.is_some_and(|entity| entity.line == at) => Kind::Entity,
            None if map.models.iter().any(|model| model.line == at) => Kind::Model,
            None => Kind::Shape,
        };
        Some(Thing {
            kind,
            line: at,
            text: self.map_text.lines().nth(line - 1).map(String::from),
            entity: owner.map(|entity| Owner {
                type_name: entity.type_name.clone(),
                name: (entity.properties.iter())
                    .find(|(name, _)| name == "name")
                    .map(|(_, name)| name.clone()),
                line: entity.line,
            }),
        })
    }
}

pub fn thousandths(n: f32) -> f64 {
    (f64::from(n) * 1000.0).round() / 1000.0
}

/// Draws a frame and returns the part of it in `area`, which is in pixels.
pub fn picture(
    renderer: &mut dyn Renderer,
    frame: &Frame,
    area: egui::Rect,
) -> Result<Image, Error> {
    renderer.render(frame).map_err(Error::failed)?;
    let whole = renderer.capture().map_err(Error::failed)?;
    let pixel = |n: f32, end: u32| (n.round().max(0.0) as u32).min(end);
    let (left, right) = (
        pixel(area.min.x, whole.width),
        pixel(area.max.x, whole.width),
    );
    let (top, bottom) = (
        pixel(area.min.y, whole.height),
        pixel(area.max.y, whole.height),
    );
    let size = [right.saturating_sub(left), bottom.saturating_sub(top)];
    if size.iter().any(|n| *n < MIN_SIZE) {
        return Err(failed(
            "the window is so small that nothing of the map can be seen",
            "ask the person to make the window of the editor larger, or its panels smaller",
        ));
    }
    let step = [0, 1].map(|i| size[i].div_ceil(MAX_SIZE[i]));
    let step = step[0].max(step[1]);
    let [width, height] = size.map(|n| n / step);
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for (y, x) in (0..height).flat_map(|y| (0..width).map(move |x| (y, x))) {
        let (x, y) = (left + x * step, top + y * step);
        let mut sum = [0; 4];
        for (y, x) in (y..y + step).flat_map(|y| (x..x + step).map(move |x| (y, x))) {
            let start = (y as usize * whole.width as usize + x as usize) * 4;
            let pixel = &whole.rgba[start..start + 4];
            sum.iter_mut()
                .zip(pixel)
                .for_each(|(sum, n)| *sum += u32::from(*n));
        }
        rgba.extend(sum.map(|n| (n / (step * step)) as u8));
    }
    Ok(Image {
        width,
        height,
        rgba,
    })
}
