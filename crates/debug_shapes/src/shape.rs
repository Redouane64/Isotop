// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use glam::{Quat, Vec3};

/// Red, green and blue.
pub type Color = [u8; 3];

pub const WHITE: Color = [255; 3];
/// Bytes in the text of a label. Longer ones are cut.
pub const MAX_LABEL: usize = 64;

/// Something to draw in the world, in metres.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub form: Form,
    pub color: Color,
    /// Walls don't hide it. They never hide labels.
    pub in_front: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Form {
    Line {
        from: Vec3,
        to: Vec3,
    },
    /// Its edges.
    Box {
        center: Vec3,
        /// From the center to each side, along the axes of the box.
        half: Vec3,
        rotation: Quat,
    },
    Sphere {
        center: Vec3,
        radius: f32,
    },
    /// A short text with one line.
    Label {
        at: Vec3,
        text: String,
    },
}

impl Shape {
    fn new(form: Form) -> Self {
        Self {
            form,
            color: WHITE,
            in_front: false,
        }
    }

    pub fn line(from: Vec3, to: Vec3) -> Self {
        Self::new(Form::Line { from, to })
    }

    /// An upright box between two corners.
    pub fn cuboid(min: Vec3, max: Vec3) -> Self {
        Self::turned_box((min + max) / 2.0, (max - min) / 2.0, Quat::IDENTITY)
    }

    /// `half` goes from the center to each side, along the axes of the box.
    pub fn turned_box(center: Vec3, half: Vec3, rotation: Quat) -> Self {
        Self::new(Form::Box {
            center,
            half: half.abs(),
            rotation,
        })
    }

    pub fn sphere(center: Vec3, radius: f32) -> Self {
        Self::new(Form::Sphere {
            center,
            radius: radius.abs(),
        })
    }

    /// Control characters become spaces.
    pub fn label(at: Vec3, text: &str) -> Self {
        let mut text = text.replace(char::is_control, " ");
        text.truncate(text.floor_char_boundary(MAX_LABEL));
        Self::new(Form::Label { at, text })
    }

    /// White unless given.
    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Also shows it behind walls.
    pub fn in_front(mut self) -> Self {
        self.in_front = true;
        self
    }

    /// Where it is, to find the closest ones.
    pub fn place(&self) -> Vec3 {
        match self.form {
            Form::Line { from, to } => (from + to) / 2.0,
            Form::Box { center, .. } | Form::Sphere { center, .. } => center,
            Form::Label { at, .. } => at,
        }
    }

    /// Whether all its numbers are finite.
    pub fn is_finite(&self) -> bool {
        match &self.form {
            Form::Line { from, to } => from.is_finite() && to.is_finite(),
            Form::Box {
                center,
                half,
                rotation,
            } => center.is_finite() && half.is_finite() && rotation.is_finite(),
            Form::Sphere { center, radius } => center.is_finite() && radius.is_finite(),
            Form::Label { at, .. } => at.is_finite(),
        }
    }
}
