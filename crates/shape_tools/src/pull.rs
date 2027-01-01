// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Handles for single values of the thing that is selected, such as how far a lamp shines
//! or where a door goes. The meaning of its values decides which it gets.

mod on_path;

pub use on_path::OnPath;

use crate::COLOR;
use crate::aim::{aimed_at, box_edges, brushes, edges, way};
use crate::change::{Says, Thing, angle_text, things};
use crate::group::bounds;
use crate::line::{ShapeLine, number};
use crate::path::why;
use editor_api::egui::Color32;
use editor_api::{
    At, Gizmo, GizmoKind, Handle, Home, Line, Motion, Mouse, Open, Part, towards_viewer,
};
use glam::{DVec3, Vec3};
use map_api::{MAX_COORDINATE, Map, PlacedModel};
use std::collections::BTreeSet;
use world::Value;

/// What the map format allows, in metres and degrees.
const RADIUS: [f64; 2] = [0.01, MAX_COORDINATE as f64];
const CONE: [f64; 2] = [1.0, 180.0];
/// The step of a cone, in degrees.
const CONE_STEP: f64 = 5.0;
/// Without steps, angles go by this.
const FINE_ANGLE: f64 = 0.1;
/// Nothing gets thinner than this without steps, in metres.
const THIN: f64 = 0.01;
/// How far a cross goes to each side, in metres.
const CROSS: f32 = 0.2;
/// About how high the eyes of a player are, who looks there.
const EYES: f32 = 1.6;

/// The steps that people chose for a drag. None if they hold Shift.
pub type Steps = Option<(f32, f64)>;

/// A value, as a place that people can drag.
#[derive(Clone, Debug, PartialEq)]
pub enum Pull {
    /// How far a lamp at this place shines. The handle is on the circle around it, below
    /// this axis.
    Radius {
        at: Vec3,
        axis: usize,
        radius: f64,
    },
    Cone(Cone),
    /// In degrees, seen from above.
    Facing {
        from: Vec3,
        degrees: f64,
        /// None for that of a statement.
        property: Option<Property>,
    },
    Way {
        /// Where the handle would be if the way was 0.
        home: Vec3,
        way: DVec3,
        property: Property,
        has_shapes: bool,
    },
    Path(OnPath),
    /// The lower and the higher one of an area. The handle is at one of its eight.
    Corner {
        ends: [DVec3; 2],
        is_high: [bool; 3],
        /// Which properties they are.
        properties: [usize; 2],
    },
}

/// How wide a spotlight is. The handle is on the ring at its end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cone {
    at: Vec3,
    /// How far away the place is that it points to.
    distance: f32,
    radius: f32,
    /// Where it shines, and the way from there to the handle. Both are 1 long.
    direction: Vec3,
    side: Vec3,
    degrees: f64,
}

/// One of an entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Property {
    pub name: String,
    /// Its number in the line. None if that leaves it out.
    written: Option<usize>,
}

impl Cone {
    /// The middle of the ring, and its radius. As the window draws them.
    fn ring(&self) -> (Vec3, f32) {
        let (sin, cos) = (self.degrees.to_radians() as f32 / 2.0).sin_cos();
        let edge = (self.distance / cos.max(1e-6)).min(self.radius);
        (self.at + self.direction * edge * cos, edge * sin)
    }

    fn dragged(&self, from: &Mouse, to: &Mouse) -> Option<f64> {
        let (middle, wide) = self.ring();
        let handle = middle + self.side * wide;
        let across = self.direction.cross(self.side);
        // Its angle is on the surface that both ways are on, unless that is seen from its edge.
        let half = if across.dot(look(from.at)).abs() > 0.3 {
            let off = handle + slide(handle, across, from, to)? - self.at;
            off.dot(self.side).max(0.0).atan2(off.dot(self.direction))
        } else {
            let wide = wide + along(handle, self.side, from, to)?;
            let depth = middle.distance(self.at).max(self.radius * 0.05);
            wide.max(0.0).atan2(depth)
        };
        Some(f64::from(half).to_degrees() * 2.0)
    }
}

/// The handles of the only thing on these lines. `all` are those of its shapes too, and
/// `middle` is where the gizmo is.
pub fn pulls(
    open: &Open,
    lines: &BTreeSet<usize>,
    all: &BTreeSet<usize>,
    middle: Option<Vec3>,
) -> Vec<Pull> {
    let (Some(map), Some(middle), Some(line)) = (open.map, middle, lines.first()) else {
        return Vec::new();
    };
    let found = things(lines, (map, open.text), open.entity_types);
    let found = found.ok().filter(|_| lines.len() == 1);
    let Some(thing) = found.as_ref().and_then(|found| found.get(line)) else {
        return Vec::new();
    };
    let found = match thing.shape.kind {
        "light" => of_light(map, *line, &thing.shape),
        "path" => {
            let named = map.paths.iter().find(|path| path.line == Some(*line));
            let handles = named.map_or(Vec::new(), |named| on_path::handles(&named.path));
            return handles.into_iter().map(Pull::Path).collect();
        }
        "entity" => return of_entity(map, all, middle, thing),
        _ => None,
    };
    found.unwrap_or_else(|| of_facing(&thing.shape, middle).into_iter().collect())
}

fn of_light(map: &Map, line: usize, shape: &ShapeLine) -> Option<Vec<Pull>> {
    let light = map.lights.iter().find(|light| light.line == Some(line))?;
    let (at, far) = (light.position, light.radius);
    let radius = shape.number("radius", far.into())?;
    // Below X and Y, where no arrow of a gizmo is. Every 2D view shows one of them.
    let mut pulls: Vec<_> = (0..2)
        .map(|axis| Pull::Radius { at, axis, radius })
        .collect();
    if let (Some(cone), Some((_, toward))) = (light.cone, shape.spot()) {
        let direction = cone.direction;
        let known = f64::from(cone.edge.clamp(-1.0, 1.0).acos()).to_degrees() * 2.0;
        let degrees = shape.number("cone", stepped(known, 0.0, None, 0.01))?;
        // Also not under the arrows.
        let (right, up) = direction.any_orthonormal_pair();
        let sides = [right, up].map(|side| match side.element_sum() > 0.0 {
            true => -side,
            false => side,
        });
        pulls.extend(sides.map(|side| {
            Pull::Cone(Cone {
                at,
                distance: at.distance(toward),
                radius: far,
                direction,
                side,
                degrees,
            })
        }));
    }
    Some(pulls)
}

/// Of a player start or a ladder.
fn of_facing(shape: &ShapeLine, middle: Vec3) -> Option<Pull> {
    let from = match shape.kind {
        "spawn" => middle + Vec3::Z * EYES,
        "ladder" => middle,
        _ => return None,
    };
    let degrees = shape.number("facing", 0.0)?;
    let property = None;
    Some(Pull::Facing {
        from,
        degrees,
        property,
    })
}

fn of_entity(map: &Map, all: &BTreeSet<usize>, middle: Vec3, thing: &Thing) -> Vec<Pull> {
    let Some((entity, _)) = thing.entity else {
        return Vec::new();
    };
    let models = map.models.iter().map(|model| model.line);
    let mut shapes = brushes(map).map(|brush| brush.line).chain(models).flatten();
    let has_shapes = shapes.any(|line| all.contains(&line));
    // Beside the gizmo, which could cover the middle.
    let corner = bounds(map, all).filter(|_| has_shapes);
    let home = corner.map_or(middle, |(min, _)| min);
    let facing = |property, degrees| Pull::Facing {
        from: middle,
        degrees,
        property: Some(property),
    };
    let to = |property, way| Pull::Way {
        home,
        way,
        property,
        has_shapes,
    };
    let mut pulls = Vec::new();
    let mut corners = Vec::new();
    for (i, says) in thing.values() {
        let (name, value) = &entity.properties[i];
        let property = Property {
            name: name.clone(),
            written: Some(i),
        };
        match says {
            Says::Corner => corners.extend(thing.shape.vector(i).map(|p| (i, p))),
            Says::Way => pulls.extend(thing.shape.vector(i).map(|way| to(property, way))),
            Says::Facing => {
                let degrees = value.trim().parse().ok().filter(|n: &f64| n.is_finite());
                pulls.extend(degrees.map(|degrees| facing(property, degrees)));
            }
            Says::Place => {}
        }
    }
    for (known, says) in thing.defaults() {
        let property = Property {
            name: known.name.clone(),
            written: None,
        };
        match (&known.default, says) {
            (Value::Vector(way), Says::Way) => {
                let way = way.as_dvec3().map(|n| stepped(n, 0.0, None, 1e-4));
                pulls.push(to(property, way));
            }
            (Value::Number(degrees), Says::Facing) => pulls.push(facing(property, *degrees)),
            _ => {}
        }
    }
    if let [(low, a), (high, b)] = corners[..] {
        pulls.extend((0..8).map(|i| Pull::Corner {
            ends: [a.min(b), a.max(b)],
            is_high: [0, 1, 2].map(|axis| i >> axis & 1 == 1),
            properties: [low, high],
        }));
    }
    pulls
}

impl Pull {
    pub fn handle(&self) -> Handle {
        let (at, home) = match self {
            Self::Path(on) => return on.handle(),
            Self::Radius { at, axis, radius } => {
                let off = Vec3::AXES[*axis] * *radius as f32;
                (*at - off, Some(Home::Place(*at)))
            }
            Self::Cone(cone) => {
                let (middle, wide) = cone.ring();
                (middle + cone.side * wide, Some(Home::Place(middle)))
            }
            Self::Facing { from, degrees, .. } => {
                (*from + forward(*degrees), Some(Home::Direction(*from)))
            }
            Self::Way {
                home,
                way,
                has_shapes,
                ..
            } => {
                // A way of 0 would lie on its home in every view. A mark is dragged there.
                let is_hidden = *way != DVec3::ZERO || !has_shapes;
                let at = *home + way.as_vec3();
                (at, is_hidden.then_some(Home::Place(*home)))
            }
            Self::Corner { ends, is_high, .. } => {
                let middle = (ends[0] + ends[1]) / 2.0;
                let at = corner(ends, is_high).as_vec3();
                (at, Some(Home::Place(middle.as_vec3())))
            }
        };
        Handle {
            at,
            color: COLOR,
            home,
        }
    }

    /// What people call it.
    pub fn name(&self) -> &str {
        match self {
            Self::Radius { .. } => "radius",
            Self::Cone(_) => "cone",
            Self::Path(on) => on.name(),
            Self::Corner { .. } => "size",
            Self::Way { property, .. } => &property.name,
            Self::Facing { property, .. } => property.as_ref().map_or("facing", |p| &p.name),
        }
    }

    /// Such as `4 m`.
    pub fn amount(&self) -> String {
        let three = |p: DVec3, between| {
            let short = |n| number(stepped(n, 0.0, None, 1e-3));
            format!("{} m", p.to_array().map(short).join(between))
        };
        match self {
            Self::Radius { radius, .. } => format!("{} m", number(*radius)),
            Self::Cone(Cone { degrees, .. }) | Self::Facing { degrees, .. } => {
                format!("{}°", number(*degrees))
            }
            Self::Way { way, .. } => three(*way, " "),
            Self::Path(on) => on.amount(),
            Self::Corner { ends, .. } => three(ends[1] - ends[0], " x "),
        }
    }

    /// The line with this value.
    pub fn written(&self, shape: &ShapeLine) -> String {
        let edits = match self {
            Self::Radius { radius, .. } => shape.set("radius", &number(*radius)),
            Self::Cone(cone) => shape.set("cone", &number(cone.degrees)),
            Self::Path(on) => return on.written(shape),
            Self::Facing {
                degrees, property, ..
            } => match property {
                None => shape.set("facing", &angle_text(*degrees)),
                Some(property) => property.with(shape, &angle_text(*degrees)),
            },
            Self::Way { way, property, .. } => match property.written {
                Some(i) => shape.with_vector(i, *way),
                None => property.with(shape, &way.to_array().map(number).join(" ")),
            },
            Self::Corner {
                ends, properties, ..
            } => {
                let both = properties.iter().zip(ends);
                both.flat_map(|(i, end)| shape.with_vector(*i, *end))
                    .collect()
            }
        };
        shape.replaced(edits)
    }

    /// The same after a drag. None where the pointer means nothing, such as in the sky, and
    /// an error if nothing can be like that.
    fn dragged(&self, from: &Mouse, to: &Mouse, steps: Steps) -> Option<Result<Self, String>> {
        if let Self::Path(on) = self {
            let new = on.dragged(from, to, steps)?;
            return Some(new.map(Self::Path).map_err(|error| why(&error)));
        }
        let grid = steps.map(|(grid, _)| f64::from(grid));
        let handle = self.handle().seen(from.at.eye(), from.reach)?;
        let mut new = self.clone();
        match &mut new {
            Self::Path(_) => {}
            Self::Radius { axis, radius, .. } => {
                let by = along(handle, -Vec3::AXES[*axis], from, to)?;
                let least = grid.map_or(RADIUS[0], |grid| grid.min(*radius));
                *radius = stepped(*radius, by.into(), grid, 1e-4).clamp(least, RADIUS[1]);
            }
            Self::Cone(cone) => {
                let by = cone.dragged(from, to)? - cone.degrees;
                let step = steps.map(|_| CONE_STEP);
                let degrees = stepped(cone.degrees, by, step, FINE_ANGLE);
                cone.degrees = degrees.clamp(CONE[0], CONE[1]);
            }
            Self::Facing {
                from: at, degrees, ..
            } => {
                let look = match from.at {
                    At::Ray { from, .. } => (*at - from).normalize_or_zero(),
                    At::Flat { .. } => look(from.at),
                };
                let level = (look * Vec3::new(1.0, 1.0, 0.0)).normalize_or_zero();
                // From beside, it stays as far away as it is.
                let across = if look.z.abs() > 0.2 { Vec3::Z } else { level };
                let off = handle + slide(handle, across, from, to)? - *at;
                let angle = f64::from(off.y).atan2(off.x.into()).to_degrees();
                // The shorter way around.
                let by = (angle - *degrees + 180.0).rem_euclid(360.0) - 180.0;
                let turned = stepped(*degrees, by, steps.map(|(_, angle)| angle), FINE_ANGLE);
                if turned != *degrees {
                    *degrees = turned.rem_euclid(360.0);
                }
            }
            Self::Way { way, .. } => {
                let axes = [0, 1, 2].into_iter().filter(|i| way[*i] != 0.0);
                let axes: Vec<_> = axes.collect();
                let by = match (axes.as_slice(), from.at) {
                    // On a screen, a free place could mean any depth.
                    (&[i], At::Ray { .. }) => {
                        Vec3::AXES[i] * along(handle, Vec3::AXES[i], from, to)?
                    }
                    _ => slide(handle, flat(from.at), from, to)?,
                };
                *way = moved(*way, by, grid);
            }
            Self::Corner { ends, is_high, .. } => {
                let by = slide(handle, flat(from.at), from, to)?;
                let goal = moved(corner(ends, is_high), by, grid);
                let least = DVec3::splat(grid.unwrap_or(THIN)).min(ends[1] - ends[0]);
                let [low, high] = *ends;
                for i in 0..3 {
                    match is_high[i] {
                        true => ends[1][i] = goal[i].max(low[i] + least[i]),
                        false => ends[0][i] = goal[i].min(high[i] - least[i]),
                    }
                }
            }
        }
        Some(Ok(new))
    }

    /// What it leads to, in front of the map. While someone drags it, all of that.
    pub fn draw(&self, map: &Map, all: &BTreeSet<usize>, is_held: bool, lines: &mut Vec<Line>) {
        let mut add = |ends: [Vec3; 2], color: Color32| lines.push(Line { ends, color });
        match self {
            Self::Way {
                home,
                way,
                has_shapes,
                ..
            } if *way != DVec3::ZERO => {
                let color = COLOR.gamma_multiply(0.7);
                let by = way.as_vec3();
                add([*home, *home + by], color);
                if *has_shapes {
                    let own = |line| all.contains(&line);
                    let shapes = brushes(map).filter(|brush| brush.line.is_some_and(own));
                    let models = map.models.iter().filter(|m| m.line.is_some_and(own));
                    let models = models.filter_map(PlacedModel::around);
                    let models = models.flat_map(|around| edges(&around).collect::<Vec<_>>());
                    let edges = shapes.flat_map(edges).chain(models);
                    edges.for_each(|ends| add(ends.map(|p| p + by), color));
                } else {
                    for axis in Vec3::AXES {
                        let end = *home + by;
                        add([end - axis * CROSS, end + axis * CROSS], color);
                    }
                }
            }
            Self::Path(on) if is_held => on.draw(lines),
            Self::Corner { ends, .. } if is_held => {
                box_edges((ends[0].as_vec3(), ends[1].as_vec3())).for_each(|ends| add(ends, COLOR));
            }
            _ => {}
        }
    }
}

impl Property {
    fn with(&self, shape: &ShapeLine, value: &str) -> Vec<(std::ops::Range<usize>, String)> {
        match self.written {
            Some(i) => shape.with_value(i, value).into_iter().collect(),
            None => vec![shape.with_new(&self.name, value)],
        }
    }
}

/// While someone holds a handle.
pub struct Pulling {
    pub start: Mouse,
    old: Pull,
    /// Until then, this can still be a click.
    pub is_drag: bool,
    /// None until the pointer was somewhere that means something.
    pub new: Option<Pull>,
    /// Why the last place of the pointer doesn't count. Then `new` is still the one before.
    pub refusal: Option<String>,
}

impl Pulling {
    /// The handle under the pointer.
    pub fn new(mouse: &Mouse, pulls: &[Pull]) -> Option<Self> {
        let near = pulls.iter().filter_map(|pull| {
            let at = pull.handle().seen(mouse.at.eye(), mouse.reach)?;
            let (off, _) = aimed_at(mouse, 0, at)?;
            Some((off, pull))
        });
        let (_, nearest) = near.min_by(|a, b| a.0.total_cmp(&b.0))?;
        Some(Self {
            start: *mouse,
            old: nearest.clone(),
            is_drag: false,
            new: None,
            refusal: None,
        })
    }

    pub fn drag(&mut self, mouse: &Mouse, grid: f32, angle: f64) {
        self.is_drag |= way(self.start.at, mouse.at) > self.start.reach;
        if self.is_drag {
            let steps = (!mouse.has_shift).then_some((grid, angle));
            match self.old.dragged(&self.start, mouse, steps) {
                Some(Ok(new)) => (self.new, self.refusal) = (Some(new), None),
                Some(Err(why)) => self.refusal = Some(why),
                None => {}
            }
        }
    }

    /// The point of a path that it belongs to.
    pub fn point(&self) -> Option<usize> {
        match &self.old {
            Pull::Path(on) => Some(on.point),
            _ => None,
        }
    }

    /// The new line. The same as before if the handle is back where it was.
    pub fn written(&self, shape: &ShapeLine) -> Option<String> {
        let new = self.new.as_ref()?;
        Some(match *new == self.old {
            true => shape.text.into(),
            false => new.written(shape),
        })
    }
}

/// The new number after a drag by some amount: on the next step, or without steps, with no
/// more digits than `fine`. What hardly moved stays as it is.
fn stepped(old: f64, by: f64, step: Option<f64>, fine: f64) -> f64 {
    let step = match step {
        Some(step) if (by / step).round() == 0.0 => return old,
        Some(step) => step,
        None => fine,
    };
    // Without what the computer can't write exactly, such as 0.1.
    let new = ((old + by) / step).round() * step;
    (new * 1e4).round() / 1e4
}

fn moved(p: DVec3, by: Vec3, grid: Option<f64>) -> DVec3 {
    let limit = DVec3::splat(MAX_COORDINATE.into());
    let new = [0, 1, 2].map(|i| match by[i] == 0.0 {
        true => p[i],
        false => stepped(p[i], by[i].into(), grid, 1e-4),
    });
    DVec3::from_array(new).clamp(-limit, limit)
}

fn corner([low, high]: &[DVec3; 2], is_high: &[bool; 3]) -> DVec3 {
    let sides = [0, 1, 2].map(|i| if is_high[i] { high[i] } else { low[i] });
    sides.into()
}

fn forward(degrees: f64) -> Vec3 {
    let (sin, cos) = degrees.to_radians().sin_cos();
    Vec3::new(cos as f32, sin as f32, 0.0)
}

/// From the viewer to the pointer, or the other way around in a 2D view.
fn look(at: At) -> Vec3 {
    match at {
        At::Ray { direction, .. } => direction,
        At::Flat { along, .. } => towards_viewer(along),
    }
}

/// Across what something moves that can go anywhere: along the ground, unless that is hard
/// to aim at. As marks do.
fn flat(at: At) -> Vec3 {
    let look = look(at).abs();
    Vec3::AXES[if look.z > 0.25 {
        2
    } else {
        look.max_position()
    }]
}

/// How far the pointer went along an axis through a place. None if the axis points at the
/// viewer.
fn along(place: Vec3, axis: Vec3, from: &Mouse, to: &Mouse) -> Option<f32> {
    let by = moves(place, axis, Part::Axis(0), from, to)?;
    (axis.dot(look(from.at)).abs() < 0.97).then_some(by.dot(axis))
}

/// How far it went on a flat surface through a place.
fn slide(place: Vec3, across: Vec3, from: &Mouse, to: &Mouse) -> Option<Vec3> {
    moves(place, across, Part::Plane(0), from, to)
}

fn moves(place: Vec3, axis: Vec3, part: Part, from: &Mouse, to: &Mouse) -> Option<Vec3> {
    let mut gizmo = Gizmo::new(place, GizmoKind::Move);
    gizmo.axes[0] = axis;
    match gizmo.motion(part, from, to)? {
        Motion::Move(by) => Some(by),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::select::SelectTool;
    use editor_api::{Action, Key, Request, Tool};
    use world::{EntityType, EntityTypes, Meaning};

    const START: &str = "isotope-map 1\nspawn at 40 40 0\n";

    fn types() -> EntityTypes {
        let mut types = EntityTypes::default();
        let shifter = EntityType::new("shifter", "")
            .property("goes", Vec3::new(0.0, 0.0, 2.5), "")
            .means(Meaning::Way)
            .needs_shapes();
        let fan = EntityType::new("fan", "")
            .property("origin", Vec3::ZERO, "")
            .property("aim", 0.0, "")
            .means(Meaning::Facing)
            .property("kick", Vec3::ZERO, "")
            .means(Meaning::Way);
        types.register(shifter).unwrap();
        types.register(fan).unwrap();
        types
    }

    fn with<T>(text: &str, act: impl FnOnce(&Open) -> T) -> T {
        let map = map_text::parse(text.as_bytes()).unwrap();
        act(&Open {
            folder: "game",
            map_name: "maps/start.map",
            map: Some(&map),
            text,
            revision: text,
            entity_types: &types(),
            groups: &[],
            library: &(),
            files: &(),
            shown_file: None,
            unsaved: &[],
            visible_marks: &(),
        })
    }

    fn act(
        tool: &mut SelectTool,
        open: &Open,
        (action, at): (Action, At),
        has_shift: bool,
    ) -> Vec<Request> {
        let mut requests = Vec::new();
        let mouse = Mouse {
            action,
            at,
            reach: 0.01,
            has_shift,
        };
        tool.mouse(&mouse, open, &mut requests);
        requests
    }

    /// What the third line of a map says after a drag while only that is selected. The
    /// same if nothing changes.
    fn pull(lines: &str, has_shift: bool, from: At, to: At) -> String {
        with(&format!("{START}{lines}\n"), |open| {
            let mut tool = SelectTool::new(Default::default());
            tool.select(&[3], open);
            // Shift would select more.
            assert!(act(&mut tool, open, (Action::Press, from), false).is_empty());
            assert!(act(&mut tool, open, (Action::Drag, to), has_shift).is_empty());
            let requests = act(&mut tool, open, (Action::Release, to), has_shift);
            let [request] = &requests[..] else {
                assert!(requests.is_empty(), "{} steps to undo", requests.len());
                return lines.lines().next().unwrap().into();
            };
            assert_eq!(tool.selected(open), Some(3));
            let edit = &request.input["edits"][0];
            assert_eq!((&edit["line"], &edit["remove"]), (&3.into(), &1.into()));
            let new = edit["insert"][0].as_str().unwrap();
            let rest: String = lines
                .lines()
                .skip(1)
                .map(|line| format!("\n{line}"))
                .collect();
            map_text::parse(format!("{START}{new}{rest}\n").as_bytes()).unwrap();
            new.into()
        })
    }

    fn view(along: usize, x: f32, y: f32) -> At {
        let point = match along {
            0 => Vec3::new(0.0, x, y),
            1 => Vec3::new(x, 0.0, y),
            _ => Vec3::new(x, y, 0.0),
        };
        At::Flat { point, along }
    }

    fn above(x: f32, y: f32) -> At {
        view(2, x, y)
    }

    fn ray(from: [f32; 3], to: [f32; 3]) -> At {
        let (from, to) = (Vec3::from(from), Vec3::from(to));
        let direction = (to - from).normalize();
        At::Ray { from, direction }
    }

    #[test]
    fn a_lamp_gets_another_radius_on_its_circle() {
        let lamp = |radius: &str| format!("light at 5 1 1.5 radius {radius} brightness 2 # lamp");
        let old = lamp("4");
        // From above, from the front and from the right.
        for (from, to) in [
            (above(1.0, 1.0), above(-0.2, 1.3)),
            (above(5.0, -3.0), above(5.3, -4.2)),
            (view(1, 1.0, 1.5), view(1, -0.2, 3.0)),
            (view(0, -3.0, 1.5), view(0, -4.2, 3.0)),
        ] {
            assert_eq!(pull(&old, false, from, to), lamp("5"));
        }
        let free = pull(&old, true, above(1.0, 1.0), above(-0.2, 1.3));
        assert_eq!(free, lamp("5.2"));
        // In the 3D view, along the axis, however high the pointer is.
        let eye = [1.0, -5.0, 1.5];
        let to = ray(eye, [2.0, 1.0, 1.5]);
        assert_eq!(pull(&old, false, ray(eye, [1.0, 1.0, 1.5]), to), lamp("3"));
        // It never gets smaller than the grid.
        assert_eq!(
            pull(&old, false, above(1.0, 1.0), above(9.0, 1.0)),
            lamp("0.5")
        );
        // Beside the circle, there is no handle.
        assert_eq!(pull(&old, false, above(5.0, 5.0), above(5.0, 6.0)), old);
    }

    #[test]
    fn a_spotlight_gets_another_cone_on_the_ring_at_its_end() {
        // Its ring is 3 m below it, and 3 m wide.
        let down = |cone: &str| format!("light at 0 0 4 radius 9 toward 0 0 1{cone}");
        let old = down(" cone 90");
        // 30 degrees to each side, from the front and from above.
        let wide = 3.0 * 30f32.to_radians().tan();
        let from_the_front = pull(&old, false, view(1, -3.0, 1.0), view(1, -wide, 1.0));
        assert_eq!(from_the_front, down(" cone 60"));
        let from_above = pull(&old, false, above(-3.0, 0.0), above(-wide - 0.05, 0.0));
        assert_eq!(from_above, down(" cone 60"));
        let to = view(1, -wide - 0.05, 1.0);
        assert_eq!(pull(&old, true, view(1, -3.0, 1.0), to), down(" cone 61.4"));
        // The other way around it is as narrow as possible, and never wider than half a ball.
        let far = pull(&old, false, view(1, -3.0, 1.0), view(1, 3.0, 1.0));
        assert_eq!(far, down(" cone 1"));
        let up = pull(&old, false, view(1, -3.0, 1.0), view(1, -3.0, 8.0));
        assert_eq!(up, down(" cone 180"));
        // Without a word for it, it is 60.
        let added = pull(&down(""), false, view(1, -wide, 1.0), view(1, -3.0, 1.0));
        assert_eq!(added, down("  cone 90"));
    }

    #[test]
    fn an_arrow_turns_a_player_start_and_a_ladder_by_the_angle() {
        // A little past the arrow of the gizmo.
        let far = 0.234;
        let (sin, cos) = 50f32.to_radians().sin_cos();
        let to = above(3.0 + cos, 2.0 + sin);
        let start = pull("spawn at 3 2 0 # start", false, above(3.0 + far, 2.0), to);
        assert_eq!(start, "spawn at 3 2 0  facing 45 # start");
        let start = pull("spawn at 3 2 0 facing 90", true, above(3.0, 2.0 + far), to);
        assert_eq!(start, "spawn at 3 2 0 facing 50");
        let ladder = "ladder min 2.5 1.5 0 max 3.5 2.5 4 facing 180";
        let to = above(3.0, 1.0);
        let ladder = pull(ladder, false, above(3.0 - far, 2.0), to);
        assert_eq!(ladder, "ladder min 2.5 1.5 0 max 3.5 2.5 4 facing 270");
        // As high as the eyes, also for someone who looks at it from there.
        let eye = [3.0, -8.0, 1.6];
        let from = ray(eye, [5.34, 2.0, 1.6]);
        let turned = pull("spawn at 3 2 0", false, from, ray(eye, [0.0, 2.0, 1.6]));
        assert_eq!(turned, "spawn at 3 2 0  facing 180");
    }

    /// One metre wide, and the way of its type is 2.5 m up.
    const SHIFTER: &str = "entity shifter name a # up\nbox min 0 0 0 max 1 1 2 texture b entity a";

    #[test]
    fn something_that_goes_elsewhere_shows_where_and_gets_another_way() {
        let written = |way| format!("entity shifter name a goes \"{way}\" # up");
        let to = view(1, 1.1, 2.9);
        assert_eq!(
            pull(SHIFTER, false, view(1, 0.0, 2.5), to),
            "entity shifter name a  goes \"1 0 3\" # up"
        );
        let sideways = SHIFTER.replace("a # up", "a goes \"2 0.10 0\" # up");
        let new = pull(&sideways, false, above(2.0, 0.1), above(2.9, 0.2));
        assert_eq!(new, written("3 0.10 0"));
        let new = pull(&sideways, true, above(2.0, 0.1), above(2.9, 0.25));
        assert_eq!(new, written("2.9 0.25 0"));
        // In the 3D view, it stays on its axis.
        let eye = [-3.0, -8.0, 1.0];
        let from = ray(eye, [0.0, 0.0, 2.5]);
        let new = pull(SHIFTER, false, from, ray(eye, [0.6, 0.0, 4.1]));
        assert_eq!(new, "entity shifter name a  goes \"0 0 4\" # up");
        with(&format!("{START}{SHIFTER}\n"), |open| {
            let mut tool = SelectTool::new(Default::default());
            tool.select(&[3], open);
            let mut lines = Vec::new();
            tool.draw(open, &mut lines);
            let top = lines.iter().flat_map(|line| line.ends).map(|p| p.z);
            assert_eq!(top.fold(0.0, f32::max), 4.5);
            // From above, the handle would lie on the door, which moves there.
            act(&mut tool, open, (Action::Press, above(0.0, 0.0)), false);
            act(&mut tool, open, (Action::Drag, above(-2.0, 0.0)), false);
            assert_eq!(tool.label(open).unwrap().1, "-2 0 0 m");
            tool.key(Key::Escape, open, &mut Vec::new());
            // One of its shapes alone has none of this.
            tool.select(&[4], open);
            let mut handles = Vec::new();
            tool.handles(open, &mut handles);
            assert_eq!(handles, []);
        });
    }

    #[test]
    fn an_entity_without_shapes_has_a_cross_and_an_arrow() {
        let fan = "entity fan origin \"3 2 1\" aim 90 kick \"0 2 0\"";
        let kicked = pull(fan, false, above(3.0, 4.0), above(2.0, 4.0));
        assert_eq!(kicked, fan.replace("0 2 0", "-1 2 0"));
        let aimed = pull(fan, false, above(3.0, 2.234), above(2.0, 2.0));
        assert_eq!(aimed, fan.replace("90", "180"));
        // Where it goes nowhere, its mark moves it.
        let still = fan.replace("0 2 0", "0 0 0");
        let moved = pull(&still, false, above(3.0, 2.0), above(4.0, 2.0));
        assert_eq!(moved, still.replace("3 2 1", "4 2 1"));
    }

    #[test]
    fn an_area_gets_larger_by_its_corners() {
        let area = |min, max| format!("entity trigger max \"{max}\" min \"{min}\" # here");
        let old = area("4 4.10 0", "6 6 1");
        let new = pull(&old, false, above(6.0, 4.1), above(7.1, 3.0));
        assert_eq!(new, area("4 3 0", "7 6 1"));
        let new = pull(&old, false, view(1, 4.0, 1.0), view(1, 3.0, 2.2));
        assert_eq!(new, area("3 4.10 0", "6 6 2"));
        // It keeps some of its size.
        let new = pull(&old, false, above(6.0, 6.0), above(0.0, 0.0));
        assert_eq!(new, area("4 4.10 0", "4.5 4.6 1"));
        let new = pull(&old, true, above(6.0, 6.0), above(0.0, 6.0));
        assert_eq!(new, area("4 4.10 0", "4.01 6 1"));
        // The words can be the wrong way around.
        let new = pull(
            &area("6 6 1", "4 4 0"),
            false,
            above(6.0, 6.0),
            above(7.0, 7.0),
        );
        assert_eq!(new, area("4 4 0", "7 7 1"));
        // No corner is far away from the map.
        let new = pull(&old, false, above(6.0, 6.0), above(1900.0, 6.0));
        assert_eq!(new, area("4 4.10 0", "1000 6 1"));
    }

    #[test]
    fn a_label_says_the_value_until_escape() {
        with(&format!("{START}light at 5 1 1.5 radius 4\n"), |open| {
            let mut tool = SelectTool::new(Default::default());
            tool.select(&[3], open);
            assert!(
                tool.next_step(open)
                    .ends_with("Drag a small square to change its radius.")
            );
            let to = above(0.0, 1.0);
            act(&mut tool, open, (Action::Press, above(1.0, 1.0)), false);
            act(&mut tool, open, (Action::Drag, to), false);
            let label = (Vec3::new(0.0, 1.0, 1.5), "radius 5 m".into());
            assert_eq!(tool.label(open), Some(label));
            assert!(
                tool.next_step(open)
                    .starts_with("Let go to change radius to 5 m.")
            );
            let mut handles = Vec::new();
            tool.handles(open, &mut handles);
            assert_eq!((handles.len(), handles[0].at.x), (1, 0.0));
            let light = tool.dragged_light(open).unwrap().1;
            assert_eq!(light, "light at 5 1 1.5 radius 5");
            assert!(tool.key(Key::Escape, open, &mut Vec::new()));
            assert!(act(&mut tool, open, (Action::Release, to), false).is_empty());
            assert_eq!(tool.dragged_light(open), None);
        });
    }

    #[test]
    fn a_drag_ends_if_someone_changed_the_line() {
        let lamp = format!("{START}light at 5 1 1.5 radius 4\n");
        let mut tool = SelectTool::new(Default::default());
        let to = above(0.0, 1.0);
        with(&lamp, |open| {
            tool.select(&[3], open);
            act(&mut tool, open, (Action::Press, above(1.0, 1.0)), false);
            act(&mut tool, open, (Action::Drag, to), false);
        });
        with(&lamp.replace("radius 4", "radius 3"), |open| {
            assert!(act(&mut tool, open, (Action::Release, to), false).is_empty());
            assert!(
                tool.next_step(open)
                    .starts_with("Someone else changed this")
            );
        });
    }

    #[test]
    fn the_gizmo_comes_first_and_only_one_thing_has_such_handles() {
        // The handle is on the ring of the gizmo.
        let text =
            format!("{START}light at 5 1 1.5 radius 0.18 toward 5 1 0\nlight at 9 1 1 radius 4\n");
        with(&text, |open| {
            let mut tool = SelectTool::new(Default::default());
            let handles = |tool: &SelectTool| {
                let mut handles = Vec::new();
                tool.handles(open, &mut handles);
                handles.len()
            };
            tool.select(&[3], open);
            assert_eq!(handles(&tool), 4);
            tool.key(Key::Letter('E'), open, &mut Vec::new());
            let (from, to) = (above(4.82, 1.0), above(4.0, 1.0));
            act(&mut tool, open, (Action::Press, from), false);
            assert!(tool.gizmo(open).unwrap().1.is_some());
            tool.key(Key::Escape, open, &mut Vec::new());
            // Without the gizmo, it can be reached.
            tool.key(Key::Letter('Q'), open, &mut Vec::new());
            act(&mut tool, open, (Action::Press, from), false);
            act(&mut tool, open, (Action::Drag, to), false);
            assert_eq!(tool.label(open).unwrap().1, "radius 1 m");
            tool.select(&[3, 4], open);
            assert_eq!(handles(&tool), 0);
        });
    }

    #[test]
    fn a_click_on_a_handle_reaches_what_is_there() {
        let text = format!("{START}light at 5 1 1.5 radius 4\nbox min 0 0 0 max 2 2 1 texture a\n");
        with(&text, |open| {
            let mut tool = SelectTool::new(Default::default());
            for (at, line) in [(above(5.0, -3.0), 3), (above(1.0, 1.0), 4)] {
                tool.select(&[3], open);
                act(&mut tool, open, (Action::Press, at), false);
                assert!(act(&mut tool, open, (Action::Release, at), false).is_empty());
                assert_eq!(tool.selected(open), Some(line));
            }
        });
    }
}
