// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The properties of entities that players know, because their types share them.

use crate::{Player, room_in};
use game_shared::protocol::{MAX_SHARED, MAX_SHARED_VALUES, Shared, Snapshot};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::mem;
use std::sync::Arc;
use world::{SharedValue, World};

/// Everything that is shared now, and what is gone while a player may still have it.
#[derive(Default)]
pub struct Sharing {
    entries: BTreeMap<u64, Entry>,
    /// Those of `entries`, by the names of their entities and their own.
    numbers: HashMap<String, HashMap<String, u64>>,
    next: u64,
    /// How many of `entries` are not gone.
    count: usize,
    /// Rises with every change.
    revision: u64,
    looks: u64,
    /// The types and properties whose values could not be sent, to say so only once.
    refused: BTreeSet<(String, String)>,
    was_full: bool,
}

struct Entry {
    shared: Shared,
    /// The revision that brought this value.
    changed: u64,
    /// The last look that found it in the world.
    found: u64,
    /// Each player who was told of it has a copy, until they know that it is gone.
    holders: Arc<()>,
}

/// What one player knows. Entities are in here by their numbers in `Sharing`.
#[derive(Default)]
pub struct KnownShared {
    /// Changes up to this revision are in `news`, or known.
    revision: u64,
    news: BTreeMap<u64, News>,
    /// All that the client may have. It keeps only so many, so there are never more.
    told: BTreeMap<u64, Arc<()>>,
}

/// Something that the client may not know yet.
struct News {
    sent: Option<Sent>,
    /// The last tick at which it was sent, or began to wait.
    at: u32,
}

struct Sent {
    revision: u64,
    /// The first tick from which only this was sent.
    since: u32,
    is_confirmed: bool,
}

/// What to tell one player with a snapshot.
pub struct SharedNews<'a> {
    /// Those that have waited longest first.
    waiting: Vec<(u64, &'a Entry)>,
    /// The numbers of those in the snapshot.
    pub sent: Vec<u64>,
}

impl Sharing {
    /// Looks at the world before a snapshot.
    pub fn look(&mut self, world: &World) {
        self.looks += 1;
        for found in world.shared() {
            self.find(found);
        }
        let mut forgotten = Vec::new();
        for (number, entry) in &mut self.entries {
            if entry.found != self.looks && entry.shared.value().is_some() {
                self.revision += 1;
                entry.changed = self.revision;
                entry.shared = entry.shared.gone();
                self.count -= 1;
            }
            if entry.shared.value().is_none() && Arc::strong_count(&entry.holders) == 1 {
                forgotten.push(*number);
            }
        }
        for number in forgotten {
            self.forget(number);
        }
    }

    fn find(&mut self, found: SharedValue) {
        let of_entity = self.numbers.get(found.entity);
        let number = of_entity.and_then(|numbers| numbers.get(found.property));
        let mut entry = number.and_then(|number| self.entries.get_mut(number));
        if let Some(entry) = &mut entry
            && entry.shared.value() == Some(found.value)
        {
            entry.found = self.looks;
            return;
        }
        let is_new = entry
            .as_ref()
            .is_none_or(|entry| entry.shared.value().is_none());
        if is_new && self.count == MAX_SHARED_VALUES {
            if !mem::replace(&mut self.was_full, true) {
                tracing::warn!(
                    most = MAX_SHARED_VALUES,
                    "too many shared values, so players don't get all"
                );
            }
            return;
        }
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
            return;
        };
        self.count += usize::from(is_new);
        self.revision += 1;
        if let Some(entry) = entry {
            entry.shared = shared;
            entry.changed = self.revision;
            entry.found = self.looks;
            return;
        }
        self.next += 1;
        let of_entity = self.numbers.entry(found.entity.into()).or_default();
        of_entity.insert(found.property.into(), self.next);
        let entry = Entry {
            shared,
            changed: self.revision,
            found: self.looks,
            holders: Arc::default(),
        };
        self.entries.insert(self.next, entry);
    }

    fn forget(&mut self, number: u64) {
        let Some(Entry { shared, .. }) = self.entries.remove(&number) else {
            return;
        };
        if let Some(of_entity) = self.numbers.get_mut(shared.entity()) {
            of_entity.remove(shared.property());
            if of_entity.is_empty() {
                self.numbers.remove(shared.entity());
            }
        }
    }
}

impl KnownShared {
    /// A snapshot with these arrived. Older ones no longer count for the client.
    pub fn confirm(&mut self, numbers: &[u64], tick: u32) {
        for number in numbers {
            let news = self.news.get_mut(number);
            if let Some(sent) = news.and_then(|news| news.sent.as_mut()) {
                sent.is_confirmed |= sent.since <= tick;
            }
        }
    }

    fn look(&mut self, sharing: &Sharing, tick: u32) {
        if self.revision != sharing.revision {
            let entries = sharing.entries.iter();
            for (number, _) in entries.filter(|(_, entry)| entry.changed > self.revision) {
                let news = News {
                    sent: None,
                    at: tick,
                };
                self.news.entry(*number).or_insert(news);
            }
            self.revision = sharing.revision;
        }
        self.news.retain(|number, news| {
            let Some(entry) = sharing.entries.get(number) else {
                return false;
            };
            let is_gone = entry.shared.value().is_none();
            let is_known = news
                .sent
                .as_ref()
                .is_some_and(|sent| sent.is_confirmed && sent.revision == entry.changed);
            if is_gone && is_known {
                self.told.remove(number);
            }
            // Nobody needs to hear that something is gone which they never heard of.
            !is_known && (!is_gone || self.told.contains_key(number))
        });
    }

    fn has_room_for(&self, number: u64) -> bool {
        self.told.len() < MAX_SHARED_VALUES || self.told.contains_key(&number)
    }

    fn tell(&mut self, number: u64, entry: &Entry, tick: u32) {
        let holder = || Arc::clone(&entry.holders);
        self.told.entry(number).or_insert_with(holder);
        let Some(news) = self.news.get_mut(&number) else {
            return;
        };
        news.at = tick;
        let same = |sent: &Sent| sent.revision == entry.changed;
        if !news.sent.as_ref().is_some_and(same) {
            news.sent = Some(Sent {
                revision: entry.changed,
                since: tick,
                is_confirmed: false,
            });
        }
    }
}

impl Player {
    /// What to tell this player. Entities whose shapes are hidden count too.
    pub fn shared_news<'a>(&mut self, sharing: &'a Sharing, tick: u32) -> SharedNews<'a> {
        let known = &mut self.known.shared;
        known.look(sharing, tick);
        let mut news: Vec<_> = known.news.iter().collect();
        news.sort_by_key(|(_, news)| Reverse(tick.wrapping_sub(news.at)));
        let entry = |(number, _): (&u64, _)| Some((*number, sharing.entries.get(number)?));
        SharedNews {
            waiting: news.into_iter().filter_map(entry).collect(),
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
        news.waiting.retain(|(number, entry)| {
            let size = entry.shared.size();
            // The first can take more, or a long text might never have its turn.
            let is_first = snapshot.shared.is_empty();
            let fits = size <= left || is_first && size <= room;
            let known = &mut self.known.shared;
            if !fits || snapshot.shared.len() == MAX_SHARED || !known.has_room_for(*number) {
                return true;
            }
            left = left.saturating_sub(size);
            snapshot.shared.push(entry.shared.clone());
            news.sent.push(*number);
            known.tell(*number, entry, snapshot.tick);
            false
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use world::{EntityType, EntityTypes};

    /// Like a player with room for everything.
    fn send(known: &mut KnownShared, sharing: &Sharing, tick: u32) -> Vec<(u64, bool)> {
        known.look(sharing, tick);
        let numbers: Vec<u64> = known.news.keys().copied().collect();
        let tell = |number: u64| {
            let entry = &sharing.entries[&number];
            known.tell(number, entry, tick);
            (number, entry.shared.value().is_some())
        };
        numbers.into_iter().map(tell).collect()
    }

    fn world() -> World {
        let mut types = EntityTypes::default();
        let lamp = EntityType::new("lamp", "").state("on", 0.0, "");
        types.register(lamp.shares("on")).unwrap();
        World::new(types, Duration::from_secs(1))
    }

    fn add(world: &mut World, name: &str) {
        let id = world.create("lamp").unwrap();
        world.set_name(id, name).unwrap();
    }

    fn remove(world: &mut World, name: &str) {
        let id = world.find(name).next().unwrap();
        world.remove(id).unwrap();
    }

    #[test]
    fn what_is_gone_is_kept_until_everyone_who_heard_of_it_knows() {
        let (mut world, mut sharing) = (world(), Sharing::default());
        let [mut quick, mut slow, mut late] = [(); 3].map(|()| KnownShared::default());
        add(&mut world, "a");
        sharing.look(&world);
        assert_eq!(send(&mut quick, &sharing, 2), [(1, true)]);
        assert_eq!(send(&mut slow, &sharing, 2), [(1, true)]);
        quick.confirm(&[1], 2);
        assert_eq!(send(&mut quick, &sharing, 4), []);

        remove(&mut world, "a");
        sharing.look(&world);
        assert_eq!(send(&mut quick, &sharing, 6), [(1, false)]);
        assert_eq!(send(&mut slow, &sharing, 6), [(1, false)]);
        assert_eq!(send(&mut late, &sharing, 6), []);
        // This one arrived before it was gone.
        slow.confirm(&[1], 2);
        quick.confirm(&[1], 6);
        assert_eq!(send(&mut quick, &sharing, 8), []);
        assert_eq!(send(&mut slow, &sharing, 8), [(1, false)]);
        sharing.look(&world);
        assert_eq!(sharing.entries.len(), 1);
        drop(slow);
        sharing.look(&world);
        assert!(sharing.entries.is_empty() && sharing.numbers.is_empty());
    }

    #[test]
    fn what_comes_back_counts_and_not_that_it_was_gone() {
        let (mut world, mut sharing) = (world(), Sharing::default());
        let mut known = KnownShared::default();
        add(&mut world, "a");
        sharing.look(&world);
        send(&mut known, &sharing, 2);
        remove(&mut world, "a");
        sharing.look(&world);
        assert_eq!(send(&mut known, &sharing, 4), [(1, false)]);
        add(&mut world, "a");
        sharing.look(&world);
        assert_eq!(send(&mut known, &sharing, 6), [(1, true)]);
        known.confirm(&[1], 4);
        assert_eq!(send(&mut known, &sharing, 8), [(1, true)]);
        known.confirm(&[1], 6);
        assert_eq!(send(&mut known, &sharing, 10), []);
        assert_eq!(known.told.len(), 1);
    }

    #[test]
    fn a_client_that_never_answers_cannot_fill_the_memory() {
        let (mut world, mut sharing) = (world(), Sharing::default());
        let mut player = KnownShared::default();
        for round in 0..6 {
            for i in 0..1000 {
                add(&mut world, &format!("{round} {i}"));
            }
            sharing.look(&world);
            player.look(&sharing, round);
            let numbers: Vec<u64> = player.news.keys().copied().collect();
            for number in numbers {
                if player.has_room_for(number) {
                    player.tell(number, &sharing.entries[&number], round);
                }
            }
            for i in 0..1000 {
                remove(&mut world, &format!("{round} {i}"));
            }
            sharing.look(&world);
        }
        player.look(&sharing, 6);
        assert_eq!(player.told.len(), MAX_SHARED_VALUES);
        assert_eq!(player.news.len(), MAX_SHARED_VALUES);
        assert_eq!(sharing.entries.len(), MAX_SHARED_VALUES);
    }
}
