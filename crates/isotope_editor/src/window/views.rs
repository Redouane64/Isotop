// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The map from above, from the front and from the right, next to the 3D view.

use super::flat::{self, Drawing, Place, Shape, Side};
use super::look::{Bounds, Look};
use super::marks::{color, color_of_light};
use super::title;
use super::tool::Hand;
use editor_api::{At, Kind, Line, Mouse};
use glam::{Vec2, Vec3};
use map_api::Map;
use ui_egui::egui::{
    Align2, Color32, FontId, Mesh, Painter, PointerButton, Pos2, Rect, Response, Sense, Stroke, Ui,
    emath::GuiRounding, vec2,
};
use world::EntityTypes;

const BACK: Color32 = Color32::from_rgb(18, 19, 22);
const GRID: Color32 = Color32::from_rgb(32, 34, 39);
/// Every tenth line of the grid, and the lines through 0.
const STRONG_GRID: Color32 = Color32::from_rgb(48, 51, 58);
const AXIS: Color32 = Color32::from_rgb(82, 86, 98);
const WORLD: Color32 = Color32::from_rgb(158, 162, 170);
pub const ENTITY: Color32 = Color32::from_rgb(80, 170, 255);
pub const SELECTED: Color32 = Color32::from_rgb(255, 135, 50);
const CAMERA: Color32 = Color32::from_rgb(255, 95, 190);

/// How close to a line a click has to be, in points.
pub const REACH: f32 = 5.0;
/// Width of what tools draw, in points.
pub const LINE: f32 = 2.0;
/// Between two views.
const GAP: f32 = 2.0;

#[derive(Default)]
pub struct Views {
    /// Of the open map, once it is loaded.
    drawings: Option<[Drawing; 3]>,
    /// Kept while the map changes.
    places: [Option<Place>; 3],
}

/// What the views did in a frame.
pub struct Drawn {
    /// The rest of the place, which is for the 3D view.
    pub rest: Rect,
    /// The entity that was clicked.
    pub clicked: Option<usize>,
    /// To draw more in front of them.
    pub canvases: Vec<Canvas>,
}

impl Views {
    pub fn follow(&mut self, map: &Map, types: &EntityTypes) {
        self.drawings = Some(Side::ALL.map(|side| Drawing::new(side, map, types)));
    }

    /// Before another map is opened.
    pub fn clear(&mut self) {
        (self.drawings, self.places) = (None, [None; 3]);
    }

    /// Moves them to the box.
    pub fn look_at(&mut self, (min, max): Bounds) {
        for (side, place) in Side::ALL.into_iter().zip(&mut self.places) {
            if let Some(place) = place {
                place.look_at(side.flat(min), side.flat(max));
            }
        }
    }

    /// Fills three quarters of `ui`. If there is a `tool`, it gets the left mouse
    /// button, and what that does is added to its list.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        map: &Map,
        look: &Look,
        selected: Option<usize>,
        mut tool: Option<(&mut Hand, &mut Vec<Mouse>)>,
    ) -> Drawn {
        let all = ui.available_rect_before_wrap();
        let size = ((all.size() - vec2(GAP, GAP)) / 2.0).max(vec2(1.0, 1.0));
        let quarter = |column: f32, row: f32| {
            let start = all.min + (size + vec2(GAP, GAP)) * vec2(column, row);
            Rect::from_min_size(start, size)
        };
        let (painter, border) = (ui.painter(), Stroke::new(GAP, AXIS));
        painter.vline(all.center().x, all.y_range(), border);
        painter.hline(all.x_range(), all.center().y, border);
        let mut clicked = None;
        let mut canvases = Vec::new();
        let quarters = [quarter(1.0, 0.0), quarter(0.0, 1.0), quarter(1.0, 1.0)];
        let views = self.places.iter_mut().zip(self.drawings.iter().flatten());
        for ((side, rect), (place, drawing)) in Side::ALL.into_iter().zip(quarters).zip(views) {
            let size = Vec2::new(rect.width(), rect.height());
            let place = place.get_or_insert_with(|| {
                let bounds = drawing.shapes.iter().map(|shape| (shape.min, shape.max));
                let all = bounds.reduce(|(a, b), (min, max)| (a.min(min), b.max(max)));
                let (min, max) = all.unwrap_or_default();
                Place::around(min, max, size)
            });
            place.size = size;
            let id = ui.scope_id().with(name(side));
            let response = ui.interact(rect, id, Sense::click_and_drag());
            move_with(ui, &response, place, tool.is_some());
            let reach = REACH / place.scale;
            if let Some((hand, found)) = &mut tool {
                let at = |p| At::Flat {
                    point: side.deep(place.to_map(from_middle(rect, p))),
                    along: side.along(),
                };
                hand.watch(ui, &response, reach, at, found);
            } else if response.clicked()
                && let Some(at) = response.interact_pointer_pos()
            {
                let at = place.to_map(from_middle(rect, at));
                clicked = drawing.pick(at, reach, selected).or(clicked);
            }
            let canvas = Canvas {
                painter: ui.painter().with_clip_rect(rect),
                middle: rect.center(),
                place: *place,
                side,
            };
            canvas.draw(map, drawing, look, selected);
            canvases.push(canvas);
        }
        Drawn {
            rest: quarter(0.0, 0.0),
            clicked,
            canvases,
        }
    }
}

fn name(side: Side) -> &'static str {
    match side {
        Side::Above => "From above",
        Side::Front => "From the front",
        Side::Right => "From the right",
    }
}

fn from_middle(rect: Rect, p: Pos2) -> Vec2 {
    let way = p - rect.center();
    Vec2::new(way.x, way.y)
}

fn move_with(ui: &Ui, response: &Response, place: &mut Place, has_tool: bool) {
    let way = response.drag_delta();
    let is_for_tool = has_tool && response.dragged_by(PointerButton::Primary);
    if !is_for_tool && way != vec2(0.0, 0.0) {
        place.drag(Vec2::new(way.x, way.y));
    }
    if let Some(pointer) = response.hover_pos() {
        let turned = ui.input(|input| input.smooth_scroll_delta().y);
        if turned != 0.0 {
            place.zoom((turned * 0.005).exp(), from_middle(response.rect, pointer));
        }
    }
}

fn lamp(painter: &Painter, at: Pos2, color: Color32) {
    painter.circle_filled(at, 3.0, color);
    painter.circle_stroke(at, 5.5, Stroke::new(1.0, color));
}

fn square(painter: &Painter, at: Pos2, color: Color32) {
    painter.rect_filled(Rect::from_center_size(at, vec2(7.0, 7.0)), 0.0, color);
}

pub struct Canvas {
    painter: Painter,
    /// Of the view on the screen.
    middle: Pos2,
    place: Place,
    side: Side,
}

impl Canvas {
    fn at(&self, p: Vec2) -> Pos2 {
        let p = self.place.to_screen(p);
        self.middle + vec2(p.x, p.y)
    }

    fn draw(&self, map: &Map, drawing: &Drawing, look: &Look, selected: Option<usize>) {
        let rect = self.painter.clip_rect();
        self.painter.rect_filled(rect, 0.0, BACK);
        let step = self.grid();
        let is_selected = |entity: Option<usize>| entity.is_some() && entity == selected;
        let (world, entities): (Vec<_>, Vec<_>) =
            (drawing.shapes.iter()).partition(|shape| shape.entity.is_none());
        let (chosen, others): (Vec<_>, Vec<_>) =
            (entities.into_iter()).partition(|shape| is_selected(shape.entity));
        self.outlines(&world, Stroke::new(1.0, WORLD));
        for (kind, shapes) in &drawing.unseen {
            let shapes: Vec<_> = shapes.iter().collect();
            self.outlines(&shapes, Stroke::new(1.0, color(*kind)));
        }
        self.outlines(&others, Stroke::new(1.0, ENTITY));
        self.outlines(&chosen, Stroke::new(2.0, SELECTED));
        for line in &drawing.paths {
            self.flat_line(*line, Stroke::new(1.0, color(Kind::Path)));
        }
        for light in &map.lights {
            if let Some(at) = self.visible(self.side.flat(light.position)) {
                lamp(&self.painter, at, color_of_light(light.color));
            }
        }
        for spawn in &map.spawns {
            let forward = Vec3::new(spawn.yaw.cos(), spawn.yaw.sin(), 0.0);
            self.arrow(spawn.position, forward, color(Kind::PlayerStart));
        }
        let font = FontId::proportional(12.0);
        for model in map.models.iter().filter(|model| model.shape.is_none()) {
            if let Some(at) = self.visible(self.side.flat(model.position)) {
                let color = color(Kind::Model);
                square(&self.painter, at, color);
                let beside = at + vec2(7.0, 0.0);
                self.painter.text(
                    beside,
                    Align2::LEFT_CENTER,
                    &model.name,
                    font.clone(),
                    color,
                );
            }
        }
        for mark in &drawing.marks {
            let Some(at) = self.visible(mark.at) else {
                continue;
            };
            let color = match is_selected(Some(mark.entity)) {
                true => SELECTED,
                false => color(mark.kind),
            };
            square(&self.painter, at, color);
            let text = title(&map.entities[mark.entity]);
            let beside = at + vec2(7.0, 0.0);
            self.painter
                .text(beside, Align2::LEFT_CENTER, text, font.clone(), color);
        }
        self.arrow(look.eye, look.forward(), CAMERA);
        let text = format!("{}, grid {step} m", name(self.side));
        let corner = rect.min + vec2(6.0, 4.0);
        self.painter
            .text(corner, Align2::LEFT_TOP, text, font, WORLD);
    }

    pub fn line(&self, line: &Line, width: f32) {
        let flat = line.ends.map(|p| self.side.flat(p));
        self.flat_line(flat, Stroke::new(width, line.color));
    }

    fn flat_line(&self, line: flat::Line, stroke: Stroke) {
        if let Some(ends) = self.place.cut(line) {
            self.painter.line_segment(ends.map(|p| self.at(p)), stroke);
        }
    }

    /// The axis that it looks along.
    pub fn along(&self) -> usize {
        self.side.along()
    }

    /// As in `Mouse`.
    pub fn reach(&self) -> f32 {
        REACH / self.place.scale
    }

    /// What is under a point of the screen.
    pub fn at_pointer(&self, p: Pos2) -> At {
        At::Flat {
            point: self
                .side
                .deep(self.place.to_map(from_middle(self.painter.clip_rect(), p))),
            along: self.along(),
        }
    }

    /// Where a place is on the screen, also beside the view.
    pub fn place(&self, p: Vec3) -> Pos2 {
        self.at(self.side.flat(p))
    }

    pub fn painter(&self) -> &Painter {
        &self.painter
    }

    /// Draws something at a place, if that is in view.
    pub fn point(&self, place: Vec3, draw: impl FnOnce(&Painter, Pos2)) {
        if let Some(at) = self.visible(self.side.flat(place)) {
            draw(&self.painter, at);
        }
    }

    fn visible(&self, p: Vec2) -> Option<Pos2> {
        // Its mark can be larger than the place.
        let margin = Vec2::splat(20.0 / self.place.scale);
        let is_visible = self.place.shows(p - margin, p + margin);
        is_visible.then(|| self.at(p))
    }

    /// Returns the metres between two lines.
    fn grid(&self) -> f32 {
        let rect = self.painter.clip_rect();
        let step = self.place.grid();
        let (low, high) = self.place.bounds();
        let mut lines = Vec::new();
        for axis in 0..2 {
            for i in (low[axis] / step).ceil() as i32..=(high[axis] / step).floor() as i32 {
                let (strength, color) = match i {
                    0 => (2, AXIS),
                    _ if i % 10 == 0 => (1, STRONG_GRID),
                    _ => (0, GRID),
                };
                lines.push((strength, axis, i as f32 * step, color));
            }
        }
        lines.sort_by_key(|(strength, ..)| *strength);
        for (_, axis, at, color) in lines {
            let at = self.at(Vec2::splat(at));
            let stroke = Stroke::new(1.0, color);
            if axis == 0 {
                self.painter.vline(at.x, rect.y_range(), stroke);
            } else {
                self.painter.hline(rect.x_range(), at.y, stroke);
            }
        }
        step
    }

    fn outlines(&self, shapes: &[&Shape], stroke: Stroke) {
        let place = self.place;
        let pixels = self.painter.pixels_per_point();
        // Most lines are straight, and egui needs far longer for its smooth ones.
        let mut straight = Mesh::default();
        let mut fill = |a: Pos2, b: Pos2| {
            let rect = Rect::from_two_pos(a, b).expand(stroke.width / 2.0);
            straight.add_colored_rect(rect.round_to_pixels(pixels), stroke.color);
        };
        for shape in shapes.iter().filter(|s| place.shows(s.min, s.max)) {
            let size = (shape.max - shape.min) * place.scale;
            if size.max_element() < 2.0 {
                // Its lines would be drawn on top of each other.
                fill(self.at(shape.min), self.at(shape.max));
                continue;
            }
            for [a, b] in shape.lines.iter().filter_map(|line| place.cut(*line)) {
                let [a, b] = [a, b].map(|p| self.at(p));
                if a.x == b.x || a.y == b.y {
                    fill(a, b);
                } else {
                    self.painter.line_segment([a, b], stroke);
                }
            }
        }
        self.painter.add(straight);
    }

    /// Someone who looks along `forward`.
    fn arrow(&self, position: Vec3, forward: Vec3, color: Color32) {
        if let Some(at) = self.visible(self.side.flat(position)) {
            let way = self.side.flat(forward) * 18.0;
            self.painter.circle_filled(at, 4.0, color);
            // Shorter if they look towards us or away from us.
            if way.length() > 5.0 {
                let stroke = Stroke::new(2.0, color);
                self.painter.arrow(at, vec2(way.x, -way.y), stroke);
            }
        }
    }
}
