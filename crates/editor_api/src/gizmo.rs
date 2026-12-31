// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The handles that people drag to move, rotate or scale what is selected: what they look
//! like from somewhere, which one is under the pointer, and what a drag of it means.

use crate::{At, Mouse};
use egui::Color32;
use glam::{Vec2, Vec3};
use map_api::MAX_COORDINATE;
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoKind {
    /// An arrow for each axis, and a square between every two of them.
    Move,
    /// A ring around each axis.
    Rotate,
    /// A small cube on each axis, and one in the middle for all of them.
    Scale,
}

/// Handles around a place in the map. They are equally large on the screen wherever that
/// is, so everything that reads one also needs to know who looks at it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gizmo {
    pub at: Vec3,
    /// Each is 1 long, and they are at right angles, such as those of a turned thing.
    pub axes: [Vec3; 3],
    pub kind: GizmoKind,
    /// The axes that have an arrow, a ring or a cube. A square needs both of its axes.
    pub shown: [bool; 3],
    /// Whether there is a cube in the middle. Only for `GizmoKind::Scale`.
    pub has_middle: bool,
}

/// Something to drag. The numbers count the axes from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Axis(usize),
    /// The square across this axis, which moves along the two others.
    Plane(usize),
    /// Around this axis.
    Ring(usize),
    Middle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    /// In metres of the map.
    Move(Vec3),
    /// Counterclockwise for someone whom the axis points at.
    Rotate { axis: Vec3, degrees: f64 },
    /// A factor for each axis of the gizmo, always above 0.
    Scale { by: Vec3 },
}

/// From where a view looks at the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Eye {
    /// The 3D view, whose camera is here.
    Near(Vec3),
    /// A 2D view, which looks along this axis.
    Far(usize),
}

impl At {
    pub fn eye(self) -> Eye {
        match self {
            Self::Ray { from, .. } => Eye::Near(from),
            Self::Flat { along, .. } => Eye::Far(along),
        }
    }
}

/// Something of a gizmo to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub part: Part,
    pub form: Form,
    pub color: Color32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Form {
    /// From each place to the next.
    Line(Vec<Vec3>),
    /// The convex outline that these places have on the screen, filled.
    Solid(Vec<Vec3>),
}

/// How long an arrow is, in units of `Mouse::reach`.
pub(crate) const SIZE: f32 = 18.0;
/// How far from the middle of a line the pointer still finds it, in the same units.
const WIDE: f32 = 1.6;

// All of these are shares of the size.
/// Where the lines begin.
const START: f32 = 0.16;
const HEAD: f32 = 0.22;
const HEAD_RADIUS: f32 = 0.075;
/// From where to where a square goes, on both of its axes.
const SQUARE: [f32; 2] = [0.3, 0.52];
/// Half of the edge of a cube.
const CUBE: f32 = 0.06;
const MIDDLE_CUBE: f32 = 0.08;

/// How many straight lines a ring has.
const RING: usize = 64;
/// How many corners the end of an arrow has.
const CONE: usize = 16;

/// The cosine between an axis and the way to the viewer, from which on it is too short.
const SHORT: f32 = 0.97;
/// The same between the way to the viewer and what stands on a square or a ring, below
/// which it is seen from its edge.
const EDGE: f32 = 0.2;

const COLORS: [Color32; 3] = [
    Color32::from_rgb(240, 72, 72),
    Color32::from_rgb(110, 205, 60),
    Color32::from_rgb(72, 140, 255),
];
const MIDDLE: Color32 = Color32::from_rgb(225, 228, 235);
const HOVERED: Color32 = Color32::from_rgb(255, 222, 50);
/// How much is left of a ring behind its middle.
const FAINT: f32 = 0.3;

/// A gizmo as one view shows it.
struct Shown<'a> {
    gizmo: &'a Gizmo,
    /// 1 long, from the viewer.
    way: Vec3,
    /// In metres.
    size: f32,
    /// Where the viewer is, in the 3D view.
    near: Option<Vec3>,
}

impl Gizmo {
    /// With all handles, along the axes of the map.
    pub fn new(at: Vec3, kind: GizmoKind) -> Self {
        Self {
            at,
            axes: Vec3::AXES,
            kind,
            shown: [true; 3],
            has_middle: true,
        }
    }

    /// What is under the pointer. None too for a handle that nobody could use from there,
    /// such as an arrow that points at the viewer.
    pub fn pick(&self, mouse: &Mouse) -> Option<Part> {
        let shown = self.seen(mouse.at.eye(), mouse.reach)?;
        let found = shown.parts().filter_map(|part| {
            let off = shown.off(part, mouse)?;
            Some((part, off))
        });
        let nearest = found.min_by(|(_, a), (_, b)| a.total_cmp(b))?;
        Some(nearest.0)
    }

    /// What dragging a part from one place of the pointer to another does. None where that
    /// means nothing, such as in the sky: then keep what the drag did until there.
    ///
    /// Always ask the gizmo as it was when the drag began, even if it has moved since. To
    /// move and to scale, `from` is where the button was pressed. A rotation is never more
    /// than half a turn, so ask for each step on its own, from the last place that had an
    /// answer to the new one, and add up the degrees.
    pub fn motion(&self, part: Part, from: &Mouse, to: &Mouse) -> Option<Motion> {
        let shown = self.seen(from.at.eye(), from.reach)?;
        let motion = match (self.kind, part) {
            (GizmoKind::Move, Part::Axis(i)) => {
                let axis = self.axes[i];
                let [start, end] = [from, to].map(|mouse| self.along(axis, mouse.at));
                Motion::Move(axis * (end? - start?))
            }
            (GizmoKind::Move, Part::Plane(i)) => {
                let across = self.axes[i];
                let [start, end] = [from, to].map(|mouse| meet(mouse.at, self.at, across));
                let way = end? - start?;
                Motion::Move(way - across * way.dot(across))
            }
            (GizmoKind::Rotate, Part::Ring(i)) => Motion::Rotate {
                axis: self.axes[i],
                degrees: shown.angle(self.axes[i], from.at, to.at)?,
            },
            (GizmoKind::Scale, Part::Axis(i)) => {
                let [start, end] = [from, to].map(|mouse| self.along(self.axes[i], mouse.at));
                let mut by = Vec3::ONE;
                by[i] = (1.0 + (end? - start?) / shown.size).clamp(0.01, 100.0);
                Motion::Scale { by }
            }
            (GizmoKind::Scale, Part::Middle) => {
                let way = shown.pointed(to.at)? - shown.pointed(from.at)?;
                let right = shown.way.cross(Vec3::Z).try_normalize();
                let right = right.unwrap_or(Vec3::X);
                let up = right.cross(shown.way);
                // Twice as large for each length of an arrow, to the right or up.
                let by = (way.dot(right + up) / shown.size).exp2();
                Motion::Scale {
                    by: Vec3::splat(by.clamp(0.01, 100.0)),
                }
            }
            _ => return None,
        };
        let is_sound = match motion {
            Motion::Move(by) => by.abs().max_element() <= 2.0 * MAX_COORDINATE,
            Motion::Rotate { degrees, .. } => degrees.is_finite(),
            Motion::Scale { by } => by.is_finite(),
        };
        is_sound.then_some(motion)
    }

    /// Everything to draw, in this order. `reach` is that of `Mouse` in the same view.
    pub fn pieces(&self, eye: Eye, reach: f32, hovered: Option<Part>) -> Vec<Piece> {
        let Some(shown) = self.seen(eye, reach) else {
            return Vec::new();
        };
        let mut parts: Vec<Part> = shown.parts().collect();
        let depth = |part: &Part| match *part {
            Part::Axis(i) => self.axes[i].dot(shown.way),
            // Flat on the ground between the arrows.
            Part::Plane(_) => 2.0,
            Part::Ring(_) | Part::Middle => 0.0,
        };
        parts.sort_by(|a, b| depth(b).total_cmp(&depth(a)));
        // Nothing hides what people are about to use.
        parts.sort_by_key(|part| Some(*part) == hovered);
        let mut pieces = Vec::new();
        for part in parts {
            let color = match part {
                part if Some(part) == hovered => HOVERED,
                Part::Axis(i) | Part::Plane(i) | Part::Ring(i) => COLORS[i],
                Part::Middle => MIDDLE,
            };
            let forms = shown.forms(part, color);
            pieces.extend(
                forms
                    .into_iter()
                    .map(|(form, color)| Piece { part, form, color }),
            );
        }
        pieces
    }

    /// None if the viewer is right at it.
    fn seen(&self, eye: Eye, reach: f32) -> Option<Shown<'_>> {
        let (way, distance, near) = match eye {
            Eye::Near(eye) => {
                let way = self.at - eye;
                (way.try_normalize()?, way.length(), Some(eye))
            }
            Eye::Far(along) => (-towards_viewer(along), 1.0, None),
        };
        Some(Shown {
            gizmo: self,
            way,
            size: distance * reach * SIZE,
            near,
        })
    }

    /// How far along an axis the place is that is closest to the pointer, in metres.
    fn along(&self, axis: Vec3, at: At) -> Option<f32> {
        let (from, way) = ray(at);
        let off = self.at - from;
        let slant = axis.dot(way);
        let share = (slant * way.dot(off) - axis.dot(off)) / (1.0 - slant * slant);
        // Past the point where the axis vanishes, the closest place is behind the viewer.
        let is_ahead = matches!(at, At::Flat { .. }) || way.dot(off) + share * slant > 0.0;
        (is_ahead && share.is_finite()).then_some(share)
    }
}

impl Shown<'_> {
    /// Those that are of use from here.
    fn parts(&self) -> impl Iterator<Item = Part> + use<> {
        let Gizmo { axes, shown, .. } = *self.gizmo;
        let kind = self.gizmo.kind;
        let facing = axes.map(|axis| axis.dot(self.way).abs());
        // A 2D view has only the ring that is a circle there.
        let least = if self.near.is_none() { 0.75 } else { 0.0 };
        let of_axis = move |i: usize| {
            let others = shown[(i + 1) % 3] && shown[(i + 2) % 3];
            let is_long = shown[i] && facing[i] < SHORT;
            match kind {
                GizmoKind::Move => [
                    is_long.then_some(Part::Axis(i)),
                    (others && facing[i] > EDGE).then_some(Part::Plane(i)),
                ],
                GizmoKind::Rotate => {
                    let is_shown = shown[i] && facing[i] >= least;
                    [is_shown.then_some(Part::Ring(i)), None]
                }
                GizmoKind::Scale => [is_long.then_some(Part::Axis(i)), None],
            }
        };
        let has_middle = self.gizmo.has_middle && kind == GizmoKind::Scale;
        let middle = has_middle.then_some(Part::Middle);
        (0..3).flat_map(of_axis).flatten().chain(middle)
    }

    /// A place given in shares of the size.
    fn place(&self, off: Vec3) -> Vec3 {
        self.gizmo.at + off * self.size
    }

    /// How far the pointer is from a part, in units of `Mouse::reach`. None if that is too
    /// far.
    fn off(&self, part: Part, mouse: &Mouse) -> Option<f32> {
        let (at, axes) = (self.gizmo.at, self.gizmo.axes);
        match part {
            Part::Axis(i) => {
                let ends = [START, 1.0].map(|share| self.place(axes[i] * share));
                off_line(ends, mouse).filter(|off| *off <= WIDE)
            }
            Part::Plane(i) => {
                let from_middle = meet(mouse.at, at, axes[i])? - at;
                let [from, to] = SQUARE.map(|share| share * self.size);
                let sides = [1, 2].map(|next| from_middle.dot(axes[(i + next) % 3]));
                let is_inside = sides.iter().all(|side| (from..=to).contains(side));
                // An arrow in front of it wins only right at its line.
                is_inside.then_some(0.5)
            }
            Part::Ring(i) => {
                let points = self.ring(i);
                let off = |ends: &[Vec3]| {
                    let off = off_line([ends[0], ends[1]], mouse).filter(|off| *off <= WIDE)?;
                    // The halves in front come before all those behind.
                    Some(if self.is_behind(ends) {
                        off + WIDE
                    } else {
                        off
                    })
                };
                points.windows(2).filter_map(off).min_by(f32::total_cmp)
            }
            Part::Middle => {
                let corner = MIDDLE_CUBE * SIZE * 1.5;
                off_line([at, at], mouse).filter(|off| *off <= corner)
            }
        }
    }

    /// All the way around, from the place that is closest to the viewer.
    fn ring(&self, i: usize) -> Vec<Vec3> {
        let axis = self.gizmo.axes[i];
        let near = (axis * axis.dot(self.way) - self.way).try_normalize();
        let near = near.unwrap_or_else(|| axis.any_orthonormal_vector());
        let side = axis.cross(near);
        let points = (0..=RING).map(|step| {
            let turned = Vec2::from_angle(step as f32 / RING as f32 * TAU);
            self.place(near * turned.x + side * turned.y)
        });
        points.collect()
    }

    fn is_behind(&self, ends: &[Vec3]) -> bool {
        // Nothing is behind if the viewer sees all of the ring from its front.
        let middle = (ends[0] + ends[1]) / 2.0;
        (middle - self.gizmo.at).dot(self.way) > 0.15 * self.size
    }

    /// Where the pointer is beside the middle, straight across the way to the viewer.
    fn pointed(&self, at: At) -> Option<Vec3> {
        Some(meet(at, self.gizmo.at, self.way)? - self.gizmo.at)
    }

    /// From one place of the pointer to another around an axis, in degrees.
    fn angle(&self, axis: Vec3, from: At, to: At) -> Option<f64> {
        let (from, to) = (self.pointed(from)?, self.pointed(to)?);
        let facing = axis.dot(self.way);
        if facing.abs() < EDGE {
            // It looks like a line, whose near side moves with the pointer.
            let along = axis.cross(-self.way).normalize();
            let share = (to - from).dot(along) / self.size;
            return Some(f64::from(share).to_degrees());
        }
        let on_ring = |p: Vec3| (p - self.way * (p.dot(axis) / facing)).as_dvec3();
        let (from, to) = (on_ring(from), on_ring(to));
        let least = f64::from(self.size) * 0.01;
        if from.length().min(to.length()) < least {
            return None;
        }
        let sin = from.cross(to).dot(axis.as_dvec3());
        Some(sin.atan2(from.dot(to)).to_degrees())
    }

    fn forms(&self, part: Part, color: Color32) -> Vec<(Form, Color32)> {
        let axes = self.gizmo.axes;
        match part {
            Part::Axis(i) => {
                let axis = axes[i];
                let line =
                    |end: f32| Form::Line(vec![self.place(axis * START), self.place(axis * end)]);
                if self.gizmo.kind == GizmoKind::Scale {
                    let mut forms = vec![(line(1.0 - CUBE), color)];
                    forms.extend(self.cube(axis * (1.0 - CUBE), CUBE, color));
                    return forms;
                }
                let (right, up) = axis.any_orthonormal_pair();
                let edge = (0..CONE).map(|step| {
                    let turned = Vec2::from_angle(step as f32 / CONE as f32 * TAU) * HEAD_RADIUS;
                    self.place(axis * (1.0 - HEAD) + right * turned.x + up * turned.y)
                });
                let head = edge.chain([self.place(axis)]).collect();
                vec![(line(1.0 - HEAD), color), (Form::Solid(head), color)]
            }
            Part::Plane(i) => {
                let [right, up] = [axes[(i + 1) % 3], axes[(i + 2) % 3]];
                let [from, to] = SQUARE;
                let corners = [(from, from), (to, from), (to, to), (from, to)];
                let corners = corners.map(|(x, y)| self.place(right * x + up * y));
                vec![(Form::Solid(corners.to_vec()), color)]
            }
            Part::Ring(i) => {
                let points = self.ring(i);
                let lines: Vec<&[Vec3]> = points.windows(2).collect();
                let runs = lines.chunk_by(|a, b| self.is_behind(a) == self.is_behind(b));
                let forms = runs.map(|run| {
                    let points = run
                        .iter()
                        .map(|ends| ends[0])
                        .chain([run[run.len() - 1][1]]);
                    let color = match self.is_behind(run[0]) {
                        true => color.gamma_multiply(FAINT),
                        false => color,
                    };
                    (Form::Line(points.collect()), color)
                });
                forms.collect()
            }
            Part::Middle => self.cube(Vec3::ZERO, MIDDLE_CUBE, color),
        }
    }

    /// The sides that the viewer sees, the ones that face them brighter.
    fn cube(&self, middle: Vec3, half: f32, color: Color32) -> Vec<(Form, Color32)> {
        let axes = self.gizmo.axes;
        // In the 3D view, a cube beside the middle shows other sides than one there.
        let way = self.near.map(|eye| (self.place(middle) - eye).normalize());
        let way = way.unwrap_or(self.way);
        let sides = (0..3).filter_map(|i| {
            let facing = axes[i].dot(way);
            if facing.abs() < 0.01 {
                return None;
            }
            let out = axes[i] * -facing.signum() * half;
            let [right, up] = [axes[(i + 1) % 3], axes[(i + 2) % 3]].map(|axis| axis * half);
            let corners = [right + up, right - up, -right - up, up - right];
            let corners = corners.map(|corner| self.place(middle + out + corner));
            let light = 0.6 + 0.4 * facing.abs();
            let [r, g, b, _] = color.to_array().map(|c| (f32::from(c) * light) as u8);
            Some((Form::Solid(corners.to_vec()), Color32::from_rgb(r, g, b)))
        });
        sides.collect()
    }
}

/// A 2D view along an axis looks from above, from the right or from the front, which is
/// towards -Y.
pub fn towards_viewer(along: usize) -> Vec3 {
    match along {
        1 => Vec3::NEG_Y,
        _ => Vec3::AXES[along],
    }
}

/// A place under the pointer, and the way from the viewer to there.
fn ray(at: At) -> (Vec3, Vec3) {
    match at {
        At::Ray { from, direction } => (from, direction),
        At::Flat { point, along } => (point, -towards_viewer(along)),
    }
}

/// Where the pointer is on a flat surface through a place, across a direction.
fn meet(at: At, place: Vec3, across: Vec3) -> Option<Vec3> {
    let (from, way) = ray(at);
    let distance = (place - from).dot(across) / way.dot(across);
    let is_ahead = distance > 0.0 || matches!(at, At::Flat { .. });
    (is_ahead && distance.is_finite()).then(|| from + way * distance)
}

/// How far the pointer is from a line, in units of `Mouse::reach`.
fn off_line([a, b]: [Vec3; 2], mouse: &Mouse) -> Option<f32> {
    let (from, way) = ray(mouse.at);
    let across = |v: Vec3| v - way * v.dot(way);
    let (line, off) = (across(b - a), across(from - a));
    let share = line.dot(off) / line.length_squared().max(f32::MIN_POSITIVE);
    let nearest = a + (b - a) * share.clamp(0.0, 1.0) - from;
    let distance = match mouse.at {
        At::Flat { .. } => 1.0,
        At::Ray { .. } => nearest.dot(way),
    };
    (distance > 0.0).then(|| across(nearest).length() / distance / mouse.reach)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Action;

    const REACH: f32 = 0.01;

    fn mouse(at: At) -> Mouse {
        Mouse {
            action: Action::Move,
            at,
            reach: REACH,
            has_shift: false,
        }
    }

    /// Someone at `eye` who points at a place.
    fn look(eye: Vec3, to: Vec3) -> Mouse {
        mouse(At::Ray {
            from: eye,
            direction: (to - eye).normalize(),
        })
    }

    fn flat(x: f32, y: f32, z: f32, along: usize) -> Mouse {
        let mut point = Vec3::new(x, y, z);
        point[along] = 0.0;
        mouse(At::Flat { point, along })
    }

    fn moved(motion: Option<Motion>) -> Vec3 {
        let Some(Motion::Move(by)) = motion else {
            panic!("{motion:?}");
        };
        by
    }

    fn turned(motion: Option<Motion>) -> f64 {
        let Some(Motion::Rotate { degrees, .. }) = motion else {
            panic!("{motion:?}");
        };
        degrees
    }

    fn scaled(motion: Option<Motion>) -> Vec3 {
        let Some(Motion::Scale { by }) = motion else {
            panic!("{motion:?}");
        };
        by
    }

    const AT: Vec3 = Vec3::new(3.0, -2.0, 1.0);
    /// 7 metres from `AT`, so an arrow is 1.26 metres long.
    const EYE: Vec3 = Vec3::new(0.0, -8.0, 3.0);
    const LONG: f32 = 7.0 * REACH * SIZE;

    #[test]
    fn the_pointer_finds_what_it_is_on_in_an_oblique_view() {
        let gizmo = Gizmo::new(AT, GizmoKind::Move);
        let pick = |off: Vec3| gizmo.pick(&look(EYE, AT + off * LONG));
        for i in 0..3 {
            assert_eq!(pick(Vec3::AXES[i] * 0.9), Some(Part::Axis(i)));
            assert_eq!(pick(Vec3::AXES[i] * 1.5), None);
            let [right, up] = [1, 2].map(|next| Vec3::AXES[(i + next) % 3]);
            assert_eq!(pick((right + up) * 0.4), Some(Part::Plane(i)));
            assert_eq!(pick((right + up) * -0.4), None);
        }
        let gizmo = Gizmo::new(AT, GizmoKind::Scale);
        let pick = |off: Vec3| gizmo.pick(&look(EYE, AT + off * LONG));
        assert_eq!(pick(Vec3::ZERO), Some(Part::Middle));
        assert_eq!(pick(Vec3::Z * 0.9), Some(Part::Axis(2)));
        assert_eq!(pick((Vec3::X + Vec3::Z) * 0.4), None);
        // It is behind someone who looks the other way.
        let away = At::Ray {
            from: EYE,
            direction: (EYE - AT).normalize(),
        };
        assert_eq!(gizmo.pick(&mouse(away)), None);
        assert_eq!(gizmo.pick(&look(AT, AT + Vec3::X)), None);
    }

    #[test]
    fn the_front_of_a_ring_comes_before_the_back_of_another() {
        let gizmo = Gizmo::new(AT, GizmoKind::Rotate);
        let pick = |off: Vec3| gizmo.pick(&look(EYE, AT + off.normalize() * LONG));
        assert_eq!(pick(Vec3::new(-0.3, -1.0, 0.0)), Some(Part::Ring(2)));
        assert_eq!(pick(Vec3::new(0.0, -1.0, 1.0)), Some(Part::Ring(0)));
        assert_eq!(pick(Vec3::new(1.0, 0.0, 1.0)), Some(Part::Ring(1)));
        // Behind, where nothing else is.
        assert_eq!(pick(Vec3::new(0.3, 1.0, 0.0)), Some(Part::Ring(2)));
        let shown = gizmo.seen(Eye::Near(EYE), REACH).unwrap();
        let ring = shown.ring(2);
        let behind = ring.windows(2).filter(|ends| shown.is_behind(ends));
        let crossed = behind.filter_map(|ends| {
            let mouse = look(EYE, ends[0]);
            let front = [0, 1].map(|i| shown.off(Part::Ring(i), &mouse));
            let is_crossed = front.iter().flatten().any(|off| *off < WIDE);
            is_crossed.then(|| gizmo.pick(&mouse))
        });
        let crossed: Vec<_> = crossed.collect();
        assert!(!crossed.is_empty() && !crossed.contains(&Some(Part::Ring(2))));
    }

    #[test]
    fn what_nobody_could_use_from_there_is_gone() {
        let parts = |gizmo: &Gizmo, eye| -> Vec<Part> {
            let mut parts: Vec<_> = gizmo
                .pieces(eye, REACH, None)
                .iter()
                .map(|p| p.part)
                .collect();
            parts.sort_by_key(|part| format!("{part:?}"));
            parts.dedup();
            parts
        };
        let mut gizmo = Gizmo::new(AT, GizmoKind::Move);
        // Almost along X.
        let eye = Eye::Near(AT + Vec3::new(10.0, 0.5, 0.5));
        let expected = [Part::Axis(1), Part::Axis(2), Part::Plane(0)];
        assert_eq!(parts(&gizmo, eye), expected);
        assert_eq!(gizmo.pick(&look(AT + Vec3::X * 10.0, AT)), None);
        for along in 0..3 {
            let [a, b] = [0, 1, 2]
                .into_iter()
                .filter(|i| *i != along)
                .collect::<Vec<_>>()[..]
            else {
                panic!();
            };
            let expected = [Part::Axis(a), Part::Axis(b), Part::Plane(along)];
            assert_eq!(parts(&gizmo, Eye::Far(along)), expected);
            gizmo.kind = GizmoKind::Rotate;
            assert_eq!(parts(&gizmo, Eye::Far(along)), [Part::Ring(along)]);
            gizmo.kind = GizmoKind::Scale;
            let expected = [Part::Axis(a), Part::Axis(b), Part::Middle];
            assert_eq!(parts(&gizmo, Eye::Far(along)), expected);
            gizmo.kind = GizmoKind::Move;
        }
        // What the caller left out.
        gizmo.shown = [true, true, false];
        let expected = [Part::Axis(0), Part::Axis(1), Part::Plane(2)];
        assert_eq!(parts(&gizmo, Eye::Near(EYE)), expected);
        gizmo.kind = GizmoKind::Scale;
        (gizmo.shown, gizmo.has_middle) = ([false; 3], true);
        assert_eq!(parts(&gizmo, Eye::Near(EYE)), [Part::Middle]);
        gizmo.has_middle = false;
        assert_eq!(parts(&gizmo, Eye::Near(EYE)), []);
    }

    #[test]
    fn a_drag_moves_as_far_as_the_pointer_goes_on_the_axis_or_the_square() {
        let gizmo = Gizmo::new(AT, GizmoKind::Move);
        for i in 0..3 {
            let axis = Vec3::AXES[i];
            let [from, to] = [0.5, -2.25].map(|share| look(EYE, AT + axis * share));
            let by = moved(gizmo.motion(Part::Axis(i), &from, &to));
            assert!(by.distance(axis * -2.75) < 1e-4, "{by}");
        }
        // Beside the axis, the closest place of it counts.
        let from = look(EYE, AT);
        let beside = axis_and_eye_normal(Vec3::X);
        let to = look(EYE, AT + Vec3::X * 2.0 + beside * 0.7);
        let by = moved(gizmo.motion(Part::Axis(0), &from, &to));
        assert!(
            (by.y, by.z) == (0.0, 0.0) && (by.x - 2.0).abs() < 0.3,
            "{by}"
        );
        let way = Vec3::new(1.5, -0.5, 0.0);
        let to = look(EYE, AT + way);
        let by = moved(gizmo.motion(Part::Plane(2), &from, &to));
        assert!(by.distance(way) < 1e-4 && by.z == 0.0, "{by}");
        // In the sky.
        let sky = look(EYE, EYE + Vec3::new(1.0, 1.0, 0.5));
        assert_eq!(gizmo.motion(Part::Plane(2), &from, &sky), None);
        // On the other side of where the axis Y vanishes.
        let past = look(EYE, EYE + Vec3::new(-1.0, 1.0, 0.0));
        assert_eq!(gizmo.motion(Part::Axis(1), &from, &past), None);
        assert_eq!(gizmo.motion(Part::Ring(2), &from, &to), None);
        assert_eq!(gizmo.motion(Part::Middle, &from, &to), None);
    }

    /// Across an axis and the way from `EYE`.
    fn axis_and_eye_normal(axis: Vec3) -> Vec3 {
        axis.cross(AT - EYE).normalize()
    }

    #[test]
    fn a_turned_gizmo_moves_along_its_own_axes() {
        let turn = glam::Quat::from_rotation_z(0.5);
        let mut gizmo = Gizmo::new(AT, GizmoKind::Move);
        gizmo.axes = gizmo.axes.map(|axis| turn * axis);
        let axis = gizmo.axes[0];
        let [from, to] = [1.0, 2.0].map(|share| look(EYE, AT + axis * share));
        let by = moved(gizmo.motion(Part::Axis(0), &from, &to));
        assert!(by.distance(axis) < 1e-4);
        assert_eq!(
            gizmo.pick(&look(EYE, AT + axis * 0.9 * LONG)),
            Some(Part::Axis(0))
        );
    }

    #[test]
    fn a_2d_view_moves_only_in_its_two_directions() {
        let gizmo = Gizmo::new(AT, GizmoKind::Move);
        // From the front, with an arrow of 18 centimetres.
        let start = flat(3.1, 0.0, 1.0, 1);
        assert_eq!(gizmo.pick(&start), Some(Part::Axis(0)));
        let to = flat(5.1, 0.0, 4.0, 1);
        let by = moved(gizmo.motion(Part::Axis(0), &start, &to));
        assert!(by.distance(Vec3::X * 2.0) < 1e-5, "{by}");
        let start = flat(3.07, 0.0, 1.07, 1);
        assert_eq!(gizmo.pick(&start), Some(Part::Plane(1)));
        let to = flat(4.07, 0.0, 3.07, 1);
        let by = moved(gizmo.motion(Part::Plane(1), &start, &to));
        assert!(by.distance(Vec3::new(1.0, 0.0, 2.0)) < 1e-5, "{by}");
    }

    #[test]
    fn steps_around_a_ring_add_up_to_more_than_half_a_turn() {
        let gizmo = Gizmo::new(AT, GizmoKind::Rotate);
        // From above, X is to the right and Y up. From the front and from the right,
        // people see the axis from its other end or from its own.
        for along in 0..3 {
            let [right, up] = [1, 2].map(|next| Vec3::AXES[(along + next) % 3]);
            let place = |degrees: f32| {
                let turned = Vec2::from_angle(degrees.to_radians());
                let p = AT + right * turned.x + up * turned.y;
                flat(p.x, p.y, p.z, along)
            };
            let step = |i: i32| {
                let [from, to] = [i, i + 1].map(|i| place(i as f32 * 50.0));
                turned(gizmo.motion(Part::Ring(along), &from, &to))
            };
            let sum: f64 = (0..9).map(step).sum();
            assert!((sum - 450.0).abs() < 0.01, "{along}: {sum}");
            let back = gizmo.motion(Part::Ring(along), &place(20.0), &place(-10.0));
            assert!((turned(back) + 30.0).abs() < 0.01);
        }
    }

    #[test]
    fn an_oblique_ring_turns_with_the_pointer_on_it() {
        let gizmo = Gizmo::new(AT, GizmoKind::Rotate);
        for i in 0..3 {
            let shown = gizmo.seen(Eye::Near(EYE), REACH).unwrap();
            let points = shown.ring(i);
            let step = |ends: &[Vec3]| {
                let [from, to] = [ends[0], ends[1]].map(|p| look(EYE, p));
                turned(gizmo.motion(Part::Ring(i), &from, &to))
            };
            let steps: Vec<f64> = points.windows(2).map(step).collect();
            assert!(
                steps.iter().all(|degrees| (2.0..12.0).contains(degrees)),
                "{steps:?}"
            );
            assert!((steps.iter().sum::<f64>() - 360.0).abs() < 0.01);
        }
        // In the middle there is no angle.
        let [middle, beside] = [Vec3::ZERO, Vec3::X].map(|off| look(EYE, AT + off));
        assert_eq!(gizmo.motion(Part::Ring(2), &middle, &beside), None);
    }

    #[test]
    fn a_ring_seen_from_its_edge_turns_along_its_line() {
        let gizmo = Gizmo::new(AT, GizmoKind::Rotate);
        // From -Y, so the near side goes to +X.
        let eye = AT - Vec3::Y * 7.0;
        let [from, to] = [-0.5, 0.5].map(|x| look(eye, AT + Vec3::X * x * LONG));
        assert_eq!(gizmo.pick(&from), Some(Part::Ring(2)));
        let degrees = turned(gizmo.motion(Part::Ring(2), &from, &to));
        assert!((degrees - 1f64.to_degrees()).abs() < 0.01, "{degrees}");
    }

    #[test]
    fn factors_are_always_above_0() {
        let gizmo = Gizmo::new(AT, GizmoKind::Scale);
        let on_axis = |share: f32| look(EYE, AT + Vec3::X * share * LONG);
        let by = |share| scaled(gizmo.motion(Part::Axis(0), &on_axis(0.9), &on_axis(share)));
        assert!(by(1.9).distance(Vec3::new(2.0, 1.0, 1.0)) < 1e-3);
        assert!(by(0.4).distance(Vec3::new(0.5, 1.0, 1.0)) < 1e-3);
        assert_eq!(by(-3.0), Vec3::new(0.01, 1.0, 1.0));
        // From above: to the right, up, and far down.
        let long = REACH * SIZE;
        let start = flat(3.0, -2.0, 0.0, 2);
        for (x, y, factor) in [
            (1.0, 0.0, 2.0),
            (0.0, 1.0, 2.0),
            (-1.0, 0.0, 0.5),
            (0.0, -99.0, 0.01),
        ] {
            let end = flat(3.0 + x * long, -2.0 + y * long, 0.0, 2);
            let by = scaled(gizmo.motion(Part::Middle, &start, &end));
            assert!(by.distance(Vec3::splat(factor)) < 1e-3, "{by}");
        }
    }

    #[test]
    fn it_is_as_large_from_anywhere() {
        let gizmo = Gizmo::new(AT, GizmoKind::Move);
        let length = |eye: Eye, distance: f32| {
            let pieces = gizmo.pieces(eye, REACH, Some(Part::Axis(2)));
            // The one under the pointer comes last.
            let last = pieces.last().unwrap();
            assert_eq!((last.part, last.color), (Part::Axis(2), HOVERED));
            let Form::Solid(corners) = &last.form else {
                panic!("no head");
            };
            corners.iter().map(|p| p.z - AT.z).fold(0.0, f32::max) / distance
        };
        let near = length(Eye::Near(AT - Vec3::Y), 1.0);
        let far = length(Eye::Near(AT - Vec3::Y * 80.0), 80.0);
        assert!((near - REACH * SIZE).abs() < 1e-5 && (near - far).abs() < 1e-5);
        assert!((length(Eye::Far(0), 1.0) - near).abs() < 1e-5);
    }
}
