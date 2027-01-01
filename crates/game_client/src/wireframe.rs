// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Draws debugging shapes as thin lines, and their labels.
//!
//! Renderers know no lines. Each one is a flat quad that faces the camera and is as wide
//! as a few pixels, wherever it is.

use crate::scene::STILL;
use crate::view::View;
use debug_shapes::{Color, Form, MAX_LABEL, Shape};
use glam::{Mat4, Quat, Vec2, Vec3, vec2};
use render_api::*;
use std::f32::consts::TAU;
use ui::{Rect, TextStyle, Ui};

/// In one frame, and only those in view. Later ones are left out.
const MAX_LINES: usize = 16384;
/// Lines that one draw has.
const BATCH: usize = 64;
/// Each needs a draw of its own. Shapes with yet another get the one that is closest to it.
const MAX_COLORS: usize = 64;
/// Lines around a sphere, for each of its three circles.
const CIRCLE: usize = 24;
/// Half the width of a line, in pixels.
const HALF_WIDTH: f32 = 1.0;
/// Lines come closer to the eye by this share of their distance, so that they don't flicker
/// on the surfaces that they lie on.
const CLOSER: f32 = 0.005;
/// Nothing that close to the eye is drawn. In multiples of `Camera::near`.
const NEAR: f32 = 1.5;
/// Further away from the eye than any map reaches, in metres.
const MAX_PLACE: f32 = 1e6;

/// Those closest to the eye.
const MAX_LABELS: usize = 200;
/// How often a label moves up to make room for others.
const MAX_MOVES: usize = 32;
const LABEL_SIZE: f32 = 12.0;
const LABEL_BOX: ui::Color = [0, 0, 0, 170];
/// From the place of a label up to its box, in units.
const LABEL_GAP: f32 = 4.0;

/// What draws the lines. Keep it for as long as the renderer.
pub struct Wireframe {
    /// As many quads as a batch has. Each draw replaces their corners.
    mesh: MeshId,
    white: TextureId,
    /// The corners of the quads of each color, four for each.
    colors: Vec<(Color, Vec<ModelVertex>)>,
}

impl Wireframe {
    pub fn new(renderer: &mut dyn Renderer) -> Result<Self, RenderError> {
        let quads = 0..BATCH as u32;
        let indices: Vec<u32> = quads
            .flat_map(|quad| [0, 1, 2, 0, 2, 3].map(|corner| quad * 4 + corner))
            .collect();
        let mesh = renderer.create_model_mesh(&ModelMeshData {
            vertices: &[corner(Vec3::ZERO); BATCH * 4],
            indices: &indices,
            colors: &[],
        })?;
        let white = renderer.create_texture(&TextureData {
            width: 1,
            height: 1,
            rgba: &[255; 4],
            wrap: Wrap::Clamp,
            has_smaller: false,
        })?;
        Ok(Self {
            mesh,
            white,
            colors: Vec::new(),
        })
    }

    /// The lines of all shapes, to draw together with the map. `height` is that of the
    /// picture in pixels, and `aspect` its width through its height.
    pub fn draws<'a, 's>(
        &'a mut self,
        camera: &Camera,
        height: f32,
        aspect: f32,
        shapes: impl Iterator<Item = &'s Shape>,
    ) -> Vec<Draw<'a>> {
        self.colors.clear();
        let view = View::new(camera, aspect);
        let eye = Eye::new(camera, height, aspect);
        let mut left = MAX_LINES;
        for shape in shapes {
            if left == 0 {
                break;
            }
            if !bounds(&shape.form).is_some_and(|bounds| view.shows(bounds)) {
                continue;
            }
            let mut color = None;
            lines(&shape.form, |from, to| {
                if left == 0 {
                    return;
                }
                if let Some(quad) = eye.quad(from, to, shape.in_front) {
                    let color =
                        *color.get_or_insert_with(|| index_of(&mut self.colors, shape.color));
                    self.colors[color].1.extend(quad.map(corner));
                    left -= 1;
                }
            });
        }
        let mut draws = Vec::new();
        for (color, corners) in &mut self.colors {
            // What is left of the last batch are quads without a size.
            let last = *corners.last().expect("a color has a line");
            corners.resize(corners.len().next_multiple_of(BATCH * 4), last);
            let material = Material::Model {
                albedo: self.white,
                color: [0.0, 0.0, 0.0, 1.0],
                glow: Vec3::from(color.map(f32::from)) / 255.0,
                glow_map: None,
                both_sides: false,
                transparency: Transparency::None,
                light: ModelLight {
                    towards: Vec3::Z,
                    shadow: Vec3::ZERO,
                    direct: Vec3::ZERO,
                },
            };
            draws.extend(corners.chunks(BATCH * 4).map(|vertices| Draw {
                mesh: self.mesh,
                material,
                transform: Mat4::IDENTITY,
                bones: &STILL[..1],
                vertices,
                lights: 0,
            }));
        }
        draws
    }
}

/// Where this color is in the list, or the one that is used instead.
fn index_of(colors: &mut Vec<(Color, Vec<ModelVertex>)>, color: Color) -> usize {
    let far = |other: Color| -> u32 {
        let parts = color.into_iter().zip(other);
        parts.map(|(a, b)| u32::from(a.abs_diff(b)).pow(2)).sum()
    };
    let closest = (0..colors.len()).min_by_key(|&i| far(colors[i].0));
    match closest {
        Some(i) if colors[i].0 == color || colors.len() == MAX_COLORS => i,
        _ => {
            colors.push((color, Vec::new()));
            colors.len() - 1
        }
    }
}

fn corner(at: Vec3) -> ModelVertex {
    ModelVertex {
        position: at.to_array(),
        normal: [0.0, 0.0, 1.0],
        uv: [0.5; 2],
        bones: [0; 4],
        weights: [u16::MAX, 0, 0, 0],
    }
}

/// A box that is large enough for it. `None` if it has no lines.
fn bounds(form: &Form) -> Option<(Vec3, Vec3)> {
    let (center, radius) = match *form {
        Form::Line { from, to } => return Some((from.min(to), from.max(to))),
        Form::Box { center, half, .. } => (center, half.length()),
        // Its circles lie on it.
        Form::Sphere { center, radius } => (center, radius),
        Form::Label { .. } => return None,
    };
    Some((center - radius, center + radius))
}

fn lines(form: &Form, mut line: impl FnMut(Vec3, Vec3)) {
    match *form {
        Form::Line { from, to } => line(from, to),
        Form::Box {
            center,
            half,
            rotation,
        } => {
            // A packet can have any numbers.
            let length = rotation.length();
            let rotation = match length.is_normal() {
                true => rotation / length,
                false => Quat::IDENTITY,
            };
            let corner = |i: usize| {
                let side = |axis: usize| if i >> axis & 1 == 0 { -1.0 } else { 1.0 };
                center + rotation * (half * Vec3::new(side(0), side(1), side(2)))
            };
            for axis in 0..3 {
                for from in (0..8).filter(|i| i >> axis & 1 == 0) {
                    line(corner(from), corner(from | 1 << axis));
                }
            }
        }
        Form::Sphere { center, radius } => {
            let at = |i: usize| Vec2::from_angle(i as f32 / CIRCLE as f32 * TAU) * radius;
            for (x, y) in [(Vec3::X, Vec3::Y), (Vec3::Y, Vec3::Z), (Vec3::Z, Vec3::X)] {
                let at = |i| center + x * at(i).x + y * at(i).y;
                (0..CIRCLE).for_each(|i| line(at(i), at(i + 1)));
            }
        }
        Form::Label { .. } => {}
    }
}

/// Knows where something is in the picture.
///
/// It measures places from the eye: to the right, up, and the distance along the way that the
/// camera looks. Divided by that distance, the first two are the place in the picture.
struct Eye {
    position: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    /// From the middle of the picture to its right and upper edge, at a distance of 1.
    edge: Vec2,
    /// Half the width of a line, at a distance of 1.
    half_width: f32,
    near: f32,
    far: f32,
}

impl Eye {
    fn new(camera: &Camera, height: f32, aspect: f32) -> Self {
        let view = camera.view();
        let high = (camera.fov_y / 2.0).tan();
        Self {
            position: camera.position,
            right: view.row(0).truncate(),
            up: view.row(1).truncate(),
            forward: -view.row(2).truncate(),
            edge: vec2(high * aspect, high),
            half_width: HALF_WIDTH * 2.0 * high / height.max(1.0),
            near: camera.near * NEAR,
            far: camera.far,
        }
    }

    fn measure(&self, place: Vec3) -> Vec3 {
        let way = place - self.position;
        Vec3::new(way.dot(self.right), way.dot(self.up), way.dot(self.forward))
    }

    /// The part of a line that is in the picture, from the eye.
    fn clip(&self, from: Vec3, to: Vec3) -> Option<[Vec3; 2]> {
        let (from, to) = (self.measure(from), self.measure(to));
        // Also refuses what is not a number.
        let is_usable = |place: Vec3| place.abs().cmple(Vec3::splat(MAX_PLACE)).all();
        if !is_usable(from) || !is_usable(to) {
            return None;
        }
        // The ends of a line that leaves the picture stay outside.
        let edge = self.edge + 4.0 * self.half_width;
        // Six numbers that are all positive inside.
        let inside = |p: Vec3| {
            let wide = edge * p.z;
            [
                p.z - self.near,
                self.far - p.z,
                wide.x - p.x,
                wide.x + p.x,
                wide.y - p.y,
                wide.y + p.y,
            ]
        };
        let (mut start, mut end) = (0.0_f32, 1.0_f32);
        for (a, b) in inside(from).into_iter().zip(inside(to)) {
            match (a >= 0.0, b >= 0.0) {
                (true, true) => {}
                (false, false) => return None,
                (false, true) => start = start.max(a / (a - b)),
                (true, false) => end = end.min(a / (a - b)),
            }
        }
        (start <= end).then(|| [start, end].map(|share| from.lerp(to, share)))
    }

    /// The corners of what shows a line, in the world and counter-clockwise.
    fn quad(&self, from: Vec3, to: Vec3, in_front: bool) -> Option<[Vec3; 4]> {
        let ends = self.clip(from, to)?;
        // Rounding can put an end that was cut a tiny bit too close.
        let [a, b] = ends.map(|end| end.truncate() / end.z.max(self.near));
        // One that points at the eye is a dot.
        let along = (b - a).try_normalize().unwrap_or(Vec2::X) * self.half_width;
        let side = along.perp();
        // Moving something along its ray does not change where it is in the picture.
        let [near, far] = ends.map(|end| match in_front {
            true => self.near,
            false => (end.z * (1.0 - CLOSER)).max(self.near),
        });
        let place = |at: Vec2, distance: f32| {
            let way = self.right * at.x + self.up * at.y + self.forward;
            self.position + way * distance
        };
        let corners = [
            place(a - along - side, near),
            place(b + along - side, far),
            place(b + along + side, far),
            place(a - along + side, near),
        ];
        corners.iter().all(|c| c.is_finite()).then_some(corners)
    }

    /// From (-1, -1) at the lower left of the picture to (1, 1), and the distance. `None` if
    /// it is not in the picture.
    fn project(&self, place: Vec3) -> Option<(Vec2, f32)> {
        let place = self.measure(place);
        let at = place.truncate() / place.z / self.edge;
        let is_seen = place.z >= self.near && at.abs().cmple(Vec2::ONE).all();
        is_seen.then_some((at, place.z))
    }
}

/// Writes the labels on top of the picture.
pub fn labels<'s>(
    ui: &mut Ui,
    screen: Rect,
    camera: &Camera,
    shapes: impl Iterator<Item = &'s Shape>,
) {
    let size = screen.size();
    let eye = Eye::new(camera, size.y, size.x / size.y.max(1.0));
    let seen = shapes.filter_map(|shape| match &shape.form {
        Form::Label { at, text } if !text.trim().is_empty() => {
            let (at, distance) = eye.project(*at)?;
            let at = screen.min + size * (vec2(at.x, -at.y) + 1.0) / 2.0;
            Some((distance, at, text, shape.color))
        }
        _ => None,
    });
    let mut seen: Vec<_> = seen.collect();
    // Equally far ones stay as listed, or they would change places all the time.
    seen.sort_by(|a, b| a.0.total_cmp(&b.0));
    seen.truncate(MAX_LABELS);
    let mut taken = Vec::new();
    for (_, at, text, [r, g, b]) in seen {
        let style = TextStyle {
            size: LABEL_SIZE,
            color: [r, g, b, 255],
            ..TextStyle::default()
        };
        // A server may have written it.
        let text = ui::untrusted(text, MAX_LABEL);
        let size = ui.measure(&text, &style, size.x) + vec2(6.0, 2.0);
        let Some(area) = free_place(screen, at, size, &taken) else {
            continue;
        };
        taken.push(area);
        ui.fill(area, LABEL_BOX);
        let inner = Rect::new(area.min + vec2(3.0, 1.0), size);
        ui.text(inner, &text, &style);
    }
}

/// Where a label of this size fits above its place and above those that are there already.
/// `None` if there are too many.
fn free_place(screen: Rect, at: Vec2, size: Vec2, taken: &[Rect]) -> Option<Rect> {
    let corner = vec2(at.x - size.x / 2.0, at.y - size.y - LABEL_GAP);
    let mut area = Rect::new(corner.max(screen.min), size);
    for _ in 0..MAX_MOVES {
        let overlaps = |other: &&Rect| area.overlap(other).size().min_element() > 0.0;
        let Some(other) = taken.iter().find(overlaps) else {
            return (area.max.y > screen.min.y).then_some(area);
        };
        area = Rect::new(vec2(area.min.x, other.min.y - size.y - 1.0), size);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::camera;

    const HEIGHT: f32 = 360.0;
    const ASPECT: f32 = 16.0 / 9.0;

    fn eye() -> Eye {
        Eye::new(&view(), HEIGHT, ASPECT)
    }

    /// Somewhere, looking anywhere.
    fn view() -> Camera {
        camera(Vec3::new(3.0, -2.0, 1.7), 0.7, -0.4)
    }

    /// From what `Eye` measures.
    fn place(x: f32, y: f32, z: f32) -> Vec3 {
        let eye = eye();
        eye.position + eye.right * x + eye.up * y + eye.forward * z
    }

    /// Corners in pixels from the middle, and their distances.
    fn pixels(quad: [Vec3; 4]) -> [(Vec2, f32); 4] {
        let eye = eye();
        quad.map(|corner| {
            let at = eye.measure(corner);
            (at.truncate() / at.z / eye.edge.y * HEIGHT / 2.0, at.z)
        })
    }

    fn soft() -> Box<dyn Renderer> {
        let (width, height) = (640, 360);
        (render_soft::BACKEND.create)(Target::Offscreen { width, height }).unwrap()
    }

    /// The number of draws, and of quads that have a size. Checks all of them.
    fn count(shapes: &[Shape]) -> (usize, usize) {
        let mut wireframe = Wireframe::new(soft().as_mut()).unwrap();
        let draws = wireframe.draws(&view(), HEIGHT, ASPECT, shapes.iter());
        let mut quads = 0;
        for draw in &draws {
            draw.validate(BATCH * 4, 1).unwrap();
            for quad in draw.vertices.chunks(4) {
                assert!(quad.iter().all(|c| Vec3::from(c.position).is_finite()));
                quads += usize::from(quad[0].position != quad[2].position);
            }
        }
        (draws.len(), quads)
    }

    #[test]
    fn lines_are_two_pixels_wide_at_any_distance() {
        for z in [0.1, 1.0, 30.0, 1500.0] {
            let (from, to) = (place(-0.1 * z, 0.0, z), place(0.2 * z, 0.1 * z, 1.2 * z));
            let corners = pixels(eye().quad(from, to, false).unwrap());
            let [a, b, c, d] = corners.map(|(at, _)| at);
            for side in [d - a, c - b] {
                assert!((side.length() - 2.0).abs() < 0.05, "{side} at {z}");
            }
            // Counter-clockwise, so that nothing culls it.
            assert!((b - a).perp_dot(d - a) > 0.0);
            // Where the line is, and a bit longer.
            let start = pixels([from; 4])[0].0;
            assert!(((a + d) / 2.0).distance(start) < 1.1);
            let [(_, near), (_, far), ..] = corners;
            assert!(near < z && near > z * 0.99, "{near} at {z}");
            assert!(far < 1.2 * z && far > 1.2 * z * 0.99, "{far} at {z}");
        }
    }

    #[test]
    fn lines_in_front_are_right_behind_the_near_plane() {
        let (from, to) = (place(-3.0, 1.0, 9.0), place(4.0, 0.0, 20.0));
        let usual = pixels(eye().quad(from, to, false).unwrap());
        let in_front = pixels(eye().quad(from, to, true).unwrap());
        for ((at, distance), (expected, _)) in in_front.into_iter().zip(usual) {
            assert!(at.distance(expected) < 0.05, "{at} instead of {expected}");
            let near = view().near;
            assert!(distance > 1.4 * near && distance < 1.6 * near);
        }
    }

    #[test]
    fn lines_end_at_the_edges_of_the_picture() {
        let eye = eye();
        let hidden = [
            (place(0.0, 0.0, -1.0), place(1.0, 0.0, -5.0)),
            (place(0.0, 0.0, 0.0), place(0.0, 0.0, 0.01)),
            (place(-90.0, 0.0, 3.0), place(-90.0, 50.0, 3.0)),
            (place(0.0, 0.0, 2001.0), place(9.0, 0.0, 2002.0)),
            // Around a corner of the picture, outside of two edges in turn.
            (place(-4.0, 0.0, 1.0), place(0.0, 4.0, 1.0)),
        ];
        for (from, to) in hidden {
            assert!(eye.quad(from, to, false).is_none(), "{from} {to}");
        }
        // From behind the eye, and far beyond both sides.
        let cut = [
            (place(0.5, 0.2, -3.0), place(0.5, 0.2, 10.0)),
            (place(-9000.0, 0.0, 3.0), place(9000.0, 0.0, 3.0)),
            (place(0.0, 0.0, 1.0), place(0.0, 0.0, 9000.0)),
        ];
        for (from, to) in cut {
            for (at, distance) in pixels(eye.quad(from, to, false).unwrap()) {
                assert!(at.x.abs() < 330.0 && at.y.abs() < 190.0, "{at}");
                assert!((view().near..2000.0).contains(&distance), "{distance}");
            }
        }
    }

    #[test]
    fn shapes_become_batches_of_lines() {
        let at = place(0.0, 0.0, 5.0);
        let sphere = Shape::sphere(at, 0.5);
        let cuboid = Shape::cuboid(at - 0.5, at + 0.5);
        assert_eq!(count(&[]), (0, 0));
        assert_eq!(count(&[Shape::label(at, "x")]), (0, 0));
        assert_eq!(count(&[Shape::sphere(place(0.0, 0.0, -5.0), 1.0)]), (0, 0));
        assert_eq!(count(std::slice::from_ref(&cuboid)), (1, 12));
        assert_eq!(count(std::slice::from_ref(&sphere)), (2, 3 * CIRCLE));
        // The same color shares a draw, and another has its own.
        assert_eq!(count(&[cuboid.clone(), cuboid.clone()]), (1, 24));
        assert_eq!(count(&[cuboid.clone(), cuboid.color([9; 3])]), (2, 24));
    }

    #[test]
    fn there_are_limits() {
        let (from, to) = (place(-1.0, 0.0, 5.0), place(1.0, 0.0, 5.0));
        // What is out of view does not count.
        let mut shapes = vec![Shape::line(-to * 1e3, -from * 1e3); 99];
        shapes.extend(vec![Shape::line(from, to); MAX_LINES + 9]);
        assert_eq!(count(&shapes), (MAX_LINES / BATCH, MAX_LINES));
        let many = (0..1000).map(|i| Shape::line(from, to).color([(i / 4) as u8, i as u8, 0]));
        let (draws, quads) = count(&many.collect::<Vec<_>>());
        assert_eq!(quads, 1000);
        assert!(draws <= MAX_COLORS + 1000 / BATCH, "{draws}");
    }

    #[test]
    fn hostile_numbers_do_no_harm() {
        let numbers = [0.0, 1.0, -1.0, 1e-40, 1e9, 1e38, -f32::MAX, f32::MAX];
        let eye = view().position;
        let mut shapes = Vec::new();
        for a in numbers {
            for b in numbers {
                let (p, q) = (Vec3::new(a, b, a), Vec3::new(b, b, a));
                shapes.push(Shape::line(p, q));
                shapes.push(Shape::line(eye, p));
                shapes.push(Shape::sphere(p, b).in_front());
                shapes.push(Shape::sphere(eye, b));
                shapes.push(Shape::turned_box(eye, q, Quat::from_xyzw(a, b, a, a)));
                shapes.push(Shape::turned_box(p, q, Quat::from_xyzw(0.0, a, 0.0, 0.0)));
                shapes.push(Shape::label(p, "x"));
            }
        }
        shapes.push(Shape::line(eye, eye));
        shapes.push(Shape::line(Vec3::NAN, eye));
        count(&shapes);
        let mut ui = Ui::new();
        let screen = ui.begin([640, 360], 1.0);
        labels(&mut ui, screen, &view(), shapes.iter());
        labels(&mut ui, Rect::default(), &view(), shapes.iter());
    }

    #[test]
    fn labels_are_above_their_places_and_make_room() {
        let screen = Rect::new(Vec2::ZERO, vec2(640.0, 360.0));
        let (at, size) = (vec2(320.0, 180.0), vec2(50.0, 14.0));
        let mut taken = Vec::new();
        for _ in 0..5 {
            taken.push(free_place(screen, at, size, &taken).unwrap());
        }
        assert_eq!(taken[0].max, vec2(345.0, 176.0));
        for (i, area) in taken.iter().enumerate() {
            assert!(area.max.y <= 176.0 && area.size() == size);
            let others = &taken[..i];
            assert!(others.iter().all(|o| area.overlap(o).size().y == 0.0));
        }
        // Others don't move.
        let other = free_place(screen, vec2(100.0, 180.0), size, &taken);
        assert_eq!(other.unwrap().max.y, 176.0);
        // At the upper edge, it stays in the picture.
        let edge = free_place(screen, vec2(2.0, 1.0), size, &[]);
        assert_eq!(edge.unwrap().min, Vec2::ZERO);
    }

    #[test]
    fn only_labels_in_the_picture_are_written() {
        let written = |shapes: &[Shape]| {
            let mut ui = Ui::new();
            let screen = ui.begin([640, 360], 1.0);
            labels(&mut ui, screen, &view(), shapes.iter());
            let overlay = ui.finish(soft().as_mut()).unwrap();
            overlay.vertices.len() / 4
        };
        let label = |x, z, text| Shape::label(place(x, 0.0, z), text);
        // A box and two letters.
        assert_eq!(written(&[label(0.0, 5.0, "ab")]), 3);
        assert_eq!(written(&[label(0.0, -5.0, "ab"), label(9.0, 5.0, "ab")]), 0);
        assert_eq!(written(&[label(0.0, 5.0, " ")]), 0);
        let many: Vec<_> = (0..900)
            .map(|i| label((i % 30) as f32 / 6.0 - 2.5, 5.0, "a"))
            .collect();
        assert!(written(&many) <= 2 * MAX_LABELS);
    }
}
