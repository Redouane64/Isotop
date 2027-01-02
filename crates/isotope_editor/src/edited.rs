// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What an edit of a map does to it: which lines it changes, and which problems it
//! causes or solves.

use crate::edit::{Applied, Read};
use crate::maps::{load_parts, nameless};
use crate::packs::mistake_in;
use crate::play::TICK;
use commands::{Context, Error};
use map_api::Map;
use project::Warning;
use schemars::JsonSchema;
use serde::Serialize;
use std::collections::BTreeSet;
use world::World;

/// Lines that a preview shows, of those removed and of those inserted.
const MAX_SHOWN: usize = 1000;
/// Textures of one edit that are looked at. Each may be a large picture.
const MAX_TEXTURES: usize = 20;

/// Where the lines of one edit are in the changed map.
#[derive(Serialize, JsonSchema)]
pub struct Inserted {
    /// Which of the edits. The first is 0.
    edit: usize,
    /// The number of its first new line.
    first: usize,
    /// The number of its last new line.
    last: usize,
}

/// What a trial would change.
#[derive(Serialize, JsonSchema)]
pub struct Preview {
    /// How many lines the map would have.
    line_count: usize,
    /// The lines that would go, with their present numbers. At most 1000.
    removed: Vec<Line>,
    /// The lines that would be new, with the numbers that they would have. At most 1000.
    inserted: Vec<Line>,
}

#[derive(Serialize, JsonSchema)]
pub struct Line {
    /// Its number. The first line of the file is 1.
    pub line: usize,
    /// What it says.
    pub text: String,
}

/// The problems of two versions of a map.
#[derive(Default)]
pub struct Compared {
    pub new: Vec<Warning>,
    pub solved: Vec<Warning>,
}

impl Applied {
    pub fn inserted(&self) -> Vec<Inserted> {
        let mut inserted: Vec<_> = self
            .parts
            .iter()
            .filter(|part| !part.new.is_empty())
            .collect();
        inserted.sort_by_key(|part| part.edit);
        let inserted = inserted.into_iter().map(|part| Inserted {
            edit: part.edit,
            first: part.new.start + 1,
            last: part.new.end,
        });
        inserted.collect()
    }

    pub fn preview(&self, old: &str) -> Preview {
        let (old, new): (Vec<&str>, Vec<&str>) =
            (old.lines().collect(), self.text.lines().collect());
        let shown = |text: &[&str], numbers: &mut dyn Iterator<Item = usize>| {
            let numbers = numbers.take(MAX_SHOWN);
            let shown = numbers.map(|i| Line {
                line: i + 1,
                text: text[i].into(),
            });
            shown.collect()
        };
        Preview {
            line_count: new.len(),
            removed: shown(
                &old,
                &mut self.parts.iter().flat_map(|part| part.old.clone()),
            ),
            inserted: shown(
                &new,
                &mut self.parts.iter().flat_map(|part| part.new.clone()),
            ),
        }
    }

    /// The new number of an old line. A line that was replaced counts as the one that
    /// took its place.
    fn moved(&self, line: usize) -> Option<usize> {
        let i = line.checked_sub(1)?;
        let mut moved = i;
        for part in self.parts.iter().take_while(|part| part.old.start <= i) {
            if part.old.contains(&i) {
                let new = part.new.start + (i - part.old.start);
                return part.new.contains(&new).then_some(new + 1);
            }
            moved = part.new.end + (i - part.old.end);
        }
        Some(moved + 1)
    }
}

/// Finds the problems that `compile-map` would find without the light, among those that
/// an edit can change. `old` is the map before it, or why the game could not open that.
pub fn compare(
    context: &Context,
    folder: &str,
    file: &str,
    old: Result<Read, project::Error>,
    (new, new_models): &Read,
    applied: &Applied,
) -> Result<Compared, Error> {
    let (maps, mut registry) = match load_parts(context, Some(folder)) {
        Ok(parts) => parts,
        // Maps can be repaired in a project that doesn't open, but nobody knows its
        // entities.
        Err(Error::Failed {
            message,
            file,
            line,
            fix,
        }) => {
            let reason = Warning {
                file: file.unwrap_or_default(),
                line,
                message,
                fix,
            };
            return Ok(Compared {
                new: vec![reason],
                solved: Vec::new(),
            });
        }
        Err(error) => return Err(error),
    };
    let mut compared = Compared::default();
    let (old, old_models) = match old {
        Ok(read) => read,
        Err(error) => {
            compared.solved.push(error.inside(folder).into());
            Default::default()
        }
    };

    let assets = maps.assets(registry.take().unwrap_or_default());
    let problems = |names: BTreeSet<&str>| -> Vec<Warning> {
        let found = names.into_iter().take(MAX_TEXTURES).filter_map(|name| {
            let material = content::material(&assets, name);
            let texture = content::texture(&assets, material.get());
            let (file, error) = material.problem().or_else(|| texture.problem())?;
            Some(mistake_in(file, error).inside(folder).into())
        });
        found.collect()
    };
    let (before, after) = (textures(&old), textures(new));
    compared.new = problems(&after - &before);
    compared.solved.extend(problems(&before - &after));

    // The first place of each model has its problem, so another line can have it now.
    let warning = |error: project::Error| Warning::from(error.inside(folder));
    let mut models: Vec<Warning> = new_models.iter().cloned().map(warning).collect();
    for old in old_models.into_iter().map(warning) {
        match models.iter().position(|new| new.message == old.message) {
            Some(same) => drop(models.remove(same)),
            None => compared.solved.push(old),
        }
    }
    compared.new.extend(models);

    let mut world = World::new(maps.entity_types(&mut registry).0, TICK);
    let mut in_entities = |map: &Map| -> Vec<Warning> {
        let skipped = game_server::create_entities(&mut world, map);
        let ids: Vec<_> = world.ids().collect();
        for id in ids {
            // It was just listed.
            let _ = world.remove(id);
        }
        let warnings = skipped.first.iter().map(|warning| Warning {
            file: format!("{folder}/{file}"),
            line: map.entities[warning.entity].line,
            message: warning.error.to_string(),
            fix: None,
        });
        let nameless = nameless(&format!("{folder}/{file}"), map, world.types());
        warnings.chain(nameless).collect()
    };
    let (before, mut after) = (in_entities(&old), in_entities(new));
    for old in before {
        let line = old.line.and_then(|line| applied.moved(line));
        let is_same = |new: &Warning| new.line == line && new.message == old.message;
        match after.iter().position(is_same) {
            Some(same) => {
                after.remove(same);
            }
            None => compared.solved.push(old),
        }
    }
    compared.new.extend(after);
    Ok(compared)
}

fn textures(map: &Map) -> BTreeSet<&str> {
    let names = map.textures.iter().chain(&map.backdrop.texture);
    names.map(String::as_str).collect()
}
