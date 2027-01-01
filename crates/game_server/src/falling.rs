// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Players who have gone limp, and bodies left behind: what logic asks for, where they all
//! are, and how they go on in a saved game.

use crate::saving::{take, take_bool};
use crate::tumbling::{self, Tumbling};
use crate::{Player, SaveError, Server, find_ridden};
use animations::Ground;
use game_shared::gait::{Animations, Stride};
use game_shared::protocol::{MAX_BODIES, SeenBody, SmallTurn};
use game_shared::{Figure, Limp, MapGround, TICK_SECONDS, TICKS_PER_SECOND, tick_time};
use glam::{Quat, Vec3};
use hitboxes::Body;
use map_api::{MAX_COORDINATE, Map};
use physics_api::{Bounds, Physics, PlayerState, Pose};
use rigid_api::{Around, Assembly, AssemblyId, Backend, MAX_PARTS, Moving, Place, Rigid, Solid};
use std::collections::BTreeMap;
use std::hash::Hasher;
use std::sync::Arc;
use world::{Fall, MAX_LEFT, MAX_LEFT_SECONDS, PlayerId};

/// In metres a second, every second: as for players.
pub(crate) const GRAVITY: f32 = 20.32;
/// The share of their weight that water takes off bodies. They sink slowly.
const LIFT: f32 = 0.95;
/// How deep a part has to be for all of that, in metres.
const COVERED: f32 = 0.2;
/// The share of their speed that they lose every second in water, and on a conveyor and in
/// something that throws, which they follow instead.
const WATER_DRAG: f32 = 3.0;
pub(crate) const CARRY_DRAG: f32 = 8.0;
pub(crate) const THROW_DRAG: f32 = 30.0;
/// Around the middle of a part, for the areas that it is in, in metres.
const NEAR: f32 = 0.1;
/// From the middle of a body down to the feet of its player, for everything that asks where
/// they are.
const MIDDLE: f32 = 0.15;
/// How far parts of a saved body can be from where its joints hold them, in metres.
const MOST_APART: f32 = 1.0;
/// Who gets here has fallen out of the map. The simulation lets nothing fall farther.
const BOTTOM: f32 = -2.0 * MAX_COORDINATE + 2.0;

/// All ragdolls and things that turn freely, if the program can calculate them.
pub(crate) struct Falling {
    pub(crate) rigid: Option<Box<dyn Rigid>>,
    /// Oldest first.
    ragdolls: Vec<Ragdoll>,
    /// The tick at which each number was given away last. It starts at 0, before the first.
    given: [u32; MAX_BODIES],
    /// Where the simulation has the movers, by their position in `Map::movers`.
    poses: Vec<Pose>,
    pub(crate) tumbling: Tumbling,
}

struct Ragdoll {
    id: AssemblyId,
    number: u8,
    began: u32,
    /// `None` if it was left behind.
    of: Option<PlayerId>,
    /// For that one: how many ticks it stays.
    left: u32,
    /// Around the solids of each part, seen from it.
    boxes: Vec<Bounds>,
    parts: Vec<Moving>,
    /// Its parts are where they were at the last snapshot.
    is_seen: bool,
    is_resting: bool,
    /// The middle of its first part.
    middle: Vec3,
    seen: Arc<SeenBody>,
}

/// A ragdoll of a saved game.
pub(crate) struct SavedRagdoll {
    /// Whether it is the player. Others were left behind.
    is_player: bool,
    left: u32,
    parts: Vec<Moving>,
}

/// What someone wants it to start with.
struct Start {
    of: Option<PlayerId>,
    /// Where they are, and their yaw and pitch.
    state: PlayerState,
    look: [f32; 2],
    left: u32,
    push: Vec3,
    at: Option<Vec3>,
}

impl Default for Falling {
    fn default() -> Self {
        Self {
            rigid: None,
            ragdolls: Vec::new(),
            given: [0; MAX_BODIES],
            poses: Vec::new(),
            tumbling: Tumbling::default(),
        }
    }
}

impl Falling {
    fn of(&mut self, player: PlayerId) -> Option<&mut Ragdoll> {
        let mut ragdolls = self.ragdolls.iter_mut();
        ragdolls.find(|ragdoll| ragdoll.of == Some(player))
    }

    /// Whether this player is a ragdoll.
    pub fn is_fallen(&self, player: PlayerId) -> bool {
        self.ragdolls.iter().any(|one| one.of == Some(player))
    }

    /// The middle of the body of everyone who has fallen, for the world.
    fn fallen(&self) -> BTreeMap<PlayerId, Vec3> {
        let fallen = self.ragdolls.iter();
        fallen
            .filter_map(|one| Some((one.of?, one.middle)))
            .collect()
    }

    /// How a player lay at the last snapshot, if they did.
    pub fn seen(&self, player: PlayerId) -> Option<&Arc<SeenBody>> {
        let found = self.ragdolls.iter().find(|one| one.of == Some(player));
        found.map(|ragdoll| &ragdoll.seen)
    }

    /// All bodies, as they were at the last snapshot.
    pub fn all_seen(&self) -> impl Iterator<Item = &Arc<SeenBody>> {
        self.ragdolls.iter().map(|ragdoll| &ragdoll.seen)
    }

    /// Takes the ragdoll of someone away. Nothing happens without one.
    pub fn forget(&mut self, player: PlayerId) {
        self.retain(|ragdoll| ragdoll.of != Some(player));
    }

    fn retain(&mut self, keeps: impl Fn(&Ragdoll) -> bool) {
        let Some(rigid) = &mut self.rigid else { return };
        self.ragdolls.retain(|ragdoll| {
            let stays = keeps(ragdoll);
            if !stays {
                rigid.remove(ragdoll.id);
            }
            stays
        });
    }

    /// For one more that is left behind, the oldest of them goes.
    fn make_room(&mut self) {
        let mut left = self.ragdolls.iter().filter(|one| one.of.is_none());
        let oldest = left.next().map(|one| one.id);
        if left.count() + 1 >= MAX_LEFT {
            self.retain(|one| Some(one.id) != oldest);
        }
    }

    /// `began` is this tick. `None` if the simulation has no room.
    fn add(
        &mut self,
        assembly: &Assembly,
        (of, left): (Option<PlayerId>, u32),
        tick: u32,
    ) -> Option<&mut Ragdoll> {
        // With the tick, each is new to clients. The longer ago one was used, the better.
        let is_free = |number: &usize| {
            self.given[*number] != tick
                && !(self.ragdolls.iter()).any(|one| usize::from(one.number) == *number)
        };
        let free = (0..MAX_BODIES).filter(is_free);
        let number = free.min_by_key(|number| self.given[*number])?;
        let id = self.rigid.as_mut()?.add(assembly)?;
        self.given[number] = tick;
        let number = number as u8;
        self.ragdolls.push(Ragdoll {
            id,
            number,
            began: tick,
            of,
            left,
            boxes: assembly
                .parts
                .iter()
                .map(|p| around_all(&p.solids))
                .collect(),
            parts: assembly.parts.iter().map(|part| part.moving).collect(),
            is_seen: false,
            is_resting: false,
            middle: Vec3::ZERO,
            seen: Arc::new(SeenBody {
                number,
                began: tick,
                of: None,
                position: Vec3::ZERO,
                turns: Vec::new(),
            }),
        });
        self.ragdolls.last_mut()
    }

    /// Where the movers get to in this tick.
    fn follow_movers(&mut self, movers: impl Iterator<Item = (usize, Pose)>) {
        let Some(rigid) = &mut self.rigid else { return };
        for (mover, pose) in movers {
            let pose = match self.tumbling.has(mover) {
                true => Pose::GONE,
                false => pose,
            };
            if let Some(last) = self.poses.get_mut(mover)
                && *last != pose
            {
                rigid.move_mover(mover, pose);
                *last = pose;
            }
        }
    }

    /// Writes down where everything is for the snapshot that comes now. `slots` are the
    /// places of the players.
    pub fn look(&mut self, slot: impl Fn(PlayerId) -> Option<u8>) {
        for ragdoll in &mut self.ragdolls {
            if std::mem::replace(&mut ragdoll.is_seen, true) {
                continue;
            }
            let places = ragdoll.parts.iter().map(|part| part.place);
            ragdoll.seen = Arc::new(SeenBody {
                number: ragdoll.number,
                began: ragdoll.began,
                of: ragdoll.of.and_then(&slot),
                position: places.clone().next().unwrap_or_default().position,
                turns: places.map(|place| SmallTurn::new(place.turn)).collect(),
            });
        }
    }

    /// Where all of them are. Without any, nothing.
    pub fn hash(&self, hasher: &mut impl Hasher) {
        for ragdoll in &self.ragdolls {
            hasher.write_u8(ragdoll.number);
            hasher.write_u32(ragdoll.left);
            for part in &ragdoll.parts {
                for number in part.place.position.to_array() {
                    hasher.write_u32(number.to_bits());
                }
            }
        }
    }

    /// Of the saved game of someone who plays alone.
    pub fn write(&self, bytes: &mut Vec<u8>) {
        bytes.push(self.ragdolls.len() as u8);
        for ragdoll in &self.ragdolls {
            bytes.push(ragdoll.of.is_some().into());
            bytes.extend(ragdoll.left.to_le_bytes());
            bytes.push(ragdoll.parts.len() as u8);
            for Moving {
                place,
                velocity,
                spin,
            } in &ragdoll.parts
            {
                let numbers = [place.position, *velocity, *spin].map(|v| v.to_array());
                let turn = place.turn.to_array();
                for number in numbers.concat().iter().chain(&turn) {
                    bytes.extend(number.to_le_bytes());
                }
            }
        }
    }

    /// At most one of them is the player, if there is one.
    pub fn read(r: &mut &[u8], has_player: bool) -> Result<Vec<SavedRagdoll>, SaveError> {
        let [count] = take(r)?;
        let mut room = [MAX_LEFT, usize::from(has_player)];
        let mut ragdolls = Vec::new();
        for _ in 0..count {
            let is_player = take_bool(r)?;
            let room = &mut room[usize::from(is_player)];
            *room = (room.checked_sub(1)).ok_or(SaveError::Damaged("it has too many bodies"))?;
            let left = u32::from_le_bytes(take(r)?);
            let [count] = take(r)?;
            let most = MAX_LEFT_SECONDS as u32 * TICKS_PER_SECOND;
            if left > most || !(1..=MAX_PARTS).contains(&usize::from(count)) {
                return Err(SaveError::Damaged("a body can't be like that"));
            }
            let parts = (0..count).map(|_| read_part(r));
            ragdolls.push(SavedRagdoll {
                is_player,
                left,
                parts: parts.collect::<Result<_, _>>()?,
            });
        }
        Ok(ragdolls)
    }
}

fn read_part(r: &mut &[u8]) -> Result<Moving, SaveError> {
    let mut numbers = [0.0; 13];
    for number in &mut numbers {
        *number = f32::from_le_bytes(take(r)?);
    }
    let vector = |i: usize| Vec3::new(numbers[i], numbers[i + 1], numbers[i + 2]);
    let turn = Quat::from_xyzw(numbers[9], numbers[10], numbers[11], numbers[12]);
    let place = Place {
        position: vector(0),
        turn,
    };
    // Far more than any part reaches beyond the end of the world. False for what is no number.
    let is_right = place
        .position
        .abs()
        .cmple(Vec3::splat(3.0 * MAX_COORDINATE))
        .all()
        && (turn.length_squared() - 1.0).abs() < 1e-3
        && numbers.iter().all(|number| number.is_finite());
    is_right
        .then_some(Moving {
            place,
            velocity: vector(3),
            spin: vector(6),
        })
        .ok_or(SaveError::Damaged("a body is where none can be"))
}

impl Ragdoll {
    /// Takes over where it is now.
    fn follow(&mut self, rigid: &dyn Rigid, body: &Body) {
        let is_resting = rigid.is_resting(self.id);
        // At the step that brings it to rest, it can still have moved.
        if !(is_resting && self.is_resting) {
            self.parts = rigid.parts(self.id);
            self.is_seen = false;
            self.find_middle(body);
        }
        self.is_resting = is_resting;
    }

    fn find_middle(&mut self, body: &Body) {
        if let Some(limp) = limp(body, &self.parts) {
            self.middle = limp.position;
        }
    }

    /// The part nearest to a point, and where that would hit it.
    fn nearest(&self, at: Vec3) -> Option<(usize, Vec3)> {
        let parts = self.parts.iter().zip(&self.boxes).enumerate();
        let points = parts.map(|(i, (part, bounds))| {
            let inside = part.place.inverse().apply(at);
            let point = part.place.apply(inside.clamp(bounds.min, bounds.max));
            (i, point)
        });
        points.min_by(|(_, a), (_, b)| a.distance(at).total_cmp(&b.distance(at)))
    }

    fn push(&self, rigid: &mut dyn Rigid, push: Vec3, at: Option<Vec3>) {
        if push != Vec3::ZERO {
            let part = at.and_then(|at| self.nearest(at));
            rigid.push(self.id, part, push);
        }
    }

    /// How fast its player is, and where. Everything that asks for them finds someone low.
    fn stand_in(&self, state: &mut PlayerState) {
        *state = PlayerState {
            velocity: self.parts.first().map_or(Vec3::ZERO, |part| part.velocity),
            ducked: true,
            jump_held: state.jump_held,
            ..PlayerState::at(self.middle - Vec3::Z * MIDDLE)
        };
    }
}

fn limp(body: &Body, parts: &[Moving]) -> Option<Limp> {
    let places: Vec<Place> = parts.iter().map(|part| part.place).collect();
    body.limp(&places)
}

/// Whether these are the parts of this body, and all about where its joints hold them. Those
/// of a save from a stranger could be anywhere, and looking for walls between them takes long.
fn hangs_together(body: &Body, parts: &[Moving]) -> bool {
    let turns: Vec<Quat> = parts.iter().map(|part| part.place.turn).collect();
    let first = parts.first().map(|part| part.place.position);
    let held = first.and_then(|first| body.limp_from_turns(first, &turns));
    held.is_some_and(|held| {
        let mut pairs = held.bones.iter().zip(parts);
        pairs.all(|((_, held), part)| held.position.distance(part.place.position) < MOST_APART)
    })
}

fn around_all(solids: &[Solid]) -> Bounds {
    let corners = solids.iter().flat_map(|solid| match solid {
        Solid::Box { half, place } => {
            let corner = |i: u8| {
                let side = |bit: u8| if i & bit == 0 { -1.0 } else { 1.0 };
                place.apply(*half * Vec3::new(side(1), side(2), side(4)))
            };
            (0..8).map(corner).collect()
        }
        Solid::Hull(points) => points.clone(),
    });
    let none = Bounds {
        min: Vec3::INFINITY,
        max: Vec3::NEG_INFINITY,
    };
    corners.fold(none, |all, corner| Bounds {
        min: all.min.min(corner),
        max: all.max.max(corner),
    })
}

/// What water and the areas of the map do to a part whose middle is here.
fn around(physics: &dyn Physics, at: Vec3) -> Around {
    let space = Bounds {
        min: at - NEAR,
        max: at + NEAR,
    };
    let force = physics.force(&space, None);
    let weight = Vec3::NEG_Z * GRAVITY * force.gravity;
    let gain = force.push + weight;
    if force.throw != Vec3::ZERO {
        return Around {
            gain,
            drag: THROW_DRAG,
            current: force.throw,
        };
    }
    if let Some(water) = physics.water(at) {
        let covered = (water.depth / COVERED).clamp(0.0, 1.0);
        return Around {
            // It has a current of its own instead of wind.
            gain: weight * (1.0 - LIFT * covered),
            drag: WATER_DRAG * water.drag * covered,
            current: water.current,
        };
    }
    Around {
        gain,
        drag: if force.carry == Vec3::ZERO {
            0.0
        } else {
            CARRY_DRAG
        },
        current: force.carry,
    }
}

impl Server {
    /// Lets players go limp and leave bodies behind when logic says so, and things turn
    /// freely, with this simulation. Without it, they never do. `map` is the one of this server. Call this
    /// before anyone joins and before [`restore`](Self::restore), and again after
    /// [`change_map`](Self::change_map).
    pub fn let_fall(&mut self, backend: Backend, map: &Map) {
        self.falling = Falling {
            rigid: Some((backend.create)(map)),
            poses: vec![Pose::HOME; map.movers.len()],
            tumbling: Tumbling::new(map),
            ..Falling::default()
        };
        self.world.set_falling(true);
        tracing::debug!(simulation = backend.name, "players can fall");
    }

    /// Takes someone's ragdoll away who stands somewhere else now.
    pub(crate) fn get_up(&mut self, player: PlayerId) {
        if self.falling.is_fallen(player) {
            self.falling.forget(player);
            self.world.set_fallen(self.falling.fallen());
        }
    }

    /// Does what logic asked for in the last step of the world. A push on who has fallen
    /// goes to all of their body.
    pub(crate) fn let_players_fall(&mut self) {
        for fall in self.world.falls().to_vec() {
            match fall {
                Fall::Down { player, push, at } => self.fall(player, push, at),
                Fall::Up { player } => self.falling.forget(player),
                Fall::Left {
                    player,
                    state,
                    look,
                    seconds,
                    push,
                    at,
                } => {
                    let start = Start {
                        of: None,
                        state,
                        look,
                        left: (seconds * TICKS_PER_SECOND as f32).ceil() as u32,
                        push,
                        at,
                    };
                    self.start(player, start);
                }
            }
        }
        if let Some(rigid) = &mut self.falling.rigid {
            for ragdoll in &self.falling.ragdolls {
                let known = ragdoll.of.and_then(|id| self.world.player(id));
                let push = known.map_or(Vec3::ZERO, |known| known.push);
                ragdoll.push(rigid.as_mut(), push, None);
            }
        }
    }

    fn fall(&mut self, player: PlayerId, push: Vec3, at: Option<Vec3>) {
        if self.falling.is_fallen(player) {
            let Falling {
                rigid, ragdolls, ..
            } = &mut self.falling;
            let ragdoll = ragdolls.iter().find(|one| one.of == Some(player));
            if let (Some(rigid), Some(ragdoll)) = (rigid, ragdoll) {
                ragdoll.push(rigid.as_mut(), push, at);
            }
            return;
        }
        let known = self.players.iter().flatten().find(|one| one.id == player);
        let Some(known) = known else { return };
        let start = Start {
            of: Some(player),
            state: known.state,
            look: [known.yaw, known.pitch],
            left: 0,
            push,
            at,
        };
        if !self.start(player, start) {
            tracing::debug!("a player can't fall, because nothing of them can move freely");
            return;
        }
        let mut players = self.players.iter_mut().flatten();
        let using = players.find(|one| one.id == player).and_then(|player| {
            // Or others would see them sink while they still stand.
            player.appear(player.state);
            player.using.take()
        });
        self.release(using);
    }

    /// A new ragdoll of how the player is now. Returns whether there is one.
    fn start(&mut self, player: PlayerId, start: Start) -> bool {
        let Some(player) = self.players.iter().flatten().find(|p| p.id == player) else {
            return false;
        };
        let id = player.id;
        let physics = self.physics.borrow();
        let ground = MapGround::new(physics.as_ref());
        let state = &start.state;
        let velocity = state.velocity + self.speed_below(state, physics.as_ref());
        let figure = self.figure_now(player, state, start.look);
        let ground = Some(&ground as &dyn Ground);
        let Some(mut assembly) = self.body.assembly(&figure, ground, velocity) else {
            return false;
        };
        if let Some(lying) = self.falling.of(id) {
            for (part, now) in assembly.parts.iter_mut().zip(&lying.parts) {
                part.moving = *now;
            }
        }
        if start.of.is_none() {
            self.falling.make_room();
        }
        let whose = (start.of, start.left);
        let Some(ragdoll) = self.falling.add(&assembly, whose, self.tick) else {
            return false;
        };
        ragdoll.find_middle(&self.body);
        if let (Some(ragdoll), Some(rigid)) =
            (self.falling.ragdolls.last(), &mut self.falling.rigid)
        {
            ragdoll.push(rigid.as_mut(), start.push, start.at);
        }
        true
    }

    /// How a player looks at this tick who is there and looks there, which others may never
    /// see exactly so.
    fn figure_now(&self, player: &Player, state: &PlayerState, [yaw, pitch]: [f32; 2]) -> Figure {
        let time = tick_time(self.tick);
        let set = self.body.animations();
        let mut ragdolls = self.falling.ragdolls.iter();
        let lying = ragdolls.find(|one| one.of == Some(player.id));
        Figure {
            position: state.position,
            yaw,
            pitch,
            ducked: state.ducked,
            animations: match &player.gait {
                Some(gait) => gait.animations().playing(time),
                None => Animations::new(set, Stride::default(), time).playing(time),
            },
            acting: player.acts.at(set, time),
            item: None,
            limp: lying
                .and_then(|one| limp(&self.body, &one.parts))
                .map(Arc::new),
        }
    }

    /// How fast what a player here stands on takes them along, in metres a second.
    fn speed_below(&self, state: &PlayerState, physics: &dyn Physics) -> Vec3 {
        let all = self.standing().map(|player| Some(player.state));
        let ridden = find_ridden(physics, state, &all.collect::<Vec<_>>());
        let body = ridden
            .and_then(|mover| self.movers.entity(mover))
            .and_then(|entity| self.world.body(entity).ok());
        let Some(motion) = body.map(|body| body.motion) else {
            return Vec3::ZERO;
        };
        let pose = |tick| motion.at(tick, self.world.paths());
        let (from, to) = (pose(self.tick.saturating_sub(1)), pose(self.tick));
        if from.is_gone() || to.is_gone() {
            return Vec3::ZERO;
        }
        from.carry_by(to, state.position) / TICK_SECONDS
    }

    /// Everyone who is in the way of others.
    pub(crate) fn standing(&self) -> impl Iterator<Item = &Player> {
        let players = self.players.iter().flatten();
        players.filter(|player| !self.falling.is_fallen(player.id))
    }

    /// Lets everything fall for one tick, and tells the world and the players where they
    /// are. The movers are where they get to.
    pub(crate) fn move_ragdolls(&mut self) {
        self.follow_things();
        self.falling.follow_movers(self.movers.poses());
        let Some(rigid) = &mut self.falling.rigid else {
            return;
        };
        let physics = self.physics.borrow();
        let things = &self.falling.tumbling;
        rigid.step(TICK_SECONDS, &|id, at| match things.space(id) {
            Some(space) => tumbling::around(physics.as_ref(), at, space),
            None => around(physics.as_ref(), at),
        });
        drop(physics);
        for ragdoll in &mut self.falling.ragdolls {
            ragdoll.follow(rigid.as_ref(), &self.body);
            if ragdoll.of.is_none() {
                ragdoll.left = ragdoll.left.saturating_sub(1);
            }
        }
        self.falling.retain(|ragdoll| {
            ragdoll.of.is_some() || ragdoll.left > 0 && ragdoll.middle.z > BOTTOM
        });
        let mut lost = Vec::new();
        for (index, player) in self.players.iter_mut().enumerate() {
            let Some(player) = player else { continue };
            if let Some(ragdoll) = self.falling.of(player.id) {
                ragdoll.stand_in(&mut player.state);
                if ragdoll.middle.z <= BOTTOM {
                    lost.push(index);
                }
            }
        }
        for index in lost {
            self.start_again(index);
        }
        self.put_things();
        self.world.set_fallen(self.falling.fallen());
    }

    /// A player who has fallen stands at a spawn instead.
    fn start_again(&mut self, index: usize) {
        let start = PlayerState::at(self.choose_spawn().position);
        if let Some(player) = &mut self.players[index] {
            player.appear(start);
            self.falling.forget(player.id);
        }
    }

    /// Makes new ragdolls where the old ones are, because the model of the players changed.
    pub(crate) fn refit_ragdolls(&mut self, old: &Body) {
        let Some(rigid) = &mut self.falling.rigid else {
            return;
        };
        let ragdolls = std::mem::take(&mut self.falling.ragdolls);
        ragdolls.iter().for_each(|ragdoll| rigid.remove(ragdoll.id));
        for ragdoll in ragdolls {
            let figure = limp(old, &ragdoll.parts).map(|limp| lying(Some(limp)));
            let velocity = ragdoll.parts.first().map_or(Vec3::ZERO, |p| p.velocity);
            let assembly = figure.and_then(|f| self.body.assembly(&f, None, velocity));
            let whose = (ragdoll.of, ragdoll.left);
            let new = assembly.and_then(|new| {
                let new = self.falling.add(&new, whose, self.tick)?;
                new.find_middle(&self.body);
                Some(())
            });
            let (None, Some(id)) = (new, ragdoll.of) else {
                continue;
            };
            // Nothing of the new model can fall.
            let index = self.players.iter().position(|p| match p {
                Some(player) => player.id == id,
                None => false,
            });
            let Some(index) = index else { continue };
            let state = self.world.rise(id).then(|| self.world.player(id));
            match (state.flatten().map(|p| p.state), &mut self.players[index]) {
                (Some(state), Some(player)) => player.appear(state),
                _ => self.start_again(index),
            }
        }
        self.world.set_fallen(self.falling.fallen());
    }

    /// Lets saved ragdolls go on. `player` is whoever comes back. Returns whether they have
    /// fallen.
    pub(crate) fn restore_ragdolls(
        &mut self,
        saved: Vec<SavedRagdoll>,
        player: Option<PlayerId>,
    ) -> bool {
        self.falling.retain(|_| false);
        self.restore_things();
        self.falling.follow_movers(self.movers.poses());
        if let Some(rigid) = &mut self.falling.rigid {
            // Nothing is there yet that the movers could push on their way.
            rigid.step(TICK_SECONDS, &|_, _| Around::default());
        }
        for saved in saved {
            // Which parts touch each other at rest does not depend on how they lie now.
            let assembly = self.body.assembly(&lying(None), None, Vec3::ZERO);
            let fits = assembly.filter(|_| hangs_together(&self.body, &saved.parts));
            let of = player.filter(|_| saved.is_player);
            let whose = (of, saved.left);
            let new = fits.and_then(|new| self.falling.add(&new, whose, self.tick));
            let Some(new) = new else {
                tracing::warn!("a body in the saved game is not one of this game, so it is gone");
                continue;
            };
            let id = new.id;
            new.parts = saved.parts;
            new.find_middle(&self.body);
            if let (Some(new), Some(rigid)) =
                (self.falling.ragdolls.last(), &mut self.falling.rigid)
            {
                rigid.set_parts(id, &new.parts);
            }
        }
        self.world.set_fallen(self.falling.fallen());
        player.is_some_and(|player| self.falling.is_fallen(player))
    }
}

/// Someone at the middle of the map who does nothing, and lies so.
fn lying(limp: Option<Limp>) -> Figure {
    Figure {
        position: Vec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        ducked: false,
        animations: Vec::new(),
        acting: Vec::new(),
        item: None,
        limp: limp.map(Arc::new),
    }
}
