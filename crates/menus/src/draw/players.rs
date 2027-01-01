// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The list of players. Their names and values come from strangers, so they are never
//! translated, and each stays in its own place on a single line.

use glam::{Vec2, vec2};
use ui::{Rect, Response, TextStyle, untrusted};
use world::{ListedPlayer, Value};

use super::{BAR, GAP, MAX_LABEL, Painter, is_enabled, small};
use crate::Did;
use crate::file::{Column, Part, Players};
use crate::style::{Look, State};

/// Shows that something is so. The engine's font has it.
const YES: &str = "×";

impl Painter<'_> {
    pub(super) fn players_height(&mut self, players: &Players, look: &Look, inner: f32) -> f32 {
        let padding = 2.0 * look.padding;
        match (self.context.players().len(), &players.empty) {
            (0, None) => 0.0,
            (0, Some(text)) => self.text_height(text, look, inner) + padding,
            (count, _) => {
                let titles = self.titles_height(players, look);
                let row = self.line_height("", &look.text, 1.0) + padding;
                titles + count as f32 * row + (count - 1) as f32
            }
        }
    }

    fn titles_height(&mut self, players: &Players, look: &Look) -> f32 {
        match players.titles.is_empty() {
            true => 0.0,
            false => self.line_height("", &small(&look.text), 1.0) + look.padding,
        }
    }

    pub(super) fn players(&mut self, part: &Part, players: &Players, rect: Rect, id: &str) {
        let context = self.context;
        if context.players().is_empty() {
            if let Some(text) = &players.empty {
                let look = self.choosable_box(part, rect, Response::default(), false);
                let text = context.translate(text);
                self.middle_text(rect.shrink(look.padding), &text, &look.text);
            }
            return;
        }
        let look = self.look(part, State::Normal);
        let height = self.line_height("", &look.text, 1.0) + 2.0 * look.padding;
        let titles: Vec<String> = players
            .titles
            .iter()
            .map(|title| untrusted(&context.translate(title), MAX_LABEL))
            .collect();
        let rows: Vec<(&ListedPlayer, Vec<String>)> = sorted(context.players(), &players.sort)
            .into_iter()
            .map(|player| {
                let cells = players.columns.iter().map(|column| cell(player, column));
                (player, cells.collect())
            })
            .collect();

        // All rows have the same columns, so that they line up.
        let mut wanted = vec![0.0_f32; players.columns.len()];
        let title_style = small(&look.text);
        let texts = rows.iter().map(|(_, cells)| (cells, &look.text));
        for (texts, style) in texts.chain([(&titles, &title_style)]) {
            for (wanted, text) in wanted.iter_mut().zip(texts) {
                *wanted = wanted.max(self.ui.measure(text, style, f32::INFINITY).x);
            }
        }
        // The name takes what the others leave.
        let is_name = |column: &Column| *column == Column::Name;
        let widest = players.columns.iter().position(is_name).unwrap_or(0);
        let space = rect.size().x - 2.0 * look.padding - BAR - GAP / 2.0;
        let widths = widths(&wanted, widest, space.max(1.0));

        let mut rest = rect;
        if !titles.is_empty() {
            let height = self.titles_height(players, &look);
            let row = rest.cut_top(height);
            self.cells(row, &look, &title_style, &titles, &widths, widest);
        }
        for (player, cells) in rows {
            let row = rest.cut_top(height);
            rest.min.y += 1.0;
            let look = match players.mutes && !player.is_you {
                true => {
                    // By number, so that the focus stays on them when the order changes.
                    let id = format!("{id} {}", player.number);
                    let is_enabled = is_enabled(part, self.context);
                    let (response, look) = self.choosable(part, row, &id, is_enabled);
                    if response.is_chosen {
                        self.chose = true;
                        self.did.push(Did::Muted {
                            player: player.number,
                            is_muted: !player.is_muted,
                        });
                    }
                    look
                }
                false => self.choosable_box(part, row, Response::default(), true),
            };
            if player.is_you {
                let bar = vec2(BAR, (row.size().y - 2.0 * look.padding).max(1.0));
                let place = Rect::new(row.min + look.padding, bar);
                self.ui.fill(place, look.text.color);
            }
            let name = self.cells(row, &look, &look.text, &cells, &widths, widest);
            if player.is_muted {
                // A line through the name, which needs neither colors nor a language.
                let size = vec2(name.size().x.max(look.text.size), 2.0);
                let line = name.place(vec2(0.0, 0.5), size);
                self.ui.fill(line, look.text.color);
            }
        }
    }

    /// Writes one row. Returns where the widest column has its text.
    fn cells(
        &mut self,
        row: Rect,
        look: &Look,
        style: &TextStyle,
        texts: &[String],
        widths: &[f32],
        widest: usize,
    ) -> Rect {
        let height = self.line_height("", style, 1.0);
        let middle = row.place(vec2(0.0, 0.5), vec2(row.size().x, height));
        // All rows leave space for the mark of the person's own.
        let mut left = row.min.x + look.padding + BAR + GAP / 2.0;
        let mut found = middle;
        for (i, (text, width)) in texts.iter().zip(widths).enumerate() {
            let text = self.shortened(text, style, *width);
            let size = self.ui.measure(&text, style, f32::INFINITY).x;
            let cell = Rect::new(vec2(left, middle.min.y), vec2(*width, height));
            let start = match i == widest {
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
            if i == widest {
                found = Rect::new(corner, vec2(size, height));
            }
            left += width + GAP;
        }
        found
    }

    /// As much of a text from [`untrusted`] as fits on the line, and "…" if that is not all.
    fn shortened(&mut self, text: &str, style: &TextStyle, width: f32) -> String {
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

/// The highest number first, those without one last, and then by name.
fn sorted<'a>(players: &'a [ListedPlayer], sort: &Option<Column>) -> Vec<&'a ListedPlayer> {
    let Some(column) = sort else {
        return players.iter().collect();
    };
    let number = |player: &ListedPlayer| match column {
        Column::Name => None,
        Column::Delay => player.delay.map(f64::from),
        Column::Own(name) => match player.columns.get(name)? {
            Value::Number(number) => Some(*number),
            Value::Bool(is_so) => Some(f64::from(u8::from(*is_so))),
            _ => None,
        },
    };
    let mut keyed: Vec<_> = players
        .iter()
        .map(|player| {
            let number = number(player).filter(|number| number.is_finite());
            // Without the -0 that would come after 0.
            let number = number.map_or(f64::NEG_INFINITY, |number| number + 0.0);
            (number, player.name.as_str().to_lowercase(), player)
        })
        .collect();
    keyed.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    keyed.into_iter().map(|(.., player)| player).collect()
}

fn cell(player: &ListedPlayer, column: &Column) -> String {
    let text = match column {
        Column::Name => player.name.as_str().into(),
        Column::Delay => match player.delay {
            Some(delay) => number(f64::from(delay * 1000.0).round().max(0.0)),
            None => String::new(),
        },
        Column::Own(name) => match player.columns.get(name) {
            Some(Value::Bool(true)) => YES.into(),
            Some(Value::Number(value)) => number(*value),
            Some(Value::Text(text)) => text.clone(),
            _ => String::new(),
        },
    };
    untrusted(&text, MAX_LABEL)
}

/// With two decimals at most, and only those that say something.
fn number(number: f64) -> String {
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
