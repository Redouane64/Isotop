// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the performance view and the network view have in common: a dark box on the left
//! with a graph and a table below it.

use glam::{Vec2, vec2};
use ui::{Align, Color, Rect, TextStyle, Ui};

/// People with color blindness can tell neighbors apart too.
pub const COLORS: [Color; 6] = [
    [57, 135, 229, 255],
    [217, 89, 38, 255],
    [25, 158, 112, 255],
    [201, 133, 0, 255],
    [213, 81, 129, 255],
    [0, 131, 0, 255],
];
const BACK: Color = [16, 18, 22, 225];
pub const PALE: Color = [180, 182, 188, 255];
pub const WHITE: Color = [255; 4];

const WIDTH: f32 = 420.0;
/// Of the screen, so that its middle stays free.
const WIDEST: f32 = 0.4;
pub const PADDING: f32 = 8.0;
pub const GRAPH_HEIGHT: f32 = 100.0;
/// To the left of the graph.
pub const LABELS: f32 = 44.0;
pub const ROW: f32 = 16.0;
const COLUMN: f32 = 56.0;

pub struct Panel<'a> {
    pub ui: &'a mut Ui,
    /// What is still free.
    pub area: Rect,
}

impl<'a> Panel<'a> {
    /// Below `top`, on the left. The height includes the [`PADDING`] above and below.
    pub fn new(ui: &'a mut Ui, screen: Rect, top: f32, height: f32) -> Self {
        let size = vec2(Self::width(screen) + 2.0 * PADDING, height);
        let area = Rect::new(vec2(screen.min.x + 8.0, top), size);
        ui.fill(area, BACK);
        Self {
            ui,
            area: area.shrink(PADDING),
        }
    }

    /// Of what is inside.
    pub fn width(screen: Rect) -> f32 {
        WIDTH.min(screen.size().x * WIDEST) - 2.0 * PADDING
    }

    /// A line of the table. Empty values at the start leave room for the name.
    pub fn row(&mut self, color: Option<Color>, name: &str, values: [&str; 2], letters: Color) {
        let row = self.area.cut_top(ROW);
        if let Some(color) = color {
            let at = row.min + vec2(0.0, 3.0);
            self.ui.fill(Rect::new(at, Vec2::splat(9.0)), color);
        }
        let mut place = row;
        place.min.x += 15.0;
        for (i, value) in values.iter().rev().enumerate() {
            if value.is_empty() {
                continue;
            }
            let right = row.max.x - COLUMN * i as f32;
            let style = style(letters, Align::End);
            let width = self.ui.measure(value, &style, f32::INFINITY).x.ceil();
            place.max.x = place.max.x.min(right - COLUMN.max(width + 8.0));
            let at = vec2(right - width - 1.0, row.min.y);
            self.ui
                .text(Rect::new(at, vec2(width + 1.0, ROW)), value, &style);
        }
        self.ui.clip(place, |ui| {
            // On one line, however long it is.
            let line = Rect::new(place.min, vec2(1000.0, ROW));
            ui.text(line, name, &style(letters, Align::Start));
        });
    }

    /// How many lines are left out, if any.
    pub fn more(&mut self, count: usize) {
        if count > 0 {
            self.row(None, &format!("and {count} more"), [""; 2], PALE);
        }
    }
}

/// A line across the graph, with its value to the left.
pub fn level(ui: &mut Ui, area: Rect, y: f32, label: &str, is_bright: bool) {
    let left = area.min.x + LABELS;
    let line = Rect::new(vec2(left, y), vec2(area.max.x - left, 1.0));
    ui.fill(line, [255, 255, 255, if is_bright { 200 } else { 50 }]);
    let place = Rect::new(vec2(area.min.x, y - 1.0), vec2(LABELS - 6.0, ROW));
    let small = TextStyle {
        size: 10.0,
        ..style(PALE, Align::End)
    };
    ui.text(place, label, &small);
}

pub fn style(color: Color, align: Align) -> TextStyle {
    TextStyle {
        size: 12.0,
        color,
        align,
        face: ui::Face::NORMAL,
    }
}

/// The first ones, and how many are left out. A line that says so has room too.
pub fn fitting<T>(all: &[T], rows: usize) -> (&[T], usize) {
    let shown = match all.len() <= rows {
        true => all.len(),
        false => rows.saturating_sub(1),
    };
    (&all[..shown], all.len() - shown)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lists_say_how_much_is_missing() {
        let all = [1, 2, 3, 4, 5, 6, 7, 8];
        assert_eq!(fitting(&all, 8), (&all[..], 0));
        assert_eq!(fitting(&all, 7), (&all[..6], 2));
        assert_eq!(fitting(&all, 0), (&all[..0], 8));
    }
}
