// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the tool for boxes makes of the box that people drag.

use crate::aim::box_edges;
use crate::line::{number, shape_line};
use editor_api::Icon;
use glam::{Vec2, Vec3};
use map_api::MAX_COORDINATE;
use std::f32::consts::{PI, TAU};

/// Of a cylinder.
const SIDES: usize = 16;
/// Of an arch, as the map format has it unless given.
const ARCH_SIDES: usize = 12;
/// No part of an arch may be thinner, in metres.
const THINNEST: f32 = 0.001;
/// How many times as long as high a ramp can be, or the other way round. The map format
/// takes an even smaller slope for a flat side.
const STEEPEST: f32 = 500.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Box,
    Ramp,
    Cylinder,
    Arch,
}

/// The box that people drag.
pub struct Dragged {
    pub min: Vec3,
    pub max: Vec3,
    /// Across the surface that it is on.
    pub axis: usize,
    /// Whether it is below that surface.
    pub hangs: bool,
    /// From the first corner to the other.
    pub way: Vec3,
}

/// Which way a ramp goes.
struct Slope {
    axis: usize,
    /// Whether it is thick at the end with the higher coordinate.
    is_up: bool,
    /// On a ceiling, it gets lower instead of higher.
    drops: bool,
}

impl Form {
    pub const ALL: [Self; 4] = [Self::Box, Self::Ramp, Self::Cylinder, Self::Arch];

    pub fn icon(self) -> Icon {
        match self {
            Self::Box => Icon::Box,
            Self::Ramp => Icon::Ramp,
            Self::Cylinder => Icon::Cylinder,
            Self::Arch => Icon::Arch,
        }
    }

    /// Of its button.
    pub fn title(self) -> &'static str {
        match self {
            Self::Box => "Box",
            Self::Ramp => "Ramp",
            Self::Cylinder => "Cylinder",
            Self::Arch => "Arch",
        }
    }

    /// For screen readers. The tool is called Box too.
    pub fn spoken(self) -> &'static str {
        match self {
            Self::Box => "Box shape",
            _ => self.title(),
        }
    }

    /// In a sentence.
    pub fn name(self) -> &'static str {
        match self {
            Self::Box => "box",
            Self::Ramp => "ramp",
            Self::Cylinder => "cylinder",
            Self::Arch => "arch",
        }
    }

    /// The tooltip of its button.
    pub fn about(self) -> &'static str {
        match self {
            Self::Box => "Draws boxes, such as floors and walls",
            Self::Ramp => {
                "Draws ramps. They rise the way you drag, along the longer side. On a wall and in \
                 the views from the side, the slope goes from corner to corner as you drag."
            }
            Self::Cylinder => {
                "Draws pillars and pipes. They stand out from the surface that you start on."
            }
            Self::Arch => {
                "Draws arches to walk through. On the ground, the way through is along the \
                 shorter side. On a wall, it goes into the wall."
            }
        }
    }

    /// The tooltip of the tool.
    pub fn hint(self) -> &'static str {
        match self {
            Self::Box => {
                "Makes a box. Hold the left mouse button on one corner, drag to the opposite one, \
                 and let go."
            }
            Self::Ramp => {
                "Makes a ramp. Hold the left mouse button on one corner at its low end, drag to \
                 the opposite one, and let go."
            }
            Self::Cylinder => {
                "Makes a cylinder. Hold the left mouse button on one corner of the box around it, \
                 drag to the opposite one, and let go."
            }
            Self::Arch => {
                "Makes an arch. Hold the left mouse button on one corner of the box around it, \
                 drag to the opposite one, and let go."
            }
        }
    }

    /// The line of the map, or why there can be none.
    pub fn line(self, dragged: &Dragged, grid: f32, texture: &str) -> Result<String, &'static str> {
        let Dragged { min, max, axis, .. } = *dragged;
        let line = |kind, min| shape_line(kind, min, max, texture);
        let along = |axis| match axis {
            0 => "  along x",
            1 => "  along y",
            _ => "",
        };
        Ok(match self {
            Self::Box => line("box", min),
            Self::Ramp => {
                let slope = dragged.slope();
                let (length, height) = ((max - min)[slope.axis], max.z - min.z);
                if length.max(height) > STEEPEST * length.min(height) {
                    return Err("Too flat or too steep for a ramp. Make it shorter or longer.");
                }
                let verb = if slope.drops { "drops" } else { "rises" };
                let sign = if slope.is_up { '+' } else { '-' };
                let name = ["x", "y"][slope.axis];
                format!("{}  {verb} {sign}{name}", line("wedge", min))
            }
            Self::Cylinder => format!("{}{}  sides {SIDES}", line("cylinder", min), along(axis)),
            Self::Arch => {
                let half = dragged.arch_half();
                let thickness = thickness(half, grid);
                if thinnest(half, thickness) < THINNEST {
                    return Err("Too narrow or too flat for an arch. Make it wider or higher.");
                }
                // The box is that of a whole ring, whose lower half is not there.
                let low = min.with_z(2.0 * min.z - max.z);
                if low.z < -MAX_COORDINATE {
                    return Err("Too close to the lower end of the map for an arch.");
                }
                let along = along(dragged.passage());
                let thickness = number(f64::from(thickness));
                let line = line("arch", low);
                format!("{line}{along}  from 0 to 180  thickness {thickness}")
            }
        })
    }

    /// What to draw while people drag.
    pub fn outline(self, dragged: &Dragged, grid: f32) -> Vec<[Vec3; 2]> {
        let (min, max) = (dragged.min, dragged.max);
        let edges = box_edges((min, max));
        let (middle, half) = ((min + max) / 2.0, (max - min) / 2.0);
        match self {
            Self::Box => edges.collect(),
            Self::Ramp => {
                let slope = dragged.slope();
                let (base, top) = match slope.drops {
                    true => (max.z, min.z),
                    false => (min.z, max.z),
                };
                let thin = if slope.is_up { min } else { max }[slope.axis];
                // The edge at the thin end is on the base.
                let place = |p: Vec3| match p[slope.axis] == thin && p.z == top {
                    true => p.with_z(base),
                    false => p,
                };
                let edges = edges.map(|ends| ends.map(place));
                edges.filter(|[a, b]| a != b).collect()
            }
            Self::Cylinder => {
                let axis = dragged.axis;
                let (right, up) = ((axis + 1) % 3, (axis + 2) % 3);
                let axes = [Vec3::AXES[right], Vec3::AXES[up]];
                let size = Vec2::new(half[right], half[up]);
                let ends = [min, max].map(|end| on_axis(middle, axis, end));
                let rings = ends.map(|end| curve(end, axes, size, TAU, SIDES));
                edges.chain(rings.into_iter().flatten()).collect()
            }
            Self::Arch => {
                let axis = dragged.passage();
                let axes = [Vec3::AXES[1 - axis], Vec3::Z];
                let size = dragged.arch_half();
                let inner = (size - thickness(size, grid)).max(Vec2::ZERO);
                let ends = [min, max].map(|end| on_axis(middle.with_z(min.z), axis, end));
                let curves = ends.into_iter().flat_map(|end| {
                    [size, inner].map(|size| curve(end, axes, size, PI, ARCH_SIDES))
                });
                edges.chain(curves.flatten()).collect()
            }
        }
    }
}

impl Dragged {
    fn slope(&self) -> Slope {
        let way = self.way;
        if self.axis == 2 {
            let axis = usize::from(way.y.abs() > way.x.abs());
            let (is_up, drops) = (way[axis] > 0.0, self.hangs);
            return Slope { axis, is_up, drops };
        }
        // From corner to corner, as it was drawn.
        let axis = 1 - self.axis;
        Slope {
            axis,
            is_up: (way[axis] > 0.0) == (way.z > 0.0),
            drops: false,
        }
    }

    /// The axis along which people walk through an arch.
    fn passage(&self) -> usize {
        let size = self.max - self.min;
        match self.axis {
            2 => usize::from(size.y < size.x),
            axis => axis,
        }
    }

    /// From the middle of an arch at the ground to its side and to its top.
    fn arch_half(&self) -> Vec2 {
        let size = self.max - self.min;
        Vec2::new(size[1 - self.passage()] / 2.0, size.z)
    }
}

/// A quarter of the way to the middle, on the grid if that is not too small.
fn thickness(half: Vec2, grid: f32) -> f32 {
    let quarter = half.min_element() / 4.0;
    let steps = (quarter / grid + 1e-3).floor();
    if steps > 0.0 { steps * grid } else { quarter }
}

/// How thin the parts of an arch get at the ground and at the top, where a flat or
/// narrow one is the thinnest.
fn thinnest(half: Vec2, thickness: f32) -> f32 {
    let (sin, cos) = (PI / ARCH_SIDES as f32).sin_cos();
    let at = |a: f32, b: f32| thickness * b * sin / (a * (1.0 - cos)).hypot(b * sin);
    at(half.x, half.y).min(at(half.y, half.x))
}

/// The point, moved along an axis to where `end` is.
fn on_axis(mut point: Vec3, axis: usize, end: Vec3) -> Vec3 {
    point[axis] = end[axis];
    point
}

/// A part of an ellipse, from the first axis towards the second.
fn curve(
    middle: Vec3,
    [right, up]: [Vec3; 2],
    half: Vec2,
    sweep: f32,
    sides: usize,
) -> impl Iterator<Item = [Vec3; 2]> {
    let place = move |k: usize| {
        let (sin, cos) = (sweep * k as f32 / sides as f32).sin_cos();
        middle + right * half.x * cos + up * half.y * sin
    };
    (0..sides).map(move |k| [place(k), place(k + 1)])
}
