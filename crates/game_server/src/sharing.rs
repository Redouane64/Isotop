// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The properties of entities that players know, because their types share them.

use crate::{Player, room_in};
use game_shared::protocol::{MAX_SHARED, MAX_SHARED_VALUES, Shared, Snapshot};
use std::collections::{BTreeSet, HashMap};
use std::mem;
use world::World;

/// Everything that is shared now.
#[derive(Default)]
pub struct Sharing {
    values: Vec<Numbered>,
    /// Stand for the names of an entity and a property in what each player knows, because
    /// they are faster to find. None is ever used again.
    numbers: HashMap<(String, String), u64>,
    next: u64,
    /// The types and properties whose values could not be sent, to say so only once.
    refused: BTreeSet<(String, String)>,
    was_full: bool,
}

type Numbered = (u64, Shared);

/// What one player doesn't know yet.
pub struct SharedNews<'a> {
    /// Those that have waited longest first.
    waiting: Vec<&'a Numbered>,
    /// The numbers of those in the snapshot.
    pub sent: Vec<u64>,
}

impl Sharing {
    /// Looks at the world before a snapshot. Returns the numbers of what is gone.
    pub fn look(&mut self, world: &World) -> Vec<u64> {
        let mut before = mem::take(&mut self.numbers);
        self.values.clear();
        for found in world.shared() {
            let Some(shared) = Shared::new(found.entity, found.property, found.value) else {
                let property = (found.type_name.into(), found.property.into());
                if self.refused.insert(property) {
                    tracing::warn!(
                        entity = found.entity,
                        entity_type = found.type_name,
                        property = found.property,
                        "a shared value or its name is too long, so players don't get it"
                    );
                }
                continue;
            };
            if self.values.len() == MAX_SHARED_VALUES {
                if !mem::replace(&mut self.was_full, true) {
                    tracing::warn!(
                        most = MAX_SHARED_VALUES,
                        "too many shared values, so players don't get all"
                    );
                }
                break;
            }
            let names = (found.entity.into(), found.property.into());
            let number = before.remove(&names).unwrap_or_else(|| {
                self.next += 1;
                self.next
            });
            self.numbers.insert(names, number);
            self.values.push((number, shared));
        }
        before.into_values().collect()
    }

    pub fn values(&self) -> &[Numbered] {
        &self.values
    }
}

impl Player {
    /// What to tell this player. Entities whose shapes are hidden count too.
    pub fn shared_news<'a>(&mut self, values: &'a [Numbered], tick: u32) -> SharedNews<'a> {
        let known = &mut self.known.shared;
        let news = values.iter().filter_map(|entry| {
            let (number, shared) = entry;
            Some((known.waits(number, shared.value(), tick)?, entry))
        });
        let mut news: Vec<_> = news.collect();
        news.sort_by_key(|(waited, _)| std::cmp::Reverse(*waited));
        SharedNews {
            waiting: news.into_iter().map(|(_, entry)| entry).collect(),
            sent: Vec::new(),
        }
    }

    /// Fills one part in so many of the room that is left with them.
    pub fn add_shared(&mut self, snapshot: &mut Snapshot, news: &mut SharedNews, parts: usize) {
        if news.waiting.is_empty() {
            return;
        }
        let room = room_in(snapshot);
        let mut left = room / parts;
        news.waiting.retain(|(number, shared)| {
            let size = shared.size();
            // The first can take more, or a long text might never have its turn.
            let is_first = snapshot.shared.is_empty();
            let fits = size <= left || is_first && size <= room;
            if !fits || snapshot.shared.len() == MAX_SHARED {
                return true;
            }
            left = left.saturating_sub(size);
            snapshot.shared.push(shared.clone());
            news.sent.push(*number);
            let known = &mut self.known.shared;
            known.tell(*number, shared.value().clone(), snapshot.tick);
            false
        });
    }
}
