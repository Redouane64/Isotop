// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where players saw each other, and what a line through that hits.

use crate::{PlayerHit, Server};
use animations::Acts;
use game_shared::seen::{Seen, between};
use game_shared::{Figure, MAX_REWIND, tick_time};
use glam::{Mat4, Vec3};
use hitboxes::{Body as PlayerBody, BodyPart};
use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use world::{Item, PlayerId, Sighted, World};

/// Someone whom several lines can hit. Their pose is only calculated once.
pub(crate) struct Target {
    player: PlayerId,
    figure: Figure,
    places: OnceCell<Vec<Mat4>>,
}

pub(crate) fn targets(figures: impl Iterator<Item = (PlayerId, Figure)>) -> Vec<Target> {
    let target = |(player, figure)| Target {
        player,
        figure,
        places: OnceCell::new(),
    };
    figures.map(target).collect()
}

pub(crate) fn trace_targets(
    body: &PlayerBody,
    targets: &[Target],
    from: Vec3,
    to: Vec3,
) -> Option<PlayerHit> {
    let hits = targets.iter().filter_map(|target| {
        let hit = body.trace_again(&target.figure, &target.places, from, to)?;
        let player = target.player;
        Some(PlayerHit { player, hit })
    });
    hits.min_by(|a, b| a.hit.share.total_cmp(&b.hit.share))
}

/// A player as others saw them at a time.
pub(crate) fn figure(
    body: &PlayerBody,
    track: &VecDeque<Seen>,
    acts: &Acts,
    item: Option<&Item>,
    time: f64,
    carried: impl Fn(&Seen) -> Vec3,
) -> Option<Figure> {
    Some(Figure {
        acting: acts.at(body.animations(), time),
        item: item.cloned(),
        ..between(track, time, carried)?
    })
}

/// What the world can ask during a step, while the server waits for it.
struct Sight {
    body: Arc<PlayerBody>,
    players: Vec<Known>,
    /// How far the movers that carried someone have moved.
    places: BTreeMap<usize, Vec3>,
    /// The others for each player who has asked.
    targets: RefCell<BTreeMap<PlayerId, Vec<Target>>>,
}

struct Known {
    id: PlayerId,
    /// The moment at which this player saw the others.
    view: f64,
    track: Rc<VecDeque<Seen>>,
    acts: Acts,
}

impl Server {
    /// For the next step of the world, before its tick begins.
    pub(crate) fn sight(&self) -> Box<dyn world::Sight> {
        // Someone who has gone silent has an old view.
        let oldest = tick_time(self.tick) - MAX_REWIND;
        let players = self.players.iter().flatten().map(|player| Known {
            id: player.id,
            view: player.view.max(oldest),
            track: Rc::clone(&player.track),
            acts: player.acts.clone(),
        });
        let players: Vec<Known> = players.collect();
        let mut places = BTreeMap::new();
        for seen in players.iter().flat_map(|player| player.track.iter()) {
            if let Some((mover, _)) = seen.riding {
                let place = || self.movers.place(mover).unwrap_or_default();
                places.entry(mover).or_insert_with(place);
            }
        }
        Box::new(Sight {
            body: Arc::clone(&self.body),
            players,
            places,
            targets: RefCell::default(),
        })
    }
}

impl Sight {
    fn others(&self, world: &World, player: PlayerId, view: f64) -> Vec<Target> {
        let place = |mover| self.places.get(&mover).copied().unwrap_or_default();
        let others = self.players.iter().filter(|other| other.id != player);
        targets(others.filter_map(
            |Known {
                 id, track, acts, ..
             }| {
                let carried = |seen: &Seen| seen.carried(place);
                let held = world.held(*id);
                Some((*id, figure(&self.body, track, acts, held, view, carried)?))
            },
        ))
    }
}

impl world::Sight for Sight {
    fn trace(&self, world: &World, player: PlayerId, from: Vec3, by: Vec3) -> Option<Sighted> {
        let view = self.players.iter().find(|p| p.id == player)?.view;
        let mut targets = self.targets.borrow_mut();
        let targets = targets.entry(player);
        let targets = targets.or_insert_with(|| self.others(world, player, view));
        let PlayerHit { player, hit } = trace_targets(&self.body, targets, from, from + by)?;
        Some(Sighted {
            player,
            part: part_name(hit.part),
            share: hit.share,
        })
    }
}

/// As scripts and `player.hitboxes.toml` call it.
pub(crate) fn part_name(part: BodyPart) -> &'static str {
    match part {
        BodyPart::Head => "head",
        BodyPart::Chest => "chest",
        BodyPart::Stomach => "stomach",
        BodyPart::Arms => "arms",
        BodyPart::Legs => "legs",
    }
}
