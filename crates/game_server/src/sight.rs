// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where players saw each other, and what a line through that hits.

use crate::{PlayerHit, Server};
use animations::{Acts, Ground};
use debug_shapes::{Color, Shape};
use game_shared::seen::{Seen, between, lying};
use game_shared::{Figure, MAX_REWIND, MapGround, tick_time};
use glam::{Mat4, Vec3};
use hitboxes::{Body as PlayerBody, BodyPart};
use physics_api::{Bounds, Physics, PlayerState, Pose};
use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use world::{Item, PlayerId, Sighted, Trace, World};

/// Of what a line hit, and of the rest.
const HIT: Color = [255, 60, 60];
const MISSED: Color = [120, 200, 255];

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
    physics: Option<&dyn Physics>,
    from: Vec3,
    to: Vec3,
) -> Option<PlayerHit> {
    let ground = physics.map(MapGround::new);
    let ground = ground.as_ref().map(|ground| ground as &dyn Ground);
    let hits = targets.iter().filter_map(|target| {
        let hit = body.trace_again(&target.figure, &target.places, ground, from, to)?;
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
    carried: impl Fn(&Seen) -> (Vec3, f32),
) -> Option<Figure> {
    let limp = match lying(track, time) {
        // Nobody can be hit as they lay with another model.
        Some((first, turns)) => Some(Arc::new(body.limp_from_turns(first, &turns)?)),
        None => None,
    };
    Some(Figure {
        acting: acts.at(body.animations(), time),
        item: item.cloned(),
        limp,
        ..between(track, time, carried)?
    })
}

/// What the world can ask during a step, while the server waits for it.
struct Sight {
    body: Arc<PlayerBody>,
    players: Vec<Known>,
    /// Where the movers are that carried someone.
    poses: BTreeMap<usize, Pose>,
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
        let mut poses = BTreeMap::new();
        for seen in players.iter().flat_map(|player| player.track.iter()) {
            if let Some((mover, _)) = seen.riding {
                let pose = || self.movers.pose(mover).unwrap_or_default();
                poses.entry(mover).or_insert_with(pose);
            }
        }
        Box::new(Sight {
            body: Arc::clone(&self.body),
            players,
            poses,
            targets: RefCell::default(),
        })
    }
}

impl Sight {
    fn others(&self, world: &World, player: PlayerId, view: f64) -> Vec<Target> {
        let pose = |mover| self.poses.get(&mover).copied().unwrap_or_default();
        let others = self.players.iter().filter(|other| other.id != player);
        targets(others.filter_map(
            |Known {
                 id, track, acts, ..
             }| {
                let carried = |seen: &Seen| seen.carried(pose);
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
        let physics = world.physics();
        let physics = physics.as_ref().map(|physics| &***physics);
        let to = from + by;
        let hit = trace_targets(&self.body, targets, physics, from, to)?;
        let PlayerHit { player, hit } = hit;
        Some(Sighted {
            player,
            part: part_name(hit.part),
            share: hit.share,
        })
    }

    /// A box around each of the others, and the hitboxes of whom the line hit or else came
    /// closest to.
    fn shapes(
        &self,
        world: &World,
        player: PlayerId,
        from: Vec3,
        by: Vec3,
        hit: Option<&Trace>,
    ) -> Vec<Shape> {
        let targets = self.targets.borrow();
        let Some(targets) = targets.get(&player) else {
            return Vec::new();
        };
        let physics = world.physics();
        let ground = physics
            .as_ref()
            .map(|physics| MapGround::new(physics.as_ref()));
        let bounds = |target: &Target| {
            if target.figure.limp.is_some() {
                let (min, max) = target.figure.around();
                return Bounds { min, max };
            }
            let Figure {
                position, ducked, ..
            } = target.figure;
            let state = PlayerState {
                ducked,
                ..PlayerState::at(position)
            };
            state.bounds()
        };
        let hit_player = hit.and_then(|hit| hit.player);
        let color = |is_hit| if is_hit { HIT } else { MISSED };
        let away = |target: &Target| {
            if hit_player == Some(target.player) {
                return -1.0;
            }
            let bounds = bounds(target);
            let way = (bounds.min + bounds.max) / 2.0 - from;
            let along = way.dot(by) / by.length_squared().max(f32::MIN_POSITIVE);
            way.distance(by * along.clamp(0.0, 1.0))
        };
        let boxes = targets.iter().map(|target| {
            let bounds = bounds(target);
            let shape = Shape::cuboid(bounds.min, bounds.max);
            shape.color(color(hit_player == Some(target.player)))
        });
        let closest = targets.iter();
        let closest = closest.min_by(|a, b| away(a).total_cmp(&away(b)));
        let hitboxes = closest.into_iter().flat_map(|target| {
            let ground = ground.as_ref().map(|ground| ground as &dyn Ground);
            let find = || self.body.places(&target.figure, ground);
            let places = target.places.get_or_init(find);
            let part = hit.and_then(|hit| hit.part);
            let hitboxes = self.body.hitboxes().iter().zip(places);
            hitboxes.map(move |(hitbox, place)| {
                let (scale, rotation, _) = place.to_scale_rotation_translation();
                let center = place.transform_point3((hitbox.min + hitbox.max) / 2.0);
                let half = (hitbox.max - hitbox.min) / 2.0 * scale;
                let shape = Shape::turned_box(center, half, rotation.normalize());
                shape.color(color(part == Some(part_name(hitbox.part))))
            })
        });
        boxes.chain(hitboxes).map(Shape::in_front).collect()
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
