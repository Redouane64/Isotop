// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Everything in a map that shines, and how much of its light reaches a point.

use crate::pieces::{self, Frame};
use crate::rays::Rays;
use crate::sheets::LIFT;
use crate::spread;
use crate::surface::Surface;
use crate::tree::Line;
use crate::workers::TOO_CROWDED;
use glam::Vec3;
use map_api::{Brush, Light, Map};
use map_visibility::{Areas, Visibility};
use std::f32::consts::PI;

/// Rays to one lamp. If the first few agree, the others are not needed.
pub const MAX_POINTS: usize = 48;
/// Larger shining faces are left to the rays that look for bounced light.
const LARGE: f32 = 4.0;
/// Shining faces are divided into panels of at most this size, or a larger one if
/// there would be too many.
const PANEL: f32 = 1.0;
const MAX_PANELS: usize = 1024;
/// Finding out what covers the lamps may be this much work, about a second. Maps
/// need less than a hundredth of it.
const MAX_WORK: u64 = 100_000_000;
/// Light that is weaker than this is left out.
const FAINT: f32 = 0.004;
/// How far the light of the sun spreads, as in hazy air.
const SUN_SIZE: f32 = 0.015;
/// Further than anything in a map.
pub const FAR: f32 = 4000.0;

pub struct Lamp {
    kind: Kind,
    color: Vec3,
    /// A ball around everything that it reaches.
    middle: Vec3,
    reach: f32,
    /// Where on the lamp its light starts. For the sun, directions to it.
    points: Vec<Vec3>,
    /// The areas that can see it. `None` for all of them.
    pub seen: Option<Areas>,
    /// Who can change it, as a position in `Map::switched`.
    pub switched: Option<usize>,
}

enum Kind {
    Light(Light),
    Sun,
    Panel {
        normal: Vec3,
        area: f32,
        /// From its middle to its furthest corner.
        size: f32,
    },
}

/// The shape and the face of each face that is a lamp.
type Shining = Vec<(usize, usize)>;

/// Of a map with these shapes that stop light. The second list says which faces
/// are lamps themselves, by shape and face. Fails if too many shapes are close to
/// the lamps.
pub fn all(
    map: &Map,
    solid: &Rays,
    surfaces: &dyn Fn(usize) -> Surface,
) -> Result<(Vec<Lamp>, Shining), &'static str> {
    let mut work = 0;
    let mut lamps: Vec<Lamp> = Vec::new();
    lamps.extend(map.sun.map(|sun| {
        let away = -sun.direction;
        let points = spread::in_ball().map(|p| (away + p * SUN_SIZE).normalize());
        Lamp {
            kind: Kind::Sun,
            color: sun.color,
            middle: Vec3::ZERO,
            reach: f32::INFINITY,
            points: points.take(MAX_POINTS).collect(),
            seen: None,
            switched: None,
        }
    }));
    let is_lit = |light: &&Light| light.color != Vec3::ZERO;
    let entities = map.switched();
    let switched = |entity: usize| entities.binary_search(&entity).ok();
    for light in map.lights.iter().filter(is_lit) {
        lamps.push(Lamp {
            switched: light.entity.and_then(switched),
            ..Lamp::new(light, solid, &mut work)
        });
        if work > MAX_WORK {
            return Err(TOO_CROWDED);
        }
    }
    let mut faces = Vec::new();
    // The shapes of whoever can change a light belong to the lamp.
    let still = map.brushes.iter().map(|brush| (brush, None));
    let moving = map.movers.iter().flat_map(|mover| {
        let entity = Some(mover.entity);
        mover.brushes.iter().map(move |brush| (brush, entity))
    });
    let all: Vec<(&Brush, Option<usize>)> = still.chain(moving).collect();
    for (i, &(brush, entity)) in all.iter().enumerate() {
        let switched = entity.and_then(switched);
        if brush.unseen || entity.is_some() && switched.is_none() {
            continue;
        }
        for (j, face) in brush.faces().iter().enumerate() {
            let shine = surfaces(face.paint.texture).shine();
            let area = pieces::area(face.corners(), face.plane.normal);
            if shine != Vec3::ZERO
                && (area <= LARGE || switched.is_some())
                && faces.len() < MAX_PANELS
                && !is_buried(brush, j, solid, &mut work)
            {
                faces.push((i, j, shine, switched));
            }
            if work > MAX_WORK {
                return Err(TOO_CROWDED);
            }
        }
    }
    let mut size = PANEL;
    // Faces are never joined, so there are at least as many as these.
    let is_large = faces.iter().any(|(.., switched)| switched.is_some());
    let is_enough = |size: f32| size > 2.0 * LARGE && !is_large;
    // At least as many as the area needs, which can be far too many to try.
    let areas = faces.iter().map(|&(i, j, ..)| {
        let face = &all[i].0.faces()[j];
        pieces::area(face.corners(), face.plane.normal)
    });
    let area: f32 = areas.sum();
    while area / (size * size) > MAX_PANELS as f32 && !is_enough(size) {
        size *= 1.5;
    }
    let panels = loop {
        let panels: Vec<Lamp> = faces
            .iter()
            .flat_map(|&(i, j, shine, switched)| {
                let panels = panels(all[i].0, j, shine, size).into_iter();
                panels.map(move |panel| Lamp { switched, ..panel })
            })
            .collect();
        if panels.len() <= MAX_PANELS || is_enough(size) {
            break panels;
        }
        size *= 1.5;
    };
    lamps.extend(panels);
    let shining = faces.into_iter().map(|(i, j, ..)| (i, j)).collect();
    Ok((lamps, shining))
}

/// Whether other shapes cover a face, such as the back of a lamp on a wall. It
/// lights up nothing.
fn is_buried(brush: &Brush, face: usize, solid: &Rays, work: &mut u64) -> bool {
    // Choosing the points takes a while too.
    *work += MAX_POINTS as u64;
    let panel = panels(brush, face, Vec3::ONE, f32::INFINITY);
    let mut points = panel.iter().flat_map(|panel| &panel.points);
    points.all(|&point| solid.has(point, work))
}

/// Points in a lamp that are not inside or behind a shape.
fn ball(light: &Light, solid: &Rays, work: &mut u64) -> Vec<Vec3> {
    let points = spread::in_ball().map(|p| light.position + p * light.size);
    let mut points: Vec<Vec3> = points.take(MAX_POINTS).collect();
    points.retain(|&p| !solid.is_blocked(light.position, p, work));
    if points.is_empty() {
        points.push(light.position);
    }
    points
}

fn panels(brush: &Brush, face: usize, shine: Vec3, size: f32) -> Vec<Lamp> {
    let face = &brush.faces()[face];
    let normal = face.plane.normal;
    let frame = Frame::new(normal);
    // All panels of a face together are this bright.
    let bright = shine.max_element() * pieces::area(face.corners(), normal);
    let reach = (bright / (PI * FAINT)).sqrt().min(FAR);
    let parts = pieces::tiles(face.corners().to_vec(), &frame, size);
    let panel = |corners: Vec<Vec3>| {
        let area = pieces::area(&corners, normal);
        let middle = corners.iter().sum::<Vec3>() / corners.len() as f32;
        let size = corners.iter().map(|c| c.distance(middle));
        let size = size.fold(0.0, f32::max);
        // Points between the corners, evenly by area.
        let mut triangles = Vec::new();
        let mut before = 0.0;
        for i in 2..corners.len() {
            let triangle = [corners[0], corners[i - 1], corners[i]];
            before += pieces::area(&triangle, normal) / area;
            triangles.push((before, triangle));
        }
        let points = spread::in_square()
            .zip(spread::in_ball())
            .map(|(p, other)| {
                let which = triangles.partition_point(|(end, _)| *end < other.x / 2.0 + 0.5);
                let [a, b, c] = triangles[which.min(triangles.len() - 1)].1;
                let (x, y) = if p.x + p.y > 1.0 {
                    (1.0 - p.x, 1.0 - p.y)
                } else {
                    (p.x, p.y)
                };
                a + (b - a) * x + (c - a) * y + normal * 0.01
            });
        Lamp {
            color: shine,
            middle,
            reach,
            points: points.take(MAX_POINTS).collect(),
            seen: None,
            switched: None,
            kind: Kind::Panel { normal, area, size },
        }
    };
    parts.into_iter().map(panel).collect()
}

impl Lamp {
    pub fn new(light: &Light, solid: &Rays, work: &mut u64) -> Self {
        Self {
            kind: Kind::Light(*light),
            color: light.color,
            middle: light.position,
            reach: light.radius,
            points: ball(light, solid, work),
            seen: None,
            switched: None,
        }
    }

    /// Finds the areas that can see any of its points.
    pub fn look(&mut self, visibility: &Visibility) {
        if let Kind::Sun = self.kind {
            return;
        }
        let areas = self.points.iter().map(|&point| visibility.area(point));
        let areas: Option<Vec<usize>> = areas.collect();
        self.seen = areas.map(|mut areas| {
            areas.dedup();
            let seen = areas.into_iter().map(|area| *visibility.visible(area));
            seen.fold(Areas::default(), |all, seen| all.or(&seen))
        });
    }

    pub fn is_sun(&self) -> bool {
        matches!(self.kind, Kind::Sun)
    }

    /// Whether anything in these areas can see it.
    pub fn is_seen(&self, areas: &Areas) -> bool {
        self.seen.is_none_or(|seen| seen.overlaps(areas))
    }

    /// Whether any light may reach a place, whatever is in between.
    pub fn reaches(&self, place: Vec3) -> bool {
        self.middle.distance(place) < self.reach
    }

    /// The same for a box.
    pub fn may_reach_box(&self, min: Vec3, max: Vec3) -> bool {
        self.middle.distance(self.middle.clamp(min, max)) < self.reach
    }

    /// Whether any light may reach a flat shape in a box. The shape is in the
    /// plane with this normal and distance.
    pub fn may_reach(&self, min: Vec3, max: Vec3, normal: Vec3, distance: f32) -> bool {
        match self.kind {
            Kind::Sun => normal.dot(self.points[0]) > -2.0 * SUN_SIZE,
            _ => {
                let near = self.middle.distance(self.middle.clamp(min, max));
                let height = normal.dot(self.middle) - distance;
                near < self.reach && height > -self.size()
            }
        }
    }

    /// Whether its light may go through a box on the way to another one. Both are given by
    /// their lowest and highest corner.
    pub fn may_pass(&self, through: (Vec3, Vec3), to: (Vec3, Vec3)) -> bool {
        let (middle, half) = ((to.0 + to.1) / 2.0, (to.1 - to.0) / 2.0);
        let (from, size) = match self.kind {
            Kind::Sun => {
                let far = middle.distance(through.0).max(middle.distance(through.1));
                (middle + self.points[0] * FAR, 2.0 * SUN_SIZE * far)
            }
            _ => (self.middle, self.size()),
        };
        let room = half.max(Vec3::splat(size)) + LIFT;
        let line = Line::new(middle, from - middle);
        let (enter, leave) = line.cross(through.0 - room, through.1 + room);
        enter <= leave && leave >= 0.0 && enter <= 1.0
    }

    fn size(&self) -> f32 {
        match self.kind {
            Kind::Light(light) => light.size,
            Kind::Sun => 0.0,
            Kind::Panel { size, .. } => size,
        }
    }

    /// Whether a place is so close that single points of the lamp would show.
    pub fn is_close(&self, place: Vec3) -> bool {
        self.middle.distance(place) < 4.0 * self.size()
    }

    pub fn count(&self) -> usize {
        self.points.len()
    }

    /// The light from one of its points at a place, and where to look for what is
    /// in between. `None` if there is none anyway.
    pub fn at(&self, place: Vec3, normal: Vec3, point: usize) -> Option<(Vec3, Vec3)> {
        let point = self.points[point];
        if let Kind::Sun = self.kind {
            let facing = normal.dot(point);
            return (facing > 0.0).then(|| (self.color * facing, place + point * FAR));
        }
        let way = point - place;
        let distance = way.length().max(0.001);
        let facing = normal.dot(way) / distance;
        let from_middle = self.middle.distance(place) / self.reach;
        if facing <= 0.0 || from_middle >= 1.0 {
            return None;
        }
        // Ends at zero, without a visible edge.
        let square = from_middle * from_middle;
        let left = 1.0 - square * square;
        let strength = facing * left * left;
        let strength = match &self.kind {
            Kind::Sun => unreachable!("handled above"),
            Kind::Light(light) => {
                // Halves at a fifth of the radius, and falls with the square of the
                // distance from there on.
                let share = distance / light.radius;
                strength / (1.0 + 25.0 * share * share) * in_cone(light, place)
            }
            Kind::Panel { normal, area, size } => {
                let sent = -normal.dot(way) / distance;
                // The second part keeps single points from standing out.
                strength * sent * area / (PI * distance * distance + size * size / 16.0)
            }
        };
        (strength > 0.0).then(|| (self.color * strength, point))
    }
}

/// The share of a light that its cone lets through to a place.
fn in_cone(light: &Light, place: Vec3) -> f32 {
    let Some(cone) = light.cone else {
        return 1.0;
    };
    let way = (place - light.position).normalize_or_zero();
    let inside = (cone.direction.dot(way) - cone.edge) / (cone.full - cone.edge);
    let inside = inside.clamp(0.0, 1.0);
    inside * inside * (3.0 - 2.0 * inside)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write;

    /// The boxes around diagonal walls overlap, so every ray is compared with all
    /// of the walls.
    #[test]
    fn lamps_among_too_many_shapes_are_refused() {
        let mut walls = String::from("isotope-map 1\nspawn at 0 0 0\n");
        for i in 0..4000 {
            let y = i as f32 * 0.001;
            let (low, high) = (y - 0.01, y + 0.01);
            writeln!(
                walls,
                "box min -50 {low} -50 max 50 {high} 50 texture wall turn 45"
            )
            .unwrap();
        }
        let find = |text: &str| {
            let map = map_text::parse(text.as_bytes()).unwrap();
            let surface = |texture: usize| Surface {
                light: f32::from(map.textures[texture] == "lamp"),
                ..Surface::default()
            };
            all(&map, &Rays::new(&map.brushes), &surface).map(|(lamps, _)| lamps.len())
        };
        let light = "light at 20 -20 0 color 1 1 1 radius 5\n";
        let lamp = "box min 20 -20 0 max 20.1 -19.9 0.1 texture lamp\n";
        assert_eq!(find(&(walls.clone() + light)), Ok(1));
        assert_eq!(find(&(walls.clone() + lamp)), Ok(6));
        assert_eq!(
            find(&(walls.clone() + &light.repeat(200))),
            Err(TOO_CROWDED)
        );
        // None of them counts, because something covers them.
        walls += "box min 19 -21 -1 max 21 -19 1 texture wall\n";
        assert_eq!(find(&(walls.clone() + lamp)), Ok(0));
        assert_eq!(find(&(walls + &lamp.repeat(4000))), Err(TOO_CROWDED));
    }
}
