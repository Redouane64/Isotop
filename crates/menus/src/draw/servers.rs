// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The list of servers. Their names, games and maps come from strangers, so they are never
//! translated, and each stays in its own place on a single line.

use requests::Request;
use ui::{Rect, untrusted};

use super::table::{YES, number};
use super::{MAX_LABEL, Painter, is_enabled};
use crate::file::{Part, ServerColumn, Servers, Shown};
use crate::style::Look;
use crate::{Context, Did, Server};

impl Painter<'_> {
    pub(super) fn servers_height(&mut self, servers: &Servers, look: &Look, inner: f32) -> f32 {
        let count = listed(servers, self.context).count();
        self.table_height(&servers.table, count, look, inner)
    }

    pub(super) fn servers(&mut self, part: &Part, servers: &Servers, rect: Rect, id: &str) {
        let context = self.context;
        let columns = &servers.table.columns;
        let rows: Vec<_> = listed(servers, context).collect();
        let cells: Vec<Vec<String>> = rows
            .iter()
            .map(|server| {
                let cells = columns.iter().map(|column| cell(server, *column, context));
                cells.collect()
            })
            .collect();
        // What tells servers apart takes what the others leave.
        let place = |wanted| columns.iter().position(|column| *column == wanted);
        let widest = place(ServerColumn::Name).or_else(|| place(ServerColumn::Address));
        let Some(mut grid) = self.table(part, &servers.table, rect, &cells, widest.unwrap_or(0))
        else {
            return;
        };
        for (server, cells) in rows.into_iter().zip(&cells) {
            let row = grid.next_row();
            // By address, so that the focus stays on it when the order changes.
            let id = format!("{id} {}", server.address);
            let is_possible = servers.favors || server.can_join;
            let is_enabled = is_possible && is_enabled(part, context);
            let (response, look) = self.choosable(part, row, &id, is_enabled);
            if response.is_chosen && servers.favors {
                self.chose = true;
                self.did.push(Did::Favored {
                    address: server.address.clone(),
                    is_favorite: !server.is_favorite,
                });
            } else if response.is_chosen {
                self.run(vec![Request::Join(server.address.clone())], &None);
            }
            self.cells(row, &look, &look.text, cells, &grid);
        }
    }
}

fn listed<'a>(servers: &'a Servers, context: &'a dyn Context) -> impl Iterator<Item = &'a Server> {
    context.servers().iter().filter(|server| {
        let is_shown = servers.shows.iter().any(|shown| match shown {
            Shown::Favorites => server.is_favorite,
            Shown::Recent => server.is_recent,
            Shown::Nearby => server.is_nearby,
        });
        is_shown && (servers.other_games || server.is_same_game)
    })
}

fn cell(server: &Server, column: ServerColumn, context: &dyn Context) -> String {
    let text = match column {
        // One of spaces alone would look like none.
        ServerColumn::Name if !server.name.trim().is_empty() => server.name.clone(),
        ServerColumn::Name | ServerColumn::Address => server.address.clone(),
        ServerColumn::Game => server.game.clone(),
        ServerColumn::Map => server.map.clone(),
        ServerColumn::Players => match server.players {
            Some([players, places]) => format!("{players}/{places}"),
            None => String::new(),
        },
        ServerColumn::Delay => match server.delay {
            Some(delay) => number((delay.as_secs_f64() * 1000.0).round()),
            None => String::new(),
        },
        ServerColumn::State => server
            .state
            .translated(&|text| context.translate(text).into()),
        ServerColumn::Favorite if server.is_favorite => YES.into(),
        ServerColumn::Favorite => String::new(),
    };
    untrusted(&text, MAX_LABEL)
}
