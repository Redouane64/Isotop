// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use game_shared::protocol::{Blast, Flight};
use game_shared::{TICKS_PER_SECOND, TICKS_PER_SNAPSHOT};
use std::collections::{BTreeSet, VecDeque};
use world::{Flying, ProjectileId, World};

/// Ticks for which packets repeat something new. A client shows it a tenth of a second
/// late, so more would hardly help.
const REPEATED: u32 = 10;

/// What players have to know about the things that fly: each path when it begins, and
/// the end. In between, clients calculate where they are.
#[derive(Default)]
pub struct Flights {
    /// With the tick at which it was new, oldest first.
    news: VecDeque<(u32, ProjectileId, Flight)>,
    known: BTreeSet<ProjectileId>,
}

impl Flights {
    /// Call it once after every step of the world.
    pub fn step(&mut self, tick: u32, world: &World) {
        let is_old = |news: &mut (u32, _, _)| tick.wrapping_sub(news.0) >= REPEATED;
        while self.news.pop_front_if(is_old).is_some() {}
        for exploded in world.explosions() {
            self.known.remove(&exploded.id);
            let explosion = Blast {
                place: exploded.place,
                radius: exploded.radius,
            };
            let end = Flight::End {
                tick: exploded.tick,
                part: exploded.part,
                explosion: Some(explosion),
            };
            self.news.push_back((tick, exploded.id, end));
        }
        let now: BTreeSet<ProjectileId> = world.flying().iter().map(Flying::id).collect();
        for id in self.known.difference(&now) {
            let end = Flight::End {
                tick,
                part: 0,
                explosion: None,
            };
            self.news.push_back((tick, *id, end));
        }
        for flying in world.flying() {
            let is_new = flying.path().start.saturating_add(1) >= tick;
            let news = (tick, flying.id(), path_of(flying));
            let is_told = |news: &(u32, ProjectileId, Flight)| {
                let mut told = self.news.iter();
                told.any(|(_, id, flight)| (id, flight) == (&news.1, &news.2))
            };
            if is_new && !is_told(&news) {
                self.news.push_back(news);
            }
        }
        self.known = now;
    }

    /// What to tell everyone with the snapshot of this tick. Once in a second it tells
    /// again of what still flies, for those who joined or lost too many packets.
    pub fn news(&self, tick: u32, world: &World) -> Vec<(ProjectileId, Flight)> {
        let news = self.news.iter();
        let mut news: Vec<_> = news.map(|(_, id, flight)| (*id, flight.clone())).collect();
        for flying in world.flying() {
            let turn = (tick / TICKS_PER_SNAPSHOT).wrapping_add(flying.id().0);
            let told = (flying.id(), path_of(flying));
            if turn.is_multiple_of(TICKS_PER_SECOND / TICKS_PER_SNAPSHOT) && !news.contains(&told) {
                news.push(told);
            }
        }
        news
    }
}

fn path_of(flying: &Flying) -> Flight {
    let projectile = flying.projectile();
    Flight::Path {
        path: *flying.path(),
        model: projectile.model.clone(),
        bounces: projectile.bounces,
    }
}
