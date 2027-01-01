// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the lists of players and of servers share: rows of cells that line up.

use glam::{Vec2, vec2};
use ui::{Rect, Response, TextStyle, untrusted};

use super::{BAR, GAP, MAX_LABEL, Painter, small};
use crate::file::{Part, Table};
use crate::style::{Look, State};

/// Shows that something is so. The engine's font has it.
pub(super) const YES: &str = "×";

/// Where the rows of a list go.
pub(super) struct Grid {
    /// What is left below the last row.
    rest: Rect,
    height: f32,
    /// All rows have the same columns, so that they line up.
    widths: Vec<f32>,
    widest: usize,
}

impl Grid {
    pub(super) fn next_row(&mut self) -> Rect {
        let row = self.rest.cut_top(self.height);
        self.rest.min.y += 1.0;
        row
    }
}

impl Painter<'_> {
    pub(super) fn table_height<C>(
        &mut self,
        table: &Table<C>,
        rows: usize,
        look: &Look,
        inner: f32,
    ) -> f32 {
        let padding = 2.0 * look.padding;
        match (rows, &table.empty) {
            (0, None) => 0.0,
            (0, Some(text)) => self.text_height(text, look, inner) + padding,
            (count, _) => {
                let titles = self.titles_height(table, look);
                let row = self.line_height("", &look.text, 1.0) + padding;
                titles + count as f32 * row + (count - 1) as f32
            }
        }
    }

    fn titles_height<C>(&mut self, table: &Table<C>, look: &Look) -> f32 {
        match table.titles.is_empty() {
            true => 0.0,
            false => self.line_height("", &small(&look.text), 1.0) + look.padding,
        }
    }

    /// Draws what is above the rows, and makes room for these `cells`. The column `widest`
    /// takes what the others leave. Without any rows, it says so and returns `None`.
    pub(super) fn table<C>(
        &mut self,
        part: &Part,
        table: &Table<C>,
        rect: Rect,
        cells: &[Vec<String>],
        widest: usize,
    ) -> Option<Grid> {
        let context = self.context;
        if cells.is_empty() {
            if let Some(text) = &table.empty {
                let look = self.choosable_box(part, rect, Response::default(), false);
                let text = context.translate(text);
                self.middle_text(rect.shrink(look.padding), &text, &look.text);
            }
            return None;
        }
        let look = self.look(part, State::Normal);
        let titles: Vec<String> = table
            .titles
            .iter()
            .map(|title| untrusted(&context.translate(title), MAX_LABEL))
            .collect();
        let mut wanted = vec![0.0_f32; table.columns.len()];
        let title_style = small(&look.text);
        let texts = cells.iter().map(|cells| (cells, &look.text));
        for (texts, style) in texts.chain([(&titles, &title_style)]) {
            for (wanted, text) in wanted.iter_mut().zip(texts) {
                *wanted = wanted.max(self.ui.measure(text, style, f32::INFINITY).x);
            }
        }
        let space = rect.size().x - 2.0 * look.padding - BAR - GAP / 2.0;
        let mut grid = Grid {
            rest: rect,
            height: self.line_height("", &look.text, 1.0) + 2.0 * look.padding,
            widths: widths(&wanted, widest, space.max(1.0)),
            widest,
        };
        if !titles.is_empty() {
            let height = self.titles_height(table, &look);
            let row = grid.rest.cut_top(height);
            self.cells(row, &look, &title_style, &titles, &grid);
        }
        Some(grid)
    }

    /// Writes one row. Returns where the widest column has its text.
    pub(super) fn cells(
        &mut self,
        row: Rect,
        look: &Look,
        style: &TextStyle,
        texts: &[String],
        grid: &Grid,
    ) -> Rect {
        let height = self.line_height("", style, 1.0);
        let middle = row.place(vec2(0.0, 0.5), vec2(row.size().x, height));
        // All rows leave space for the mark of the person's own.
        let mut left = row.min.x + look.padding + BAR + GAP / 2.0;
        let mut found = middle;
        for (i, (text, width)) in texts.iter().zip(&grid.widths).enumerate() {
            let text = self.shortened(text, style, *width);
            let size = self.ui.measure(&text, style, f32::INFINITY).x;
            let cell = Rect::new(vec2(left, middle.min.y), vec2(*width, height));
            let start = match i == grid.widest {
                true => left,
                // Numbers are easier to compare when their ends line up.
                false => left + (width - size).max(0.0),
            };
            let style = super::at_start(style);
            let corner = vec2(start, middle.min.y);
            self.ui.clip(cell, |ui| {
                // Without an end on the right, it can't go on in another line.
                ui.text(Rect::new(corner, Vec2::INFINITY), &text, &style)
            });
            if i == grid.widest {
                found = Rect::new(corner, vec2(size, height));
            }
            left += width + GAP;
        }
        found
    }

    /// As much of a text from [`untrusted`] as fits on the line, and "…" if that is not all.
    pub(super) fn shortened(&mut self, text: &str, style: &TextStyle, width: f32) -> String {
        // It was measured in whole pixels.
        let mut fits = |text: &str| self.ui.measure(text, style, f32::INFINITY).x <= width + 0.5;
        if fits(text) {
            return text.into();
        }
        let inner: Vec<char> = text.chars().collect();
        let inner = &inner[1..inner.len().max(2) - 1];
        let start = |count: usize| {
            let start: String = inner[..count].iter().collect();
            untrusted(&format!("{}…", start.trim_end()), MAX_LABEL + 1)
        };
        let (mut most, mut too_many) = (0, inner.len());
        while too_many - most > 1 {
            let half = most.midpoint(too_many);
            match fits(&start(half)) {
                true => most = half,
                false => too_many = half,
            }
        }
        start(most)
    }
}

/// What a column takes. Those that want too much all get less, and the widest gets the rest.
fn widths(wanted: &[f32], widest: usize, whole: f32) -> Vec<f32> {
    let count = wanted.len() as f32;
    let space = (whole - GAP * (count - 1.0)).max(1.0);
    let others = wanted.iter().sum::<f32>() - wanted[widest];
    let left = space - wanted[widest].min(space / count);
    let share = if others > left { left / others } else { 1.0 };
    let mut widths: Vec<_> = wanted.iter().map(|wanted| wanted * share).collect();
    widths[widest] = space - others * share;
    widths
}

/// With two decimals at most, and only those that say something.
pub(super) fn number(number: f64) -> String {
    if !number.is_finite() {
        return String::new();
    }
    let rounded = match number.fract() == 0.0 {
        true => number,
        false => (number * 100.0).round() / 100.0,
    };
    // There is no -0 for a reader.
    (rounded + 0.0).to_string()
}
