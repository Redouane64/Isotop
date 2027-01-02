// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The gizmo of the tool Select: which handles fit what is selected, and what a drag of
//! one makes of it.

use crate::aim::way;
use crate::change::{
    Allowed, Axes, Change, allowed, axes, changed, middle as middle_of, with_shapes,
};
use crate::group::{bounds, parts};
use crate::line::{ShapeLine, number};
use crate::pull::{Pull, pulls};
use editor_api::{Gizmo, GizmoKind, Motion, Mouse, Open, Part};
use glam::{Quat, Vec3};
use map_api::{Map, PlacedModel};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// In degrees.
pub const ANGLES: [f64; 5] = [1.0, 5.0, 15.0, 45.0, 90.0];
/// Of how many times as large something gets, if it has no size that could go to the grid.
const FACTOR: f32 = 0.1;

/// What people choose for the gizmo.
#[derive(Clone, Copy, PartialEq)]
pub struct Settings {
    /// None hides it, so that everything under it can be reached.
    pub kind: Option<GizmoKind>,
    pub axes: Axes,
    /// The step to turn by, in degrees.
    pub angle: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            kind: Some(GizmoKind::Move),
            axes: Axes::World,
            angle: 15.0,
        }
    }
}

/// What is selected, in one version of the map. Finding it out takes too long for every
/// frame.
pub struct Things {
    /// The folder, the map and its version.
    of: [String; 3],
    /// Of each selected model. Another file can change it while the map stays the same.
    models: Vec<(Vec3, Vec3)>,
    settings: Settings,
    /// The lines that are selected.
    pub lines: BTreeSet<usize>,
    /// Those of the shapes of their entities too.
    pub all: BTreeSet<usize>,
    /// None if they have no place.
    pub middle: Option<Vec3>,
    pub gizmo: Option<Gizmo>,
    /// The handles for single values, if this is only one thing.
    pub pulls: Vec<Pull>,
    /// Why the gizmo is not of the kind that people chose.
    pub refusal: Option<String>,
    /// Whether they turn to the left and the right, seen from above.
    pub turns: bool,
    /// Whether they turn only by 90, 180 or 270 degrees.
    pub only_quarters: bool,
    /// Whether they can move along other axes than those of the map.
    pub has_own_axes: bool,
    /// In metres, along the axes of the gizmo.
    size: Vec3,
    /// Whether that is written in the map, so that it can go to the grid.
    is_box: bool,
    /// What and how large they are, and on which line.
    pub label: String,
}

impl Things {
    pub fn new(open: &Open, lines: BTreeSet<usize>, settings: Settings) -> Option<Self> {
        let map = open.map?;
        let at = (map, open.text);
        let all = with_shapes(map, &lines);
        let middle = middle_of(at, &lines);
        let used = settings.axes_of(settings.kind);
        let can = allowed(&lines, at, open.entity_types, used);
        let kind = settings.kind.filter(|kind| can.fits(*kind));
        let has_other = settings.kind.is_some() && kind.is_none();
        let refusal = settings.kind.filter(|_| has_other).and_then(|kind| {
            let change = match kind {
                GizmoKind::Move => Change::Move(Vec3::X),
                GizmoKind::Rotate => {
                    let (axis, degrees) = (Vec3::Z, 90.0);
                    Change::Rotate { axis, degrees }
                }
                GizmoKind::Scale => {
                    let (by, axes) = (Vec3::splat(2.0), used);
                    Change::Scale { by, axes }
                }
            };
            let around = middle.unwrap_or_default();
            changed(&lines, at, open.entity_types, &change, around).err()
        });
        let kind = kind.or_else(|| (has_other && can.moves).then_some(GizmoKind::Move));
        let axes = axes(&lines, open.text, settings.axes_of(kind));
        let gizmo = kind.zip(middle).map(|(kind, at)| Gizmo {
            at,
            axes,
            kind,
            shown: match kind {
                GizmoKind::Move => [true; 3],
                GizmoKind::Rotate => can.turns,
                GizmoKind::Scale => can.scales,
            },
            has_middle: can.grows,
        });
        let (size, is_box) = size_along(open, map, &lines, &all, axes);
        Some(Self {
            models: sizes(map, &all).collect(),
            of: [open.folder, open.map_name, open.revision].map(String::from),
            label: label(open, map, &lines, size),
            has_own_axes: self::axes(&lines, open.text, Axes::Own) != Vec3::AXES,
            turns: can.turns[2],
            only_quarters: can.only_quarters,
            pulls: pulls(open, &lines, &all, middle),
            settings,
            lines,
            all,
            middle,
            gizmo,
            refusal,
            size,
            is_box,
        })
    }

    /// Whether they are still what is selected and shown.
    pub fn are(&self, open: &Open, lines: &BTreeSet<usize>, settings: Settings) -> bool {
        self.of == [open.folder, open.map_name, open.revision]
            && (&self.lines, self.settings) == (lines, settings)
            && (open.map).is_some_and(|map| sizes(map, &self.all).eq(self.models.iter().copied()))
    }
}

fn sizes(map: &Map, lines: &BTreeSet<usize>) -> impl Iterator<Item = (Vec3, Vec3)> {
    let is_one = |model: &&PlacedModel| model.line.is_some_and(|line| lines.contains(&line));
    map.models.iter().filter(is_one).map(PlacedModel::bounds)
}

impl Settings {
    /// Only along its own axes does everything stay a box when it gets larger.
    fn axes_of(self, kind: Option<GizmoKind>) -> Axes {
        match kind {
            Some(GizmoKind::Scale) => Axes::Own,
            _ => self.axes,
        }
    }
}

impl Allowed {
    fn fits(&self, kind: GizmoKind) -> bool {
        match kind {
            GizmoKind::Move => self.moves,
            GizmoKind::Rotate => self.turns.contains(&true),
            GizmoKind::Scale => self.grows || self.scales.contains(&true),
        }
    }
}

/// While someone holds a part of the gizmo.
pub struct Held {
    pub part: Part,
    pub start: Mouse,
    /// The last place that said how far something turns.
    last: Mouse,
    degrees: f64,
    /// As it was when the button was pressed.
    pub gizmo: Gizmo,
    /// Until then, this can still be a click.
    pub is_drag: bool,
    /// None until the pointer was somewhere that means something.
    pub change: Option<Change>,
}

impl Held {
    pub fn new(mouse: &Mouse, gizmo: Gizmo) -> Option<Self> {
        Some(Self {
            part: gizmo.pick(mouse)?,
            start: *mouse,
            last: *mouse,
            degrees: 0.0,
            gizmo,
            is_drag: false,
            change: None,
        })
    }

    /// Shift turns the steps off.
    pub fn drag(&mut self, mouse: &Mouse, things: &Things, settings: Settings, grid: f32) {
        self.is_drag |= way(self.start.at, mouse.at) > self.start.reach;
        let from = match self.part {
            Part::Ring(_) => &self.last,
            _ => &self.start,
        };
        let Some(motion) = self.gizmo.motion(self.part, from, mouse) else {
            return;
        };
        let has_steps = !mouse.has_shift;
        self.change = Some(match motion {
            Motion::Move(by) if has_steps => {
                let steps = self.gizmo.axes.map(|axis| {
                    let steps = (by.dot(axis) / grid).round();
                    axis * (steps * grid)
                });
                Change::Move(steps.into_iter().sum())
            }
            Motion::Move(by) => Change::Move(by),
            Motion::Rotate { axis, degrees } => {
                self.degrees += degrees;
                self.last = *mouse;
                let step = match things.only_quarters {
                    true => Some(90.0),
                    false => has_steps.then_some(settings.angle),
                };
                let degrees =
                    step.map_or(self.degrees, |step| (self.degrees / step).round() * step);
                Change::Rotate { axis, degrees }
            }
            Motion::Scale { by } => {
                let by = match has_steps {
                    true => self.in_steps(by, things, grid),
                    false => by,
                };
                let axes = Axes::Own;
                Change::Scale { by, axes }
            }
        });
    }

    fn in_steps(&self, by: Vec3, things: &Things, grid: f32) -> Vec3 {
        let step = |i: usize| {
            let size = things.size[i];
            if !things.is_box || size <= 0.0 {
                return ((by[i] / FACTOR).round() * FACTOR).max(FACTOR);
            }
            // Something thinner than the grid can stay so.
            ((size * by[i] / grid).round() * grid).max(grid.min(size)) / size
        };
        match self.part {
            Part::Axis(i) => {
                let mut new = Vec3::ONE;
                new[i] = step(i);
                new
            }
            _ => Vec3::splat(step(things.size.max_position())),
        }
    }
}

/// Where a change takes a point.
pub fn place(change: &Change, gizmo: &Gizmo, p: Vec3) -> Vec3 {
    let off = p - gizmo.at;
    match *change {
        Change::Move(by) => p + by,
        Change::Rotate { axis, degrees } => {
            let angle = (degrees % 360.0).to_radians() as f32;
            gizmo.at + Quat::from_axis_angle(axis, angle) * off
        }
        Change::Place { axis, degrees, by } => {
            place(&Change::Rotate { axis, degrees }, gizmo, p) + by
        }
        Change::Scale { by, .. } => {
            let along = [0, 1, 2].map(|i| gizmo.axes[i] * off.dot(gizmo.axes[i]) * by[i]);
            gizmo.at + along.into_iter().sum::<Vec3>()
        }
    }
}

/// What the label and the bottom of the window say about a change.
pub fn amount(change: &Change, things: &Things, new: &BTreeMap<usize, String>) -> String {
    match *change {
        Change::Move(by) => format!("{} m", three(by).join(" ")),
        Change::Rotate { degrees, .. } | Change::Place { degrees, .. } => {
            format!("{}°", short(degrees % 360.0))
        }
        Change::Scale { by, .. } => {
            let text = new.values().next().filter(|_| things.all.len() == 1);
            let radius = text.and_then(|text| radius(&ShapeLine::new(text)?));
            radius.unwrap_or_else(|| meters(things.size * by))
        }
    }
}

/// The line of the entity of each shape, model, mark and light that has one.
pub fn owners(map: &Map) -> HashMap<usize, usize> {
    let shapes = parts(map);
    shapes
        .filter_map(|(line, entity)| line.zip(entity.line))
        .collect()
}

/// How large things are along some axes, and whether their line says so.
fn size_along(
    open: &Open,
    map: &Map,
    lines: &BTreeSet<usize>,
    all: &BTreeSet<usize>,
    along: [Vec3; 3],
) -> (Vec3, bool) {
    if let Some((min, max)) = only(open, lines).and_then(|(_, shape)| shape.corners()) {
        let size = (max - min).as_vec3();
        let own = axes(lines, open.text, Axes::Own);
        let along = along.map(|axis| {
            let parts = [0, 1, 2].map(|i| axis.dot(own[i]).abs() * size[i]);
            parts.into_iter().sum()
        });
        return (along.into(), true);
    }
    let size = bounds(map, all).map_or(Vec3::ZERO, |(min, max)| max - min);
    (size, false)
}

fn only<'a>(open: &Open<'a>, lines: &BTreeSet<usize>) -> Option<(usize, ShapeLine<'a>)> {
    let line = *lines.first().filter(|_| lines.len() == 1)?;
    let text = open.text.lines().nth(line.checked_sub(1)?)?;
    Some((line, ShapeLine::new(text)?))
}

/// Such as `Box, 3 x 2 x 4 m, line 12`.
fn label(open: &Open, map: &Map, lines: &BTreeSet<usize>, size: Vec3) -> String {
    let has_size = size != Vec3::ZERO;
    let Some((line, shape)) = only(open, lines) else {
        let count = format!("{} selected", lines.len());
        return match has_size {
            true => format!("{count}, {}", meters(size)),
            false => count,
        };
    };
    let entity = map.entities.iter().find(|entity| entity.line == Some(line));
    let name = match (entity, shape.kind) {
        (Some(entity), _) => {
            let name = entity.properties.iter().find(|(name, _)| name == "name");
            let name = name.map_or("", |(_, name)| name);
            format!("{} {name}", entity.type_name).trim_end().into()
        }
        (_, "spawn") => "player start".into(),
        (_, "model") => {
            let model = map.models.iter().find(|model| model.line == Some(line));
            let name = model.map_or("", |model| &model.name);
            format!("model {name}").trim_end().into()
        }
        (_, kind) => String::from(kind),
    };
    let mut first = name.chars();
    let capital = first.next().map(|c| c.to_uppercase().to_string());
    let name = capital.unwrap_or_default() + first.as_str();
    let large = has_size.then(|| meters(size)).or_else(|| radius(&shape));
    match large {
        Some(large) => format!("{name}, {large}, line {line}"),
        None => format!("{name}, line {line}"),
    }
}

fn radius(shape: &ShapeLine) -> Option<String> {
    let radius = shape
        .number("radius", 0.0)
        .filter(|_| shape.kind == "light")?;
    Some(format!("radius {} m", short(radius)))
}

/// Nobody reads more than millimetres while something moves.
fn short(n: f64) -> String {
    number((n * 1e3).round() / 1e3)
}

fn three(p: Vec3) -> [String; 3] {
    p.to_array().map(|n| short(f64::from(n)))
}

fn meters(size: Vec3) -> String {
    format!("{} m", three(size).join(" x "))
}
