// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The lists of players and of servers in the text file about a menu.

use serde::Deserialize;
use world::{World, is_name};

use super::{Few, MAX_COLUMNS, Text, missing};

/// What both lists have.
#[derive(Clone, Debug)]
pub struct Table<C> {
    pub columns: Vec<C>,
    /// One for each column, or none at all.
    pub titles: Vec<String>,
    /// Shown instead of no rows.
    pub empty: Option<String>,
}

/// Everyone in the game, one in each row.
#[derive(Clone, Debug)]
pub struct Players {
    pub table: Table<Column>,
    pub sort: Option<Column>,
    /// Choosing a player mutes them.
    pub mutes: bool,
}

/// What a list shows of each player.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "String")]
pub enum Column {
    Name,
    Delay,
    /// One that the scripts of the game set.
    Own(String),
}

impl Column {
    pub const EXPECTED: &str = "`name`, `delay`, or a column that the scripts of the game set: up \
        to 32 small letters, digits, `-` and `_`";
}

impl TryFrom<String> for Column {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        match text.as_str() {
            "name" => Ok(Self::Name),
            "delay" => Ok(Self::Delay),
            _ if is_name(&text, World::MAX_COLUMN_NAME) => Ok(Self::Own(text)),
            _ => Err(format!(
                "this is not a column, expected {}. A list of servers has only {}",
                Self::EXPECTED,
                ServerColumn::EXPECTED
            )),
        }
    }
}

/// Servers to join, one in each row.
#[derive(Clone, Debug)]
pub struct Servers {
    pub table: Table<ServerColumn>,
    /// One that is any of these is in the list.
    pub shows: Vec<Shown>,
    /// Also those that play something else.
    pub other_games: bool,
    /// Choosing a server makes it a favorite, or no more, instead of joining it.
    pub favors: bool,
}

/// What a list shows of each server.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ServerColumn {
    Name,
    Address,
    Game,
    Map,
    Players,
    Delay,
    State,
    Favorite,
}

impl ServerColumn {
    pub const EXPECTED: &str =
        "`name`, `address`, `game`, `map`, `players`, `delay`, `state` or `favorite`";

    fn new(name: &str) -> Option<Self> {
        Some(match name {
            "address" => Self::Address,
            "game" => Self::Game,
            "map" => Self::Map,
            "players" => Self::Players,
            "state" => Self::State,
            "favorite" => Self::Favorite,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shown {
    Favorites,
    Recent,
    Nearby,
}

impl Shown {
    pub const ALL: [Self; 3] = [Self::Favorites, Self::Recent, Self::Nearby];

    pub(super) fn read(shows: Option<Few<Self, { Self::ALL.len() }>>) -> Result<Vec<Self>, String> {
        let shows = shows.map_or_else(|| Self::ALL.into(), |shows| shows.0);
        match shows.is_empty() || has_twins(&shows) {
            true => Err(
                "`shows` is empty or names something twice, expected different ones of \
                 `favorites`, `recent` and `nearby`"
                    .into(),
            ),
            false => Ok(shows),
        }
    }
}

impl<C: PartialEq> Table<C> {
    pub(super) fn read(
        columns: Option<Few<C, MAX_COLUMNS>>,
        titles: Option<Few<Text, MAX_COLUMNS>>,
        empty: Option<Text>,
        expected: &str,
    ) -> Result<Self, String> {
        let columns = columns.unwrap_or_default().0;
        if columns.is_empty() {
            let what = format!("a list of 1 to {MAX_COLUMNS}, each {expected}");
            return Err(missing("columns", &what));
        }
        if has_twins(&columns) {
            return Err("a column is there twice, expected different ones".into());
        }
        let (found, count) = (titles.as_ref().map(|titles| titles.0.len()), columns.len());
        if let Some(found) = found.filter(|found| *found != count) {
            return Err(format!(
                "there are {found} titles, expected as many as there are columns ({count})"
            ));
        }
        let titles = titles.unwrap_or_default().0.into_iter();
        Ok(Self {
            columns,
            titles: titles.map(|text| text.0).collect(),
            empty: empty.map(|text| text.0),
        })
    }
}

impl<C> Table<C> {
    /// Everything in it that people read.
    pub fn texts(&self) -> impl Iterator<Item = &String> {
        self.titles.iter().chain(&self.empty)
    }
}

impl Table<Column> {
    pub(super) fn of_servers(self) -> Result<Table<ServerColumn>, String> {
        let columns = self.columns.into_iter().map(|column| match column {
            Column::Name => Ok(ServerColumn::Name),
            Column::Delay => Ok(ServerColumn::Delay),
            Column::Own(name) => ServerColumn::new(&name).ok_or_else(|| {
                let expected = ServerColumn::EXPECTED;
                format!("a list of servers has no column `{name}`, expected {expected}")
            }),
        });
        Ok(Table {
            columns: columns.collect::<Result<_, _>>()?,
            titles: self.titles,
            empty: self.empty,
        })
    }
}

fn has_twins<T: PartialEq>(all: &[T]) -> bool {
    (1..all.len()).any(|i| all[..i].contains(&all[i]))
}
