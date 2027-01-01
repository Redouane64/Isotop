// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The list of players. Their names and values come from strangers, so they are never
//! translated, and each stays in its own place on a single line.

use glam::vec2;
use ui::{Rect, Response, untrusted};
use world::{ListedPlayer, Value};

use super::table::{YES, number};
use super::{BAR, MAX_LABEL, Painter, is_enabled};
use crate::Did;
use crate::file::{Column, Part, Players};
use crate::style::Look;

impl Painter<'_> {
    pub(super) fn players_height(&mut self, players: &Players, look: &Look, inner: f32) -> f32 {
        let count = self.context.players().len();
        self.table_height(&players.table, count, look, inner)
    }

    pub(super) fn players(&mut self, part: &Part, players: &Players, rect: Rect, id: &str) {
        let columns = &players.table.columns;
        let rows = sorted(self.context.players(), &players.sort);
        let cells: Vec<Vec<String>> = rows
            .iter()
            .map(|player| columns.iter().map(|column| cell(player, column)).collect())
            .collect();
        // The name takes what the others leave.
        let is_name = |column: &Column| *column == Column::Name;
        let widest = columns.iter().position(is_name).unwrap_or(0);
        let Some(mut grid) = self.table(part, &players.table, rect, &cells, widest) else {
            return;
        };
        for (player, cells) in rows.into_iter().zip(&cells) {
            let row = grid.next_row();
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
            let name = self.cells(row, &look, &look.text, cells, &grid);
            if player.is_muted {
                // A line through the name, which needs neither colors nor a language.
                let size = vec2(name.size().x.max(look.text.size), 2.0);
                let line = name.place(vec2(0.0, 0.5), size);
                self.ui.fill(line, look.text.color);
            }
        }
    }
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
