// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Draws the handles of a tool that move, rotate and scale, and its label, in every view.

use super::tool::Sight;
use super::views::{Canvas, REACH};
use editor_api::{Action, Eye, Form, Gizmo, Handle, Home, Mouse, Part, Piece};
use glam::Vec3;
use ui_egui::egui::{
    Color32, CursorIcon, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, Vec2, pos2,
    vec2,
};

/// Of the lines, in points.
const WIDTH: f32 = 3.0;
/// How far the dark edge around everything reaches, so that it can be seen in front of any
/// map.
const EDGE: f32 = 1.5;
const EDGE_COLOR: Color32 = Color32::from_rgb(12, 13, 16);
/// Between a label and what it is beside.
const GAP: f32 = 12.0;
const LABEL: Color32 = Color32::from_rgba_premultiplied(18, 19, 22, 235);

/// What the tool shows in front of the map.
#[derive(Default)]
pub struct InFront {
    pub gizmo: Option<(Gizmo, Option<Part>)>,
    pub label: Option<(Vec3, String)>,
    pub handles: Vec<Handle>,
}

impl InFront {
    /// `pointer` is where the pointer is if it is free to press something in the 3D view or
    /// in a 2D one.
    pub fn draw(
        &self,
        ui: &Ui,
        painter: &Painter,
        sight: &Sight,
        canvases: &[Canvas],
        pointer: Option<Pos2>,
    ) {
        let mut lit = None;
        if let Some((gizmo, held)) = &self.gizmo {
            let hovered = || gizmo.pick(&mouse(painter, sight, canvases, pointer?)?);
            lit = held.or_else(hovered);
            if lit.is_some() {
                ui.set_cursor_icon(match held {
                    Some(_) => CursorIcon::Grabbing,
                    None => CursorIcon::Grab,
                });
            }
        }
        let (eye, reach) = (Eye::Near(sight.eye()), sight.reach(REACH));
        self.draw_in(painter, (eye, reach), lit, |p| sight.ahead(p));
        for canvas in canvases {
            let (eye, reach) = (Eye::Far(canvas.along()), canvas.reach());
            let place = |p| Some(canvas.place(p));
            self.draw_in(canvas.painter(), (eye, reach), lit, place);
        }
    }

    fn draw_in(
        &self,
        painter: &Painter,
        (eye, reach): (Eye, f32),
        lit: Option<Part>,
        on_screen: impl Fn(Vec3) -> Option<Pos2>,
    ) {
        let mut covered = Rect::NOTHING;
        if let Some((gizmo, _)) = &self.gizmo {
            let pieces = gizmo.pieces(eye, reach, lit);
            for pieces in pieces.chunk_by(|a, b| a.part == b.part) {
                covered |= draw(painter, pieces, &on_screen);
            }
        }
        // The label must not hide one that shows a direction, right past the arrows.
        for handle in &self.handles {
            if let Some(Home::Direction(from)) = handle.home
                && let Some(at) = handle.seen(eye, reach)
                && let (Some(from), Some(at)) = (on_screen(from), on_screen(at))
            {
                covered |= Rect::from_two_pos(from, at).expand(super::guides::HANDLE);
            }
        }
        if let Some((at, text)) = &self.label
            && let Some(at) = on_screen(*at).filter(|at| painter.clip_rect().contains(*at))
        {
            label(painter, at, text, covered);
        }
    }
}

/// The pointer in the view that it is in.
fn mouse(painter: &Painter, sight: &Sight, canvases: &[Canvas], at: Pos2) -> Option<Mouse> {
    let (at, reach) = if painter.clip_rect().contains(at) {
        (sight.at(at), sight.reach(REACH))
    } else {
        let mut canvases = canvases.iter();
        let canvas = canvases.find(|canvas| canvas.painter().clip_rect().contains(at))?;
        (canvas.at_pointer(at), canvas.reach())
    };
    Some(Mouse {
        action: Action::Move,
        at,
        reach,
        has_shift: false,
    })
}

/// Draws one part, and returns the place that it covers.
fn draw(painter: &Painter, pieces: &[Piece], on_screen: impl Fn(Vec3) -> Option<Pos2>) -> Rect {
    let (mut edges, mut inside) = (Vec::new(), Vec::new());
    let mut covered = Rect::NOTHING;
    for Piece { form, color, .. } in pieces {
        let (Form::Line(places) | Form::Solid(places)) = form;
        // Right in front of the camera, there would be nothing to use.
        let Some(points) = places
            .iter()
            .map(|p| on_screen(*p))
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        covered |= Rect::from_points(&points);
        let edge = EDGE_COLOR.gamma_multiply(f32::from(color.a()) / 255.0);
        if let Form::Line(_) = form {
            let line = |width, color| Shape::line(points.clone(), Stroke::new(width, color));
            edges.push(line(WIDTH + 2.0 * EDGE, edge));
            inside.push(line(WIDTH, *color));
        } else {
            let outline = outline(points);
            let stroke = Stroke::new(2.0 * EDGE, edge);
            // A closed line would get long spikes where two sides almost meet.
            for (i, &corner) in outline.iter().enumerate() {
                let next = outline[(i + 1) % outline.len()];
                edges.push(Shape::line_segment([corner, next], stroke));
                edges.push(Shape::circle_filled(corner, EDGE, edge));
            }
            inside.push(Shape::convex_polygon(outline, *color, Stroke::NONE));
        }
    }
    painter.extend(edges.into_iter().chain(inside));
    covered.expand(WIDTH / 2.0 + EDGE)
}

/// The corners of the smallest convex shape around some points, in order.
fn outline(mut points: Vec<Pos2>) -> Vec<Pos2> {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let half = |points: &mut dyn Iterator<Item = &Pos2>| {
        let mut half: Vec<Pos2> = Vec::new();
        for &p in points {
            while let [.., a, b] = half[..]
                && (b - a).rot90().dot(p - b) >= 0.0
            {
                half.pop();
            }
            half.push(p);
        }
        // The other half begins with it.
        half.pop();
        half
    };
    let mut all = half(&mut points.iter());
    all.extend(half(&mut points.iter().rev()));
    all
}

fn label(painter: &Painter, at: Pos2, text: &str, gizmo: Rect) {
    let font = FontId::proportional(14.0);
    let text = painter.layout_no_wrap(text.into(), font, Color32::WHITE);
    let view = painter.clip_rect().shrink(4.0);
    let place = beside(at, text.size() + vec2(14.0, 8.0), gizmo, view);
    let border = Stroke::new(1.0, Color32::from_gray(90));
    painter.rect(place, 4.0, LABEL, border, StrokeKind::Inside);
    painter.galley(place.min + vec2(7.0, 4.0), text, Color32::WHITE);
}

/// Where a label goes: beside its place, but not in front of the gizmo, and never outside
/// of the view. In a narrow view, it goes below the gizmo or above it.
fn beside(at: Pos2, size: Vec2, gizmo: Rect, view: Rect) -> Rect {
    let from = |left: f32| Rect::from_min_size(pos2(left, at.y - size.y / 2.0), size);
    let mut place = from(at.x + GAP);
    if place.expand(GAP / 2.0).intersects(gizmo) {
        let right = from(gizmo.right() + GAP);
        let left = from(gizmo.left() - GAP - size.x);
        let down = |top: f32| Rect::from_min_size(pos2(at.x - size.x / 2.0, top), size);
        let below = down(gizmo.bottom() + GAP);
        place = if right.right() <= view.right() {
            right
        } else if left.left() >= view.left() {
            left
        } else if below.bottom() <= view.bottom() {
            below
        } else {
            down(gizmo.top() - GAP - size.y)
        };
    }
    let corner = place.min.min(view.max - size).max(view.min);
    Rect::from_min_size(corner.round(), size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outline_has_only_the_corners_on_the_outside() {
        let square = [
            (4.0, 4.0),
            (0.0, 0.0),
            (2.0, 1.0),
            (4.0, 0.0),
            (2.0, 0.0),
            (0.0, 4.0),
        ];
        let found = outline(square.map(|(x, y)| pos2(x, y)).to_vec());
        let corners = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)];
        let mut corners = corners.map(|(x, y)| pos2(x, y));
        if found[1] != corners[1] {
            corners[1..].reverse();
        }
        assert_eq!(found, corners);
        // From its edge, a square is only a line.
        let line = [1.0, 3.0, 1.0, 2.0].map(|x| pos2(x, x));
        assert_eq!(outline(line.to_vec()), [line[0], line[1]]);
    }

    #[test]
    fn a_label_is_beside_the_gizmo_and_inside_the_view() {
        let view = Rect::from_min_max(pos2(0.0, 0.0), pos2(500.0, 300.0));
        let size = vec2(80.0, 20.0);
        // Too narrow for both beside each other.
        let narrow = Rect::from_min_max(pos2(0.0, 0.0), pos2(150.0, 300.0));
        for y in [5.0, 150.0, 295.0] {
            let at = pos2(50.0, y);
            let gizmo = Rect::from_min_max(at - vec2(5.0, 90.0), at + vec2(90.0, 5.0));
            let place = beside(at, size, gizmo, narrow);
            assert!(
                narrow.contains_rect(place) && !place.intersects(gizmo),
                "{at}"
            );
        }
        for x in [10.0, 150.0, 250.0, 350.0, 440.0] {
            for y in [5.0, 150.0, 295.0] {
                let at = pos2(x, y);
                let gizmo = Rect::from_min_max(at - vec2(5.0, 90.0), at + vec2(90.0, 5.0));
                let place = beside(at, size, gizmo, view);
                assert!(
                    view.contains_rect(place) && !place.intersects(gizmo),
                    "{at}"
                );
                // Without a gizmo, it is right there.
                let place = beside(at, size, Rect::NOTHING, view);
                assert!(place.distance_to_pos(at) <= GAP || x > 400.0, "{at}");
            }
        }
    }
}
