// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A map while the steps change it. It remembers where each line comes from, so that
//! callers can keep to the numbers that they know.

use crate::edit::Edit;
use crate::edited::Line;
use assets::Assets;
use map_api::{Format, Map, MapError};
use std::collections::{BTreeMap, BTreeSet};

/// Of a line that an error repeats.
const MAX_SHOWN: usize = 100;

/// Why a step can't be made.
#[derive(Debug)]
pub struct Refused {
    pub message: String,
    pub fix: Option<String>,
}

impl Refused {
    pub fn new(message: impl Into<String>, fix: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            fix: Some(fix.into()),
        }
    }
}

impl From<String> for Refused {
    fn from(message: String) -> Self {
        Self { message, fix: None }
    }
}

impl From<&str> for Refused {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

pub struct Draft {
    format: Format,
    /// For the size of its models.
    assets: Assets,
    old: Vec<String>,
    rows: Vec<Row>,
    next: usize,
    pub text: String,
    pub map: Map,
}

struct Row {
    /// Stays the same whatever comes before it.
    id: usize,
    /// Its number in the old map, unless it is new.
    old: Option<usize>,
    text: String,
}

/// What a step does with lines, by their numbers before it.
#[derive(Default)]
pub struct Changes {
    /// Other text for a line, which stays the same thing.
    pub texts: BTreeMap<usize, String>,
    /// New lines in front of one.
    pub before: BTreeMap<usize, Vec<String>>,
    /// New lines at the end.
    pub end: Vec<String>,
    pub gone: BTreeSet<usize>,
}

impl Draft {
    pub fn new(text: &str, format: Format, assets: Assets) -> Result<Self, MapError> {
        let map = read(text, format, &assets)?;
        let old: Vec<String> = text.lines().map(String::from).collect();
        let rows = old.iter().enumerate().map(|(i, text)| Row {
            id: i,
            old: Some(i + 1),
            text: text.clone(),
        });
        Ok(Self {
            format,
            assets,
            rows: rows.collect(),
            next: old.len(),
            text: old.join("\n"),
            old,
            map,
        })
    }

    /// Changes the lines, and returns the things on the new ones. The map stays correct.
    pub fn change(&mut self, mut changes: Changes) -> Result<Vec<usize>, Refused> {
        let mut new = Vec::new();
        let mut rows = Vec::with_capacity(self.rows.len());
        let mut add = |rows: &mut Vec<Row>, lines: Vec<String>| {
            for text in lines {
                new.push(self.next);
                rows.push(Row {
                    id: self.next,
                    old: None,
                    text,
                });
                self.next += 1;
            }
        };
        for (i, mut row) in std::mem::take(&mut self.rows).into_iter().enumerate() {
            let line = i + 1;
            add(&mut rows, changes.before.remove(&line).unwrap_or_default());
            if let Some(text) = changes.texts.remove(&line) {
                row.text = text;
            }
            if !changes.gone.contains(&line) {
                rows.push(row);
            }
        }
        add(&mut rows, changes.end);
        self.rows = rows;
        let texts: Vec<&str> = self.rows.iter().map(|row| row.text.as_str()).collect();
        self.text = texts.join("\n");
        self.map = read(&self.text, self.format, &self.assets).map_err(|error| {
            let line = error.line.and_then(|line| self.line(line));
            let shown = line.map_or(String::new(), |line| {
                format!(", in the line: {}", short(line))
            });
            Refused {
                message: error.message + &shown,
                fix: error.fix,
            }
        })?;
        Ok(new)
    }

    /// What a line says now.
    pub fn line(&self, line: usize) -> Option<&str> {
        let row = self.rows.get(line.checked_sub(1)?)?;
        Some(&row.text)
    }

    /// The thing on a line now.
    pub fn thing(&self, line: usize) -> Option<usize> {
        Some(self.rows.get(line.checked_sub(1)?)?.id)
    }

    /// The lines that things have now, if they are still there.
    pub fn lines_of(&self, things: &[usize]) -> Vec<usize> {
        let things: BTreeSet<usize> = things.iter().copied().collect();
        let rows = self.rows.iter().enumerate();
        let same = rows.filter(|(_, row)| things.contains(&row.id));
        same.map(|(i, _)| i + 1).collect()
    }

    /// Where the lines of the old map are now.
    pub fn now_of(&self, lines: &[usize]) -> Result<BTreeSet<usize>, Refused> {
        let rows = self.rows.iter().enumerate();
        let now: BTreeMap<usize, usize> = rows
            .filter_map(|(i, row)| Some((row.old?, i + 1)))
            .collect();
        let find = |line: &usize| {
            now.get(line).copied().ok_or_else(|| {
                let count = self.old.len();
                match (1..=count).contains(line) {
                    true => Refused::new(
                        format!("line {line} is gone since an earlier step"),
                        "choose what took its place with new and the number of that step",
                    ),
                    false => format!("there is no line {line}, the map has {count}").into(),
                }
            })
        };
        lines.iter().map(find).collect()
    }

    /// A message with the number of a line as the caller knows it.
    pub fn with_old_number(&self, message: &str) -> String {
        let Some((before, rest)) = message.split_once("ine ") else {
            return message.into();
        };
        let end = rest.find(|c: char| !c.is_ascii_digit());
        let (number, rest) = rest.split_at(end.unwrap_or(rest.len()));
        let row = number.parse::<usize>().ok();
        let row = row.and_then(|line| self.rows.get(line.checked_sub(1)?));
        match row {
            Some(Row { old: Some(old), .. }) => format!("{before}ine {old}{rest}"),
            Some(row) => {
                let text = short(&row.text);
                format!("{before}ine {number} (new, it says: {text}){rest}")
            }
            None => message.into(),
        }
    }

    /// All changes of the old map together.
    pub fn edits(&self) -> Vec<Edit> {
        let mut edits: Vec<Edit> = Vec::new();
        let mut add = |line: usize, remove: usize, insert: Vec<String>| {
            // Few edits for many lines, each still in the place of its old one.
            if let Some(last) = edits.last_mut()
                && last.line + last.remove == line
                && last.insert.len() == last.remove
                && insert.len() == remove
            {
                last.remove += remove;
                last.insert.extend(insert);
            } else if remove > 0 || !insert.is_empty() {
                edits.push(Edit {
                    line,
                    remove,
                    insert,
                });
            }
        };
        let (mut next, mut new) = (1, Vec::new());
        for row in &self.rows {
            let Some(old) = row.old else {
                new.push(row.text.clone());
                continue;
            };
            add(next, old - next, std::mem::take(&mut new));
            if row.text != self.old[old - 1] {
                add(old, 1, vec![row.text.clone()]);
            }
            next = old + 1;
        }
        add(next, self.old.len() + 1 - next, new);
        edits
    }

    /// The lines that are new or say something else.
    pub fn new_lines(&self) -> impl Iterator<Item = Line> {
        let rows = self.rows.iter().enumerate();
        let new = rows.filter(|(_, row)| match row.old {
            Some(old) => self.old[old - 1] != row.text,
            None => true,
        });
        new.map(|(i, row)| Line {
            line: i + 1,
            text: row.text.clone(),
        })
    }

    /// The old lines that are not there any more.
    pub fn gone(&self) -> impl Iterator<Item = Line> {
        let left: BTreeSet<usize> = self.rows.iter().filter_map(|row| row.old).collect();
        let old = self.old.iter().enumerate();
        old.filter(move |(i, _)| !left.contains(&(i + 1)))
            .map(|(i, text)| Line {
                line: i + 1,
                text: text.clone(),
            })
    }
}

fn read(text: &str, format: Format, assets: &Assets) -> Result<Map, MapError> {
    let mut map = (format.parse)(text.as_bytes())?;
    // What is wrong with them comes at the end, from `edit::change`.
    content::place_models(&mut map, assets, "a changed map");
    Ok(map)
}

fn short(line: &str) -> String {
    line.chars().take(MAX_SHOWN).collect()
}
