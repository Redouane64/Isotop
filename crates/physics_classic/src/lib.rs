// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Movement that feels like Half-Life: quick to start and stop on the ground,
//! steerable in the air, sliding along walls, walking up steps, climbing
//! ladders and swimming.

use box_tree::{Box3, BoxTree};
use glam::Vec3;
use map_api::{Brush, Force, MAX_COORDINATE, Map, Plane, Volume, VolumeKind, under_water};
use modules::{Module, Provides, RegisterError, Registry};
use physics_api::*;

mod turning;
use turning::{Outline, is_straight};

pub const BACKEND: Backend = Backend {
    name: "classic",
    create: |map| Box::new(Classic::new(map)),
};

pub struct ClassicModule;

impl Module for ClassicModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "physics_classic",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Only("physics")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.provide(BACKEND)
    }
}

/// One Half-Life unit, an inch, in metres. The values below are the original's.
const UNIT: f32 = 0.0254;
const GRAVITY: f32 = 800.0 * UNIT;
const MAX_SPEED: f32 = 320.0 * UNIT;
const DUCKED_SPEED: f32 = 0.333;
const FRICTION: f32 = 4.0;
/// Below this speed friction no longer weakens, so players really stop.
const STOP_SPEED: f32 = 100.0 * UNIT;
const ACCELERATION: f32 = 10.0;
/// Speed that can be gained in any one direction while in the air.
const AIR_SPEED: f32 = 30.0 * UNIT;
const JUMP_HEIGHT: f32 = 45.0 * UNIT;
const STEP_HEIGHT: f32 = 18.0 * UNIT;
const CLIMB_SPEED: f32 = 200.0 * UNIT;
/// Speed away from a ladder after jumping off it.
const PUSH_OFF: f32 = 270.0 * UNIT;
/// The part of the speed on land that is left in water.
const SWIM_SPEED: f32 = 0.8;
/// Without any key, swimmers sink slowly.
const SINK_SPEED: f32 = 60.0 * UNIT;
/// Speed up with the jump key.
const RISE_SPEED: f32 = 100.0 * UNIT;
/// Speed up along the edge of the water, until the feet are out of it.
const CLIMB_OUT_SPEED: f32 = 225.0 * UNIT;
/// How far above the surface an edge can be that a swimmer climbs onto. The
/// speed above is enough for a little more.
const CLIMB_OUT_HEIGHT: f32 = 0.65;
/// Swimmers whose eyes are this far below the surface can still climb out.
const UNDER_EDGE: f32 = 0.3;
/// Swimmers are at the edge when it is this close.
const EDGE_REACH: f32 = 0.1;
/// Who holds the head up stays this deep, as a part of the own height.
const FLOATING: f32 = 0.75;
/// Steeper slopes than this are walls: the upward part of their normal.
const WALKABLE: f32 = 0.7;
/// How far below the feet the ground may be.
const GROUND_REACH: f32 = 2.0 * UNIT;
/// Moving up faster than this always leaves the ground.
const LEAVE_GROUND_SPEED: f32 = 180.0 * UNIT;
const MAX_VELOCITY: f32 = 2000.0 * UNIT;
/// Movement stops this far from a surface, so rounding never puts a player in it.
const GAP: f32 = 0.001;
/// Rounding, or a spawn exactly on the floor, still counts as outside.
const TOUCHING: f32 = GAP / 2.0;
/// Coming closer to a surface by less than this in one move is only rounding.
/// Without it, players sliding along a turned wall would hang in the air.
const PARALLEL: f32 = 1e-4;
/// Speed away from a surface after touching it: more than rounding can add up to
/// at the edge of the largest map.
const NUDGE: f32 = 0.004;
/// Half the thickness of a look, so that it can't slip through the seam between
/// two shapes.
const LOOK: f32 = 0.005;

/// How many movers may be elsewhere than in the tree. More of them make every search
/// longer, and fewer mean making the tree more often.
const MAX_STRAYS: usize = 64;
/// Added around movers in the tree, for rounding: `Mover::sweep` calculates from
/// another origin than the search. More than that is at the edge of the largest map.
const MARGIN: f32 = 0.01;

/// Planes of a shape are the same if the cosine between them is at least this.
const SAME: f32 = 0.999_999;

pub struct Classic {
    fixed: Fixed,
    movers: Movers,
    ladders: Vec<Ladder>,
    /// All of the map, as strong as they are now. Ladders are not used.
    volumes: Vec<Volume>,
    /// What can be switched: the volume, what it is in the map, and who switches it, as a
    /// position in `Map::flows`.
    switched: Vec<(usize, VolumeKind, usize)>,
}

struct Ladder {
    bounds: Bounds,
    /// Towards what the player climbs.
    facing: Vec3,
}

/// The shapes that never move.
struct Fixed {
    solids: Vec<Solid>,
    places: BoxTree,
}

impl Fixed {
    fn new(solids: Vec<Solid>) -> Self {
        let places = BoxTree::new(solids.iter().map(|s| (s.bounds.min, s.bounds.max)));
        Self { solids, places }
    }

    /// Exactly like `Solid::sweep` with every shape in turn: the others would do
    /// nothing, and the order decides between shapes that are equally near.
    fn sweep<'a>(&'a self, from: Vec3, to: Vec3, half: Vec3, hit: &mut Hit<'a>) {
        for solid in self.near(&reach(from, to, half)) {
            solid.sweep(from, to, half, hit);
        }
    }

    /// In the order of the map.
    fn near(&self, space: &Bounds) -> impl Iterator<Item = &Solid> {
        let near = self.places.near(space.min, space.max);
        near.into_iter().map(|i| &self.solids[i])
    }
}

/// The shapes of one entity, and where they are now.
struct Mover {
    /// Where the map puts them.
    home: Vec<Solid>,
    /// What it takes to turn each of them.
    outlines: Vec<Outline>,
    /// Turned like `pose`, but not moved. Only used with a turn.
    turned: Vec<Solid>,
    /// Around them, where the map puts them.
    bounds: Bounds,
    /// Around them, turned like `pose`, but not moved.
    around: Bounds,
    pose: Pose,
    /// Where it was lately, and how many seconds ago.
    before: Option<(Pose, f32)>,
    /// It is in `Movers::strays`.
    is_stray: bool,
}

/// All movers, and a quick way to find those near a place.
struct Movers {
    list: Vec<Mover>,
    /// Where they were when it was made. Most lie still, so it stays right for long.
    places: BoxTree,
    /// Those that have moved since.
    strays: Vec<usize>,
}

impl Movers {
    fn new(list: Vec<Mover>) -> Self {
        let places = BoxTree::new(list.iter().map(Mover::space));
        Self {
            list,
            places,
            strays: Vec::new(),
        }
    }

    fn put(&mut self, mover: usize, to: Pose) {
        if let Some(moved) = self.list.get_mut(mover)
            && moved.pose != to
        {
            moved.set_pose(to);
            self.has_moved(mover);
        }
    }

    fn has_moved(&mut self, mover: usize) {
        let moved = &mut self.list[mover];
        moved.before = None;
        if !std::mem::replace(&mut moved.is_stray, true) {
            self.strays.push(mover);
        }
        if self.strays.len() > MAX_STRAYS {
            for mover in self.strays.drain(..) {
                self.list[mover].is_stray = false;
            }
            self.places = BoxTree::new(self.list.iter().map(Mover::space));
        }
    }

    /// In the order of the map, which decides between those that are equally near.
    fn near(&self, space: &Bounds) -> Vec<usize> {
        let mut near = self.places.near(space.min, space.max);
        near.retain(|i| !self.list[*i].is_stray);
        let is_near = |i: &usize| {
            let (min, max) = self.list[*i].space();
            !(space.max.cmplt(min).any() || space.min.cmpgt(max).any())
        };
        near.extend(self.strays.iter().copied().filter(is_near));
        near.sort_unstable();
        near
    }
}

impl Mover {
    /// The box around it, where it is now.
    fn space(&self) -> Box3 {
        let (Bounds { min, max }, place) = (self.around, self.pose.place());
        (min + place - MARGIN, max + place + MARGIN)
    }

    /// Without the place of the pose.
    fn solids(&self) -> &[Solid] {
        match self.pose.is_turned() {
            true => &self.turned,
            false => &self.home,
        }
    }

    fn sweep<'a>(&'a self, from: Vec3, to: Vec3, half: Vec3, hit: &mut Hit<'a>) {
        let place = self.pose.place();
        for solid in self.solids() {
            // As if everything else had moved the other way.
            solid.sweep(from - place, to - place, half, hit);
        }
    }
}

#[derive(Clone)]
struct Solid {
    bounds: Bounds,
    planes: Vec<Plane>,
    /// The normal and the texture of each face. Empty for models, and for what is not
    /// part of the map.
    faces: Vec<(Vec3, usize)>,
}

/// The space in which a moving box can touch something.
fn reach(from: Vec3, to: Vec3, half: Vec3) -> Bounds {
    let reach = half + GAP;
    Bounds {
        min: from.min(to) - reach,
        max: from.max(to) + reach,
    }
}

/// The space in which a player can touch the ground.
fn below_feet(player: &PlayerState) -> Bounds {
    let Bounds { min, max } = player.bounds();
    let (half, down) = ((max - min) / 2.0, Vec3::NEG_Z * GROUND_REACH);
    reach(min + half, min + half + down, half)
}

fn contains(outer: &Bounds, inner: &Bounds) -> bool {
    inner.min.cmpge(outer.min).all() && inner.max.cmple(outer.max).all()
}

/// The first thing in the way of a player's box.
fn sweep<'a>(
    player: &PlayerState,
    by: Vec3,
    shapes: impl Fn(Vec3, Vec3, Vec3, &mut Hit<'a>),
) -> Hit<'a> {
    let bounds = player.bounds();
    let half = (bounds.max - bounds.min) / 2.0;
    let from = bounds.min + half;
    let mut hit = Hit::nothing();
    shapes(from, from + by, half, &mut hit);
    if hit.stuck {
        hit.fraction = 0.0;
    }
    hit
}

struct Hit<'a> {
    /// How much of the way was free, from 0 to 1.
    fraction: f32,
    normal: Vec3,
    solid: Option<&'a Solid>,
    /// The start was already inside something.
    stuck: bool,
}

impl Hit<'_> {
    fn nothing() -> Self {
        Self {
            fraction: 1.0,
            normal: Vec3::ZERO,
            solid: None,
            stuck: false,
        }
    }
}

impl Solid {
    fn new(brush: &Brush) -> Self {
        let (min, max) = brush.bounds();
        let mut planes: Vec<Plane> = brush.faces().iter().map(|f| f.plane).collect();
        // Growing a shape by the size of a box adds faces at its corners and
        // edges. Without these, players would catch on thin air near slopes.
        for axis in Vec3::AXES {
            add_plane(&mut planes, axis, max.dot(axis), SAME);
            add_plane(&mut planes, -axis, -min.dot(axis), SAME);
        }
        let corners: Vec<Vec3> = brush
            .faces()
            .iter()
            .flat_map(|f| f.corners().iter().copied())
            .collect();
        for face in brush.faces() {
            let next = face.corners().iter().cycle().skip(1);
            for (&a, &b) in face.corners().iter().zip(next) {
                for axis in Vec3::AXES {
                    let normal = (b - a).normalize_or_zero().cross(axis);
                    if normal.length() < 0.01 {
                        continue;
                    }
                    for normal in [normal.normalize(), -normal.normalize()] {
                        let distance = normal.dot(a);
                        if corners.iter().all(|c| normal.dot(*c) <= distance + 1e-3) {
                            add_plane(&mut planes, normal, distance, SAME);
                        }
                    }
                }
            }
        }
        let faces = brush.faces().iter();
        let faces = faces.map(|f| (f.plane.normal, f.paint.texture));
        Self {
            bounds: Bounds { min, max },
            planes,
            faces: faces.collect(),
        }
    }

    fn from_box(bounds: &Bounds) -> Self {
        let above = |axis: Vec3| Plane {
            normal: axis,
            distance: bounds.max.dot(axis),
        };
        let below = |axis: Vec3| Plane {
            normal: -axis,
            distance: -bounds.min.dot(axis),
        };
        let [x, y, z] = Vec3::AXES;
        // One list at once is much faster than adding them one by one.
        let planes = vec![above(x), below(x), above(y), below(y), above(z), below(z)];
        Self {
            bounds: *bounds,
            planes,
            faces: Vec::new(),
        }
    }

    /// Of the face that points most in this direction. An added plane counts as
    /// the face next to it.
    fn texture(&self, normal: Vec3) -> Option<usize> {
        let along = |(face, _): &&(Vec3, usize)| face.dot(normal);
        let faces = self.faces.iter();
        let nearest = faces.max_by(|a, b| along(a).total_cmp(&along(b)));
        nearest.map(|(_, texture)| *texture)
    }

    /// Moves a box of the given half size and keeps the nearest hit.
    fn sweep<'a>(&'a self, from: Vec3, to: Vec3, half: Vec3, hit: &mut Hit<'a>) {
        let Bounds { min, max } = reach(from, to, half);
        if max.cmplt(self.bounds.min).any() || min.cmpgt(self.bounds.max).any() {
            return;
        }
        let (mut enter, mut leave) = (f32::MIN, 1.0f32);
        let mut normal = Vec3::ZERO;
        let mut starts_outside = false;
        for plane in &self.planes {
            let distance = plane.distance + plane.normal.abs().dot(half);
            let a = plane.normal.dot(from) - distance;
            let b = plane.normal.dot(to) - distance;
            if a > -TOUCHING {
                let parallel = b >= a || (a - b < PARALLEL && b > 0.0);
                if parallel || b >= GAP {
                    return; // Never gets to this face.
                }
                starts_outside = true;
                let t = (a - GAP) / (a - b);
                if t > enter {
                    (enter, normal) = (t, plane.normal);
                }
            } else if b > 0.0 {
                leave = leave.min(a / (a - b));
            }
        }
        if !starts_outside {
            hit.stuck = true;
        } else if enter < leave && enter < hit.fraction {
            hit.fraction = enter.max(0.0);
            hit.normal = normal;
            hit.solid = Some(self);
        }
    }
}

/// Unless there is one whose cosine with it is at least `same`.
fn add_plane(planes: &mut Vec<Plane>, normal: Vec3, distance: f32, same: f32) {
    if planes.iter().all(|p| p.normal.dot(normal) < same) {
        planes.push(Plane { normal, distance });
    }
}

impl Classic {
    pub fn new(map: &Map) -> Self {
        // The textures of these faces mean nothing.
        let of_model = |brush: &Brush| Solid {
            faces: Vec::new(),
            ..Solid::new(brush)
        };
        let mover = |(i, mover): (usize, &map_api::Mover)| {
            let models = || map.models_of(i).flat_map(|model| &model.brushes);
            let outlines_of_models = models().map(|brush| Outline::new(brush).without_textures());
            let shapes = mover.brushes.iter();
            let (min, max) = map.mover_bounds(i).unwrap_or_default();
            let bounds = Bounds { min, max };
            Mover {
                home: shapes
                    .clone()
                    .map(Solid::new)
                    .chain(models().map(of_model))
                    .collect(),
                outlines: shapes.map(Outline::new).chain(outlines_of_models).collect(),
                turned: Vec::new(),
                bounds,
                around: bounds,
                pose: Pose::HOME,
                before: None,
                is_stray: false,
            }
        };
        let models = map.models.iter().filter(|model| model.mover.is_none());
        let models = models.flat_map(|model| &model.brushes).map(of_model);
        let ladder = |volume: &map_api::Volume| match volume.kind {
            VolumeKind::Ladder { facing } => Some(Ladder {
                bounds: Bounds {
                    min: volume.min,
                    max: volume.max,
                },
                facing,
            }),
            VolumeKind::Water { .. } | VolumeKind::Force(_) => None,
        };
        let flows = map.flows();
        let switched = map.volumes.iter().enumerate().filter_map(|(i, volume)| {
            let flow = flows.binary_search(&volume.switch?).ok()?;
            Some((i, volume.kind, flow))
        });
        Self {
            switched: switched.collect(),
            fixed: Fixed::new(map.brushes.iter().map(Solid::new).chain(models).collect()),
            movers: Movers::new(map.movers.iter().enumerate().map(mover).collect()),
            ladders: map.volumes.iter().filter_map(ladder).collect(),
            volumes: map.volumes.clone(),
        }
    }

    /// Among all shapes but those of the mover `without`.
    fn step(&self, without: Option<usize>) -> Step<'_> {
        Step {
            fixed: &self.fixed,
            movers: &self.movers,
            without,
            ladders: &self.ladders,
            volumes: &self.volumes,
            near: None,
            others: Vec::new(),
            force: Force::default(),
            seconds: 0.0,
        }
    }

    /// Sweeps a player's box through nothing but one mover.
    fn sweep_mover(&self, mover: usize, player: &PlayerState, by: Vec3) -> Hit<'_> {
        sweep(player, by, |from, to, half, hit| {
            self.movers.list[mover].sweep(from, to, half, hit);
        })
    }

    /// Whether this mover is what the player stands on. Of several that are level
    /// with each other, only the first is, or each would carry the player along.
    fn rides(&self, player: &PlayerState, mover: usize) -> bool {
        let (min, max) = self.movers.list[mover].space();
        if !player.on_ground || !below_feet(player).overlaps(&Bounds { min, max }) {
            return false;
        }
        let down = Vec3::NEG_Z * GROUND_REACH;
        let hit = self.sweep_mover(mover, player, down);
        if hit.stuck || hit.fraction == 1.0 || hit.normal.z < WALKABLE {
            return false;
        }
        // Unless the mover is sunk into a floor that is higher.
        let rest = sweep(player, down, |from, to, half, hit| {
            self.fixed.sweep(from, to, half, hit);
        });
        if !rest.stuck && rest.fraction < hit.fraction {
            return false;
        }
        !self
            .movers
            .near(&below_feet(player))
            .into_iter()
            .any(|other| {
                let rest = self.sweep_mover(other, player, down);
                let first = rest.fraction == hit.fraction && other < mover;
                !rest.stuck && (rest.fraction < hit.fraction || first)
            })
    }

    /// Which of these players a mover carries: those on it, and those on their heads.
    /// For each of them, it gives the one below who stands on the mover itself.
    fn riders(&self, mover: usize, players: &[&mut PlayerState]) -> Vec<Option<usize>> {
        let direct = players.iter().enumerate();
        let mut ride: Vec<Option<usize>> = direct
            .map(|(i, p)| self.rides(p, mover).then_some(i))
            .collect();
        let above_rider = |ride: &[Option<usize>], i: usize| {
            let mut below = players.iter().zip(ride).filter(|_| ride[i].is_none());
            below.find_map(|(p, rides)| rides.filter(|_| self.stands_on(players[i], &p.bounds())))
        };
        while let Some((i, below)) =
            (0..players.len()).find_map(|i| Some((i, above_rider(&ride, i)?)))
        {
            ride[i] = Some(below);
        }
        ride
    }

    /// Moves one that has these riders, as `move_movers` does.
    fn move_one(
        &mut self,
        mover: usize,
        to: Pose,
        ride: &[Option<usize>],
        players: &mut [&mut PlayerState],
    ) -> bool {
        let from = self.movers.list[mover].pose;
        if !is_straight(from, to) {
            return self.turn_mover(mover, to, ride, players);
        }
        let by = to.place() - from.place();
        let pushed = players.iter().zip(ride);
        let pushed = pushed.map(|(p, rides)| self.pushed(p, mover, by, rides.is_some()));
        let Some(pushed) = pushed.collect::<Option<Vec<_>>>() else {
            return false;
        };
        for (player, pushed) in players.iter_mut().zip(pushed) {
            **player = pushed;
        }
        self.movers.put(mover, to);
        true
    }

    /// The velocity of the mover under the feet. Zero above anything else.
    fn velocity_below(&self, player: &PlayerState) -> Vec3 {
        let standing = PlayerState {
            on_ground: true,
            ..*player
        };
        self.ridden(&standing).map_or(Vec3::ZERO, |mover| {
            let Mover { before, pose, .. } = &self.movers.list[mover];
            before.map_or(Vec3::ZERO, |(before, seconds)| {
                let by = match is_straight(before, *pose) {
                    true => pose.place() - before.place(),
                    false => before.carry(*pose, player.position) - player.position,
                };
                by / seconds
            })
        })
    }

    /// Where a mover on its way by `by` takes a player, who may ride on it. `None` if
    /// there is no room.
    fn pushed(
        &self,
        player: &PlayerState,
        mover: usize,
        by: Vec3,
        rides: bool,
    ) -> Option<PlayerState> {
        let inside = |position| {
            let player = PlayerState {
                position,
                ..*player
            };
            self.sweep_mover(mover, &player, Vec3::ZERO).stuck
        };
        let start = player.position;
        // Someone who is already inside must be able to get out.
        if self.movers.list[mover].holds(player) || !(inside(start - by) || rides) {
            return Some(*player);
        }
        let others = self.step(Some(mover));
        let hit = others.sweep(player, by);
        let position = start + by * hit.fraction;
        // The mover is not there yet, so this looks where it was. Who goes all the way
        // stays at the same place of it.
        (hit.fraction == 1.0 || !inside(position - by)).then_some(PlayerState {
            position,
            ..*player
        })
    }

    /// The first shape in the way of a small box, passing through those that it
    /// starts in, and whether there are any of those. Only the movers that `wanted`
    /// picks are there.
    fn first_contact(
        &self,
        from: Vec3,
        by: Vec3,
        half: Vec3,
        wanted: impl Fn(usize) -> bool,
    ) -> (Option<Contact>, bool) {
        let mut hit = Hit::nothing();
        self.fixed.sweep(from, from + by, half, &mut hit);
        let mut met = None;
        for i in self.movers.near(&reach(from, from + by, half)) {
            if !wanted(i) {
                continue;
            }
            let before = hit.fraction;
            self.movers.list[i].sweep(from, from + by, half, &mut hit);
            if hit.fraction < before {
                met = Some(i);
            }
        }
        let contact = hit.solid.map(|solid| Contact {
            share: hit.fraction,
            normal: hit.normal,
            mover: met,
            texture: solid.texture(hit.normal),
        });
        (contact, hit.stuck)
    }
}

/// How a player is in water. Swimmers have more than half of their body in it.
fn wet(volumes: &[Volume], player: &PlayerState) -> Option<Wet> {
    if volumes.is_empty() {
        return None;
    }
    let half = player.bounds().max.z - player.position.z;
    let half = Vec3::Z * half / 2.0;
    let middle = under_water(volumes, player.position + half);
    let feet = under_water(volumes, player.position);
    // The water can also begin above the feet.
    let deepest = middle.map(|water| (water.volume, water.depth + half.z));
    let (volume, feet) = deepest.or(feet.map(|water| (water.volume, water.depth)))?;
    let VolumeKind::Water { liquid, .. } = volumes[volume].kind else {
        return None;
    };
    Some(Wet {
        volume,
        liquid,
        feet,
        eyes: under_water(volumes, player.eye()).map_or(0.0, |water| water.depth),
        swims: middle.is_some(),
    })
}

impl Classic {
    /// Like `first_contact`, but nothing moves that starts inside a shape.
    fn first_or_stuck(
        &self,
        from: Vec3,
        by: Vec3,
        half: Vec3,
        wanted: impl Fn(usize) -> bool,
    ) -> Option<Contact> {
        let (contact, stuck) = self.first_contact(from, by, half, wanted);
        if stuck {
            return Some(Contact {
                share: 0.0,
                normal: Vec3::ZERO,
                mover: None,
                texture: None,
            });
        }
        contact
    }
}

/// One player's step: the world, and the others who are in the way.
struct Step<'a> {
    fixed: &'a Fixed,
    movers: &'a Movers,
    /// A mover that is not in the way.
    without: Option<usize>,
    ladders: &'a [Ladder],
    volumes: &'a [Volume],
    /// A space with all fixed shapes and movers near it, to search only once for the
    /// many short ways of one step.
    near: Option<(Bounds, Vec<&'a Solid>, Vec<usize>)>,
    others: Vec<Solid>,
    /// Where the player was at first.
    force: Force,
    seconds: f32,
}

impl Step<'_> {
    /// Sweeps the player's box by `by`.
    fn sweep(&self, player: &PlayerState, by: Vec3) -> Hit<'_> {
        self.sweep_thinner(player, by, 0.0)
    }

    /// The same for a box that is smaller by this much on each side, so that it doesn't get
    /// caught on what it only touches.
    fn sweep_thinner(&self, player: &PlayerState, by: Vec3, less: f32) -> Hit<'_> {
        sweep(player, by, |from, to, half, hit| {
            let half = half - less;
            let space = reach(from, to, half);
            let found;
            let movers = match &self.near {
                Some((near, solids, movers)) if contains(near, &space) => {
                    for solid in solids {
                        solid.sweep(from, to, half, hit);
                    }
                    movers
                }
                _ => {
                    self.fixed.sweep(from, to, half, hit);
                    found = self.movers.near(&space);
                    &found
                }
            };
            for solid in &self.others {
                solid.sweep(from, to, half, hit);
            }
            for mover in movers.iter().filter(|i| Some(**i) != self.without) {
                self.movers.list[*mover].sweep(from, to, half, hit);
            }
        })
    }

    fn fits(&self, player: &PlayerState) -> bool {
        !self.sweep(player, Vec3::ZERO).stuck
    }

    /// How a player is in water, with its drag and its current.
    fn wet(&self, player: &PlayerState) -> Option<(Wet, f32, Vec3)> {
        let wet = wet(self.volumes, player)?;
        match self.volumes[wet.volume].kind {
            VolumeKind::Water { drag, current, .. } => Some((wet, drag, current)),
            VolumeKind::Ladder { .. } | VolumeKind::Force(_) => None,
        }
    }

    /// Returns where the player touches the ground, which goes up by `rising` metres a
    /// second.
    fn find_ground(&self, player: &mut PlayerState, rising: f32) -> Option<Hit<'_>> {
        // Who walks up a ramp beside a ladder also moves up, but from the ground.
        let was_on_ground = std::mem::take(&mut player.on_ground);
        let climbs = !was_on_ground && player.velocity.z > 0.0 && self.ladder(player).is_some();
        // Only a jump or a push leads away from the ground, not a walk to ground that
        // moves in another way.
        let rising = if was_on_ground { 0.0 } else { rising };
        let up = player.velocity.z - rising;
        if climbs || up > LEAVE_GROUND_SPEED {
            return None;
        }
        let swims = self.wet(player).is_some_and(|(wet, ..)| wet.swims);
        if swims && up > 2.0 * NUDGE {
            return None;
        }
        let down = Vec3::NEG_Z * GROUND_REACH;
        let mut hit = self.sweep(player, down);
        if hit.stuck {
            self.free(player);
            hit = self.sweep(player, down);
        }
        let flies = self.force.throw.z > 0.0 || !swims && self.force.lifts(GRAVITY);
        if flies || hit.stuck || hit.fraction == 1.0 {
            return None;
        }
        if hit.normal.z >= WALKABLE {
            player.on_ground = true;
            if !swims {
                player.position += down * hit.fraction;
            }
        } else if up <= 0.0 {
            player.on_ground = self.is_wedged(player);
        }
        player.on_ground.then_some(hit)
    }

    /// Whether steep slopes hold the player from several sides: nothing is
    /// level enough to stand on, but the player cannot fall either.
    fn is_wedged(&self, player: &PlayerState) -> bool {
        let fall = GRAVITY * self.force.gravity * self.seconds;
        let mut falling = *player;
        falling.velocity = Vec3::NEG_Z * fall;
        self.slide(&mut falling);
        player.position.z - falling.position.z < 0.1 * fall * self.seconds
    }

    /// Rounding can add up until a player is barely inside a shape and cannot
    /// move. This is far too little to get through one.
    fn free(&self, player: &mut PlayerState) {
        for i in 0..27 {
            let side = |n: i32| (n % 3 - 1) as f32;
            let mut moved = *player;
            moved.position += Vec3::new(side(i), side(i / 3), side(i / 9)) * 2.0 * GAP;
            if self.fits(&moved) {
                *player = moved;
                return;
            }
        }
    }

    fn duck(&self, player: &mut PlayerState, wanted: bool) {
        if wanted == player.ducked {
            return;
        }
        let mut changed = *player;
        changed.ducked = wanted;
        // In the air the legs are pulled up instead of the head going down,
        // which lets players jump onto higher ledges.
        if !player.on_ground {
            let shift = (STANDING_HEIGHT - DUCKED_HEIGHT) / 2.0;
            changed.position.z += if wanted { shift } else { -shift };
        }
        if wanted || self.fits(&changed) {
            *player = changed;
        }
    }

    /// The ladder that the player is at. Of several, the one that ends highest, so
    /// that a ladder can go on where another ends.
    fn ladder(&self, player: &PlayerState) -> Option<&Ladder> {
        let mut bounds = player.bounds();
        // Still holds someone who has climbed to its top.
        bounds.min.z -= 2.0 * GAP;
        let ladders = self.ladders.iter();
        ladders
            .filter(|ladder| ladder.bounds.overlaps(&bounds))
            .max_by(|a, b| a.bounds.max.z.total_cmp(&b.bounds.max.z))
    }

    /// How fast the player moves on a ladder. `None` for someone who stands on
    /// the ground and wants to walk there.
    fn climb(&self, player: &PlayerState, command: &Command, ladder: &Ladder) -> Option<Vec3> {
        let (sin, cos) = command.yaw.sin_cos();
        let right = Vec3::new(sin, -cos, 0.0) * f32::from(command.side);
        let forward = command.direction() * f32::from(command.forward);
        let wish = ((forward + right) / 127.0).clamp_length_max(1.0);
        let toward = wish.dot(ladder.facing);
        // Moving towards the ladder leads up, and away from it leads down.
        let up = wish.z + toward;
        let left = ladder.bounds.max.z + GAP - player.position.z;
        if player.on_ground {
            let passes_by = toward < 0.5 * wish.truncate().length();
            if passes_by || up <= 0.0 || left < GROUND_REACH {
                return None;
            }
        }
        let speed = match player.ducked {
            true => CLIMB_SPEED * DUCKED_SPEED,
            false => CLIMB_SPEED,
        };
        // What leads towards the ladder stays, so that the player moves onto the
        // ledge as soon as nothing is in the way.
        let along = wish - ladder.facing * toward.min(0.0);
        // Stops exactly at the top. Climbing past it would end in a fall.
        let most = if left > GAP { left / self.seconds } else { 0.0 };
        Some((along * speed).with_z((up * speed).min(most)))
    }

    fn friction(&self, player: &mut PlayerState) {
        let speed = player.velocity.length();
        if speed > 0.0 {
            let drop = speed.max(STOP_SPEED) * FRICTION * self.seconds;
            player.velocity *= (speed - drop).max(0.0) / speed;
        }
    }

    /// How fast someone wants to go who swims.
    fn swim(&self, player: &PlayerState, command: &Command, wet: &Wet) -> Vec3 {
        let (sin, cos) = command.yaw.sin_cos();
        let right = Vec3::new(sin, -cos, 0.0) * f32::from(command.side);
        let forward = command.direction() * f32::from(command.forward);
        let mut wish = ((forward + right) / 127.0).clamp_length_max(1.0);
        wish *= MAX_SPEED * SWIM_SPEED;
        if player.ducked {
            wish *= DUCKED_SPEED;
        }
        if command.jump {
            wish.z = wish.z.max(RISE_SPEED);
        } else if wish == Vec3::ZERO {
            wish.z = -SINK_SPEED;
        }
        // Holds the head above the surface, and does not jump out of it.
        let height = player.bounds().max.z - player.position.z;
        let left = (wet.feet - FLOATING * height).max(0.0);
        wish.z = wish.z.min(left / self.seconds);
        wish
    }

    /// The way over the edge that someone in water pushes against, if they can climb
    /// onto it.
    fn way_out(&self, player: &PlayerState, command: &Command, wet: &Wet) -> Option<Vec3> {
        // Those who already climb go on until their feet are out.
        let climbs = (player.velocity.z - CLIMB_OUT_SPEED).abs() < NUDGE;
        if player.on_ground && !wet.swims || !(wet.swims || climbs) || wet.eyes > UNDER_EDGE {
            return None;
        }
        let (sin, cos) = command.yaw.sin_cos();
        let forward = Vec3::new(cos, sin, 0.0) * f32::from(command.forward);
        let right = Vec3::new(sin, -cos, 0.0) * f32::from(command.side);
        let way = (forward + right).normalize_or_zero();
        // Not those who dive away below the edge.
        if way == Vec3::ZERO || command.pitch < -0.8 {
            return None;
        }
        let wall = self.sweep(player, way * EDGE_REACH);
        let inward = -wall.normal.with_z(0.0).normalize_or_zero();
        if wall.stuck || wall.fraction == 1.0 || wall.normal.z > WALKABLE || way.dot(inward) < 0.5 {
            return None;
        }
        let up = Vec3::Z * (wet.feet + CLIMB_OUT_HEIGHT);
        let mut high = *player;
        high.position += up * self.sweep(player, up).fraction;
        let over = self.sweep(&high, inward * PLAYER_WIDTH / 2.0);
        (over.fraction == 1.0).then_some(inward)
    }

    /// Moves along surfaces instead of stopping at them.
    fn slide(&self, player: &mut PlayerState) {
        let mut left = self.seconds;
        let mut surfaces: Vec<Vec3> = Vec::new();
        for _ in 0..4 {
            if player.velocity.length_squared() < 1e-8 {
                return;
            }
            let by = player.velocity * left;
            let hit = self.sweep(player, by);
            if hit.stuck {
                player.velocity = Vec3::ZERO;
                return;
            }
            player.position += by * hit.fraction;
            if hit.fraction == 1.0 {
                return;
            }
            left *= 1.0 - hit.fraction;
            surfaces.push(hit.normal);
            player.velocity = redirect(player.velocity, &surfaces);
        }
    }

    fn walk(&self, player: &mut PlayerState) {
        let start = *player;
        self.slide(player);
        let low = *player;

        // Try the same again from one step higher, then settle down.
        let mut high = start;
        let up = Vec3::Z * STEP_HEIGHT;
        high.position += up * self.sweep(&high, up).fraction;
        self.slide(&mut high);
        let hit = self.sweep(&high, -up);
        high.position -= up * hit.fraction;
        let landed = !hit.stuck && (hit.fraction == 1.0 || hit.normal.z >= WALKABLE);

        let distance = |p: &PlayerState| (p.position - start.position).truncate().length_squared();
        if landed && distance(&high) > distance(&low) {
            high.velocity.z = low.velocity.z;
            *player = high;
        }
    }
}

/// The part of a velocity that runs along every surface touched so far.
fn redirect(velocity: Vec3, surfaces: &[Vec3]) -> Vec3 {
    let along = |v: Vec3, normal: Vec3| v - normal * (v.dot(normal) - NUDGE);
    let is_free = |v: Vec3| surfaces.iter().all(|n| v.dot(*n) >= -2.0 * NUDGE);
    for &normal in surfaces {
        let v = along(velocity, normal);
        if is_free(v) {
            return v;
        }
    }
    // In a crease between two surfaces, only the crease's own direction is left.
    for (i, a) in surfaces.iter().enumerate() {
        for b in &surfaces[i + 1..] {
            let crease = a.cross(*b).normalize_or_zero();
            let v = crease * crease.dot(velocity);
            if is_free(v) {
                return v;
            }
        }
    }
    Vec3::ZERO
}

fn accelerate(velocity: &mut Vec3, direction: Vec3, wanted: f32, limit: f32, seconds: f32) {
    let missing = wanted.min(limit) - velocity.dot(direction);
    if missing > 0.0 {
        *velocity += direction * missing.min(ACCELERATION * wanted * seconds);
    }
}

impl Physics for Classic {
    fn move_player(
        &self,
        player: &mut PlayerState,
        command: &Command,
        others: &[Bounds],
        seconds: f32,
    ) -> Touched {
        let _time = measurements::time("physics_classic");
        let here = player.bounds();
        // Enough for nearly every step. Longer ways are searched one by one.
        let margin = STEP_HEIGHT + GROUND_REACH + player.velocity.abs() * seconds;
        let near = Bounds {
            min: here.min - margin,
            max: here.max + margin,
        };
        let step = Step {
            near: Some((
                near,
                self.fixed.near(&near).collect(),
                self.movers.near(&near),
            )),
            // Players who already overlap must be able to walk apart.
            others: others
                .iter()
                .filter(|o| !o.overlaps(&here))
                .map(Solid::from_box)
                .collect(),
            force: self.force(&here, None),
            seconds,
            ..self.step(None)
        };
        // The mover under the player has gone on already and taken them along. So the
        // velocity of someone on the ground is relative to it during the whole step,
        // even if they jump. `frame` is what the velocity is relative to.
        let find_ground = |player: &mut PlayerState, frame: Vec3| {
            let below = self.velocity_below(player);
            let hit = step.find_ground(player, below.z - frame.z);
            let now = if player.on_ground { below } else { Vec3::ZERO };
            if now != frame {
                player.velocity += frame - now;
            }
            (hit, now)
        };
        let frame = match player.on_ground {
            true => self.velocity_below(player),
            false => Vec3::ZERO,
        };
        // It has not taken along someone in the air, who may be about to land on it. So
        // look for the ground at the same place of it.
        let gone_on = match player.on_ground {
            true => Vec3::ZERO,
            false => self.velocity_below(player).with_z(0.0),
        };
        let mut landing = PlayerState {
            velocity: gone_on,
            ..*player
        };
        if gone_on != Vec3::ZERO {
            step.walk(&mut landing);
        }
        landing.velocity = player.velocity;
        let (_, mut frame) = find_ground(&mut landing, frame);
        if landing.on_ground || gone_on == Vec3::ZERO {
            *player = landing;
        }
        step.duck(player, command.duck);

        let wet = step.wet(player);
        let swims = wet.is_some_and(|(wet, ..)| wet.swims);
        let mut ladder = step.ladder(player);
        player.off_ladder &= ladder.is_some() && !player.on_ground;
        let is_thrown = step.force.throw != Vec3::ZERO;
        player.off_ladder |= is_thrown && ladder.is_some();
        if player.off_ladder {
            ladder = None;
        }
        if command.jump && !player.jump_held {
            if player.on_ground && !swims {
                player.velocity.z = (2.0 * GRAVITY * JUMP_HEIGHT).sqrt();
                player.on_ground = false;
                ladder = None;
            } else if let Some(ladder) = ladder.take() {
                player.velocity = ladder.facing * -PUSH_OFF;
                player.off_ladder = true;
            }
        }
        player.jump_held = command.jump;
        player.velocity = step.force.thrown(player.velocity);

        let (sin, cos) = command.yaw.sin_cos();
        let forward = Vec3::new(cos, sin, 0.0) * f32::from(command.forward);
        let right = Vec3::new(sin, -cos, 0.0) * f32::from(command.side);
        let wish = (forward + right) / 127.0;
        let direction = wish.normalize_or_zero();
        let mut speed = wish.length().min(1.0) * MAX_SPEED;
        if player.ducked {
            speed *= DUCKED_SPEED;
        }
        let mut current = step.force.drift();
        if let Some((wet, drag, flow)) = wet
            && player.on_ground
        {
            // The deeper the water, the more it does.
            let half = (player.bounds().max.z - player.position.z) / 2.0;
            let share = (wet.feet / half).clamp(0.0, 1.0);
            speed *= 1.0 - share * (1.0 - (SWIM_SPEED / drag).min(1.0));
            current += flow.with_z(0.0) * share;
        }

        let climbing = ladder.and_then(|ladder| step.climb(player, command, ladder));
        if let Some(velocity) = climbing {
            player.on_ground = false;
            (player.velocity, frame) = (velocity, Vec3::ZERO);
            step.slide(player);
            // Only a trace of the way up, which tells `find_ground` that the player
            // climbs. More would throw whoever ducks at the top or leaves sideways.
            player.velocity.z = player.velocity.z.min(NUDGE);
        } else if let Some((wet, ..)) = wet
            && !is_thrown
            && let Some(inward) = step.way_out(player, command, &wet)
        {
            player.on_ground = false;
            // Not along the edge, or steering in the air would not lead over it.
            player.velocity = (inward * AIR_SPEED).with_z(CLIMB_OUT_SPEED);
            frame = Vec3::ZERO;
            step.slide(player);
            // The wall doesn't slow this down, and `way_out` knows it again.
            player.velocity.z = CLIMB_OUT_SPEED;
        } else if let Some((wet, drag, current)) = wet
            && swims
        {
            let wish = step.swim(player, command, &wet);
            let wanted = wish.length();
            // Everything is relative to the water.
            let own = &mut player.velocity;
            *own -= current;
            *own *= (1.0 - FRICTION * drag * seconds).max(0.0);
            let direction = wish.normalize_or_zero();
            accelerate(own, direction, wanted, wanted / drag, seconds);
            *own += current;
            // Nobody shoots out of the water by swimming, but a push can do it.
            let height = player.bounds().max.z - player.position.z;
            let left = (wet.feet - FLOATING * height).max(0.0);
            if player.velocity.z <= MAX_SPEED * SWIM_SPEED + current.z {
                player.velocity.z = player.velocity.z.min(left / seconds);
            }
            step.walk(player);
        } else if player.on_ground {
            player.velocity.z = 0.0;
            player.velocity -= current;
            step.friction(player);
            accelerate(&mut player.velocity, direction, speed, speed, seconds);
            player.velocity += current;
            step.walk(player);
        } else {
            accelerate(&mut player.velocity, direction, speed, AIR_SPEED, seconds);
            // Half before and half after moving gives the same jump height at
            // every step length.
            let Force { push, gravity, .. } = step.force;
            let gain = (push - Vec3::Z * GRAVITY * gravity) * seconds;
            player.velocity = (player.velocity + gain / 2.0).clamp_length_max(MAX_VELOCITY);
            step.slide(player);
            player.velocity += gain / 2.0;
        }
        let (ground, _) = find_ground(player, frame);
        player.velocity = player.velocity.clamp_length_max(MAX_VELOCITY);
        if player.on_ground {
            player.velocity.z = 0.0;
        }
        Touched {
            ground: ground.and_then(|hit| hit.solid?.texture(hit.normal)),
        }
    }

    fn move_movers(&mut self, moves: &[(usize, Pose)], players: &mut [&mut PlayerState]) -> bool {
        let _time = measurements::time("physics_classic");
        let places = self.movers.list.len();
        let known = || moves.iter().filter(|(mover, _)| *mover < places);
        // Before the first one moves, or who stands on two would be carried twice.
        let rides: Vec<_> = known().map(|(i, _)| self.riders(*i, players)).collect();
        // One alone never leaves anything half done.
        let before = (moves.len() > 1).then(|| {
            let poses = known().map(|(mover, _)| (*mover, self.movers.list[*mover].pose));
            let players = players.iter().map(|player| **player);
            (poses.collect::<Vec<_>>(), players.collect::<Vec<_>>())
        });
        let has_room = known()
            .zip(rides)
            .all(|((mover, to), ride)| self.move_one(*mover, *to, &ride, players));
        if let Some((poses, states)) = before.filter(|_| !has_room) {
            for (mover, pose) in poses {
                self.movers.put(mover, pose);
            }
            for (player, state) in players.iter_mut().zip(states) {
                **player = state;
            }
        }
        has_room
    }

    fn sweep_mover(
        &self,
        mover: usize,
        pose: Pose,
        by: Vec3,
        without: Option<usize>,
    ) -> Option<Contact> {
        let Bounds { min, max } = self.movers.list.get(mover)?.around(pose);
        let (from, half) = ((min + max) / 2.0 + pose.place(), (max - min) / 2.0);
        let wanted = |other| other != mover && Some(other) != without;
        self.first_or_stuck(from, by, half, wanted)
    }

    fn sunk_into(&self, mover: usize, pose: Pose, most: f32) -> Option<(usize, f32)> {
        let list = &self.movers.list;
        let Bounds { min, max } = list.get(mover)?.around(pose);
        let (to, half) = ((min + max) / 2.0 + pose.place(), (max - min) / 2.0);
        let from = to + Vec3::Z * most;
        let near = self.movers.near(&reach(from, to, half)).into_iter();
        let sunk = near.filter(|other| *other != mover).filter_map(|other| {
            let mut hit = Hit::nothing();
            list[other].sweep(from, to, half, &mut hit);
            let lies = !hit.stuck && hit.fraction < 1.0 && hit.normal.z >= WALKABLE;
            lies.then_some((other, most * (1.0 - hit.fraction)))
        });
        sunk.max_by(|a, b| a.1.total_cmp(&b.1))
    }

    fn is_in_mover(&self, mover: usize, other: usize) -> bool {
        let list = &self.movers.list;
        let (Some(mover), Some(other)) = (list.get(mover), list.get(other)) else {
            return false;
        };
        let Bounds { min, max } = other.around;
        let half = ((max - min) / 2.0 - 2.0 * GAP).max(Vec3::ZERO);
        let from = (min + max) / 2.0 + other.pose.place();
        let mut hit = Hit::nothing();
        mover.sweep(from, from, half, &mut hit);
        hit.stuck
    }

    fn water(&self, point: Vec3) -> Option<WaterHere> {
        let found = under_water(&self.volumes, point)?;
        match self.volumes[found.volume].kind {
            VolumeKind::Water { drag, current, .. } => Some(WaterHere {
                depth: found.depth,
                drag,
                current,
            }),
            VolumeKind::Ladder { .. } | VolumeKind::Force(_) => None,
        }
    }

    fn force(&self, space: &Bounds, without: Option<usize>) -> Force {
        let here = self.volumes.iter().filter_map(|volume| {
            let VolumeKind::Force(force) = volume.kind else {
                return None;
            };
            let Volume { min, max, .. } = *volume;
            let Some(mover) = volume.mover else {
                return Bounds { min, max }.overlaps(space).then_some(force);
            };
            let pose = self.movers.list.get(mover)?.pose;
            let is_here = Some(mover) != without && pose.reaches(Bounds { min, max }, space);
            is_here.then(|| Force {
                push: pose.turn() * force.push,
                throw: pose.turn() * force.throw,
                carry: pose.turn() * force.carry,
                gravity: force.gravity,
            })
        });
        here.sum()
    }

    fn set_strengths(&mut self, strengths: &[f32]) {
        for (volume, kind, flow) in &self.switched {
            let strength = strengths.get(*flow).copied().unwrap_or(1.0);
            self.volumes[*volume].kind = kind.scaled(strength);
        }
    }

    fn place_mover(&mut self, mover: usize, to: Pose) {
        self.movers.put(mover, to);
    }

    fn set_before(&mut self, mover: usize, before: Pose, seconds: f32) {
        if let Some(mover) = self.movers.list.get_mut(mover) {
            mover.before = Some((before, seconds));
        }
    }

    fn stands_on(&self, player: &PlayerState, below: &Bounds) -> bool {
        if !player.on_ground || !below_feet(player).overlaps(below) {
            return false;
        }
        let down = Vec3::NEG_Z * GROUND_REACH;
        let below = Solid::from_box(below);
        let hit = sweep(player, down, |from, to, half, hit| {
            below.sweep(from, to, half, hit);
        });
        // Unless a floor is as high as the head.
        !hit.stuck
            && hit.normal.z >= WALKABLE
            && self.step(None).sweep(player, down).fraction > hit.fraction
    }

    fn carry(&self, from: &Bounds, by: Vec3, players: &mut [&mut PlayerState]) {
        let mut left: Vec<usize> = (0..players.len()).collect();
        let mut gone = vec![(*from, by)];
        while let Some((below, by)) = gone.pop() {
            let above = |i: &mut usize| self.stands_on(players[*i], &below);
            for i in left.extract_if(.., above).collect::<Vec<_>>() {
                let here = players[i].bounds();
                let others = players.iter().filter(|other| {
                    // Whoever is on this one's head comes along later.
                    !other.bounds().overlaps(&here) && !self.stands_on(other, &here)
                });
                let step = Step {
                    others: others.map(|p| Solid::from_box(&p.bounds())).collect(),
                    ..self.step(None)
                };
                let by = by * step.sweep(players[i], by).fraction;
                players[i].position += by;
                gone.push((here, by));
            }
        }
    }

    fn ridden(&self, player: &PlayerState) -> Option<usize> {
        let mut near = self.movers.near(&below_feet(player)).into_iter();
        near.find(|mover| self.rides(player, *mover))
    }

    fn wet(&self, player: &PlayerState) -> Option<Wet> {
        wet(&self.volumes, player)
    }

    fn sweep(&self, from: Vec3, by: Vec3, half: Vec3) -> Option<Contact> {
        self.first_or_stuck(from, by, half, |_| true)
    }

    fn looked_at(&self, from: Vec3, by: Vec3) -> Option<usize> {
        self.sweep(from, by, Vec3::splat(LOOK))?.mover
    }

    fn check_start(&self, position: Vec3) -> Result<(), BadStart> {
        let step = self.step(None);
        let to_the_bottom = Vec3::NEG_Z * 2.0 * MAX_COORDINATE;
        let hit = step.sweep(&PlayerState::at(position), to_the_bottom);
        if hit.stuck {
            Err(BadStart::Blocked)
        } else if hit.fraction == 1.0 {
            Err(BadStart::NoFloor)
        } else {
            Ok(())
        }
    }

    fn trace(&self, from: Vec3, by: Vec3) -> Option<Contact> {
        self.first_contact(from, by, Vec3::splat(LOOK), |_| true).0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    mod turning;

    const TICK: f32 = 1.0 / 60.0;
    const RUN: Command = Command {
        forward: 127,
        side: 0,
        yaw: 0.0,
        pitch: 0.0,
        jump: false,
        duck: false,
        use_key: false,
    };

    /// A floor from -10 to 10 with walls, and whatever the test adds.
    fn world(extra: &str) -> Classic {
        let text = format!(
            "isotope-map 1
            spawn at 0 0 0
            box min -10 -10 -1 max 10 10 0 texture a
            box min -10 -10 5 max 10 10 6 texture a
            box min 9 -10 0 max 10 10 5 texture a
            box min -10 -10 0 max -9 10 5 texture a
            box min -9 9 0 max 9 10 5 texture a
            box min -9 -10 0 max 9 -9 5 texture a
            {extra}"
        );
        Classic::new(&map_text::parse(text.as_bytes()).unwrap())
    }

    fn walk(world: &Classic, from: Vec3, command: Command, ticks: u32) -> PlayerState {
        let mut player = PlayerState::at(from);
        for _ in 0..ticks {
            world.move_player(&mut player, &command, &[], TICK);
        }
        player
    }

    #[test]
    fn running_reaches_full_speed_and_stops_without_input() {
        let world = world("");
        let mut player = walk(&world, Vec3::new(-8.0, 0.0, 0.0), RUN, 60);
        assert!((player.velocity.x - MAX_SPEED).abs() < 0.01);
        assert!(player.on_ground);
        for _ in 0..60 {
            world.move_player(&mut player, &Command::default(), &[], TICK);
        }
        assert_eq!(player.velocity, Vec3::ZERO);
    }

    #[test]
    fn a_move_tells_what_the_player_stands_on() {
        let world = world(
            "box min 2 -9 0 max 5 9 0.3 texture wood
            wedge min 5 -9 0 max 8 9 1.5 texture metal rises -x",
        );
        let ground = |x, y, z, others: &[Bounds]| {
            let mut player = PlayerState::at(Vec3::new(x, y, z));
            let touched = world.move_player(&mut player, &Command::default(), others, TICK);
            assert_eq!(player.on_ground, z < 4.0);
            touched.ground
        };
        assert_eq!(ground(0.0, 0.0, 0.0, &[]), Some(0));
        assert_eq!(ground(3.0, 0.0, 0.3, &[]), Some(1));
        // The upper edge of the slope is an added plane.
        assert_eq!(ground(6.5, 0.0, 0.96, &[]), Some(2));
        assert_eq!(ground(0.0, 0.0, 4.0, &[]), None);
        let other = PlayerState::at(Vec3::ZERO).bounds();
        assert_eq!(ground(0.0, 0.0, STANDING_HEIGHT, &[other]), None);
    }

    #[test]
    fn a_line_tells_what_it_hits() {
        let map = "isotope-map 1
            spawn at 0 0 0
            box min -10 -10 -1 max 10 10 0 texture floor
            entity door name door
            box min 2 -1 0 max 3 1 2 texture wood entity door";
        let map = map_text::parse(map.as_bytes()).unwrap();
        let mut world = Classic::new(&map);
        let hit = |world: &Classic, from: Vec3, by| {
            let texture = world.trace(from, by)?.texture?;
            Some(map.textures[texture].clone())
        };
        let eye = Vec3::new(0.0, 0.0, 1.0);
        let (ahead, down) = (Vec3::X * 5.0, Vec3::NEG_Z * 5.0);
        assert_eq!(hit(&world, eye, ahead).as_deref(), Some("wood"));
        assert_eq!(hit(&world, eye, down).as_deref(), Some("floor"));
        assert_eq!(hit(&world, eye, -ahead), None);
        world.place_mover(0, (Vec3::Y * 5.0).into());
        assert_eq!(hit(&world, eye, ahead), None);
        let model = with_model("box");
        assert_eq!(model.trace(eye.with_z(0.2), ahead).unwrap().texture, None);
    }

    /// A box of 0.4 metres on each side at 3 0 0, as a model of a map.
    fn with_model(solid: &str) -> Classic {
        let text = format!(
            "isotope-map 1
            spawn at 0 0 0
            box min -10 -10 -1 max 10 10 0 texture a
            model crate at 3 0 0 solid {solid}"
        );
        let mut map = map_text::parse(text.as_bytes()).unwrap();
        let corners = [-0.2, 0.2].map(|x| [-0.2, 0.2].map(|y| [0.0, 0.4].map(|z| [x, y, z])));
        let corners = corners.as_flattened().as_flattened().iter();
        let reach = map_api::Reach::of(corners.map(|p| Vec3::from(*p))).unwrap();
        for model in &mut map.models {
            model.brushes.extend(reach.place(model));
        }
        Classic::new(&map)
    }

    #[test]
    fn models_are_solid_unless_the_map_says_otherwise() {
        let along = |world: &Classic, z: f32| {
            let (from, by) = (Vec3::Z * z, Vec3::X * 6.0);
            let hits = [
                world.sweep(from, by, Vec3::splat(0.05)),
                world.trace(from, by),
            ];
            hits.map(|hit| hit.map(|hit| (hit.normal, hit.mover)))
        };
        let duck = Command { duck: true, ..RUN };
        for solid in ["hull", "box"] {
            let world = with_model(solid);
            assert_eq!(along(&world, 0.2), [Some((Vec3::NEG_X, None)); 2]);
            assert_eq!(along(&world, 0.6), [None; 2]);
            // It is low enough to walk onto, and gives footing, but no texture.
            let mut player = PlayerState::at(Vec3::new(3.0, 0.0, 0.4));
            let touched = world.move_player(&mut player, &Command::default(), &[], TICK);
            assert!(player.on_ground && (player.position.z - 0.4).abs() < 0.01);
            assert_eq!(touched.ground, None);
            assert!(walk(&world, Vec3::X * 1.5, duck, 45).position.z > 0.39);
            let inside = world.check_start(Vec3::X * 3.0);
            assert_eq!(inside, Err(BadStart::Blocked));
        }
        let world = with_model("none");
        assert_eq!(along(&world, 0.2), [None; 2]);
        assert_eq!(world.check_start(Vec3::X * 3.0), Ok(()));
        let player = walk(&world, Vec3::ZERO, RUN, 60);
        assert!(player.position.x > 4.0 && player.position.z < 0.01);
    }

    #[test]
    fn a_shape_that_nobody_sees_stops_players_like_any_other() {
        let walls = |rest: &str| {
            world(&format!(
                "box min 3 -9 0 max 4 9 5 texture a {rest}
                entity door name d
                box min -4 -9 0 max -3 9 5 texture a entity d {rest}"
            ))
        };
        let (seen, unseen) = (walls(""), walls("unseen"));
        for command in [
            RUN,
            Command {
                forward: -127,
                ..RUN
            },
        ] {
            let stopped = walk(&unseen, Vec3::ZERO, command, 200);
            assert!((stopped.position.x.abs() - (3.0 - PLAYER_WIDTH / 2.0)).abs() < 0.01);
            assert_eq!(stopped, walk(&seen, Vec3::ZERO, command, 200));
        }
        let by = Vec3::X * 6.0;
        assert_eq!(unseen.trace(Vec3::Z, by), seen.trace(Vec3::Z, by));
        assert!(unseen.trace(Vec3::Z, by).is_some());
        assert_eq!(unseen.check_start(Vec3::X * 3.5), Err(BadStart::Blocked));
    }

    #[test]
    fn diagonal_running_is_not_faster() {
        let command = Command { side: 127, ..RUN };
        let player = walk(&world(""), Vec3::new(-8.0, 5.0, 0.0), command, 60);
        assert!((player.velocity.length() - MAX_SPEED).abs() < 0.01);
    }

    #[test]
    fn walls_stop_and_deflect() {
        let straight = walk(&world(""), Vec3::ZERO, RUN, 200);
        let wall = 9.0 - PLAYER_WIDTH / 2.0;
        assert!((straight.position.x - wall).abs() < 0.01);
        let command = Command { yaw: 0.5, ..RUN };
        let slanted = walk(&world(""), Vec3::new(8.0, 0.0, 0.0), command, 60);
        assert!((slanted.position.x - wall).abs() < 0.01);
        assert!(slanted.position.y > 2.0, "slides along the wall");
    }

    #[test]
    fn falling_along_a_turned_wall_never_stops() {
        for degrees in 1..90 {
            let world = world(&format!(
                "box min -2 -2 0 max 2 2 5 texture a turn {degrees}"
            ));
            for i in 0..20 {
                let yaw = i as f32 * 0.3;
                let from = Vec3::new(-4.0 * yaw.cos(), -4.0 * yaw.sin(), 2.0);
                let mut player = PlayerState::at(from);
                player.velocity = -from * 2.0;
                let command = Command { yaw, ..RUN };
                for _ in 0..60 {
                    world.move_player(&mut player, &command, &[], TICK);
                }
                assert!(player.on_ground, "turned {degrees}: {player:?}");
            }
        }
    }

    #[test]
    fn steps_are_climbed_up_to_half_life_height() {
        for (height, climbs) in [(0.45, true), (0.47, false)] {
            let world = world(&format!("box min 2 -9 0 max 6 9 {height} texture a"));
            let player = walk(&world, Vec3::ZERO, RUN, 50);
            assert_eq!(player.position.z > 0.4, climbs, "{height}");
            assert_eq!(player.position.x > 2.0, climbs, "{height}");
        }
    }

    #[test]
    fn stairs_and_ramps_lead_up() {
        let stairs: String = (0..6)
            .map(|i| {
                let (x, z) = (2.0 + 0.4 * i as f32, 0.3 * (i + 1) as f32);
                format!("box min {x} -9 0 max 6 9 {z} texture a\n")
            })
            .collect();
        for shape in [
            stairs.as_str(),
            "wedge min 1 -9 0 max 4 9 1.8 texture a rises +x\nbox min 4 -9 0 max 6 9 1.8 texture a",
        ] {
            let player = walk(&world(shape), Vec3::ZERO, RUN, 48);
            assert!((player.position.z - 1.8).abs() < 0.01, "{player:?}");
            assert!(player.on_ground);
        }
    }

    #[test]
    fn steep_slopes_cannot_be_climbed() {
        let world = world("wedge min 2 -9 0 max 4 9 4 texture a rises +x");
        let player = walk(&world, Vec3::ZERO, RUN, 200);
        assert!(player.position.z < 0.6, "{player:?}");
    }

    #[test]
    fn a_jump_reaches_half_life_height_and_needs_a_new_press() {
        let world = world("");
        let mut player = walk(&world, Vec3::ZERO, Command::default(), 1);
        let jump = Command {
            jump: true,
            ..Default::default()
        };
        let (mut top, mut landings) = (0.0f32, 0);
        for _ in 0..120 {
            let was = player.on_ground;
            world.move_player(&mut player, &jump, &[], TICK);
            top = top.max(player.position.z);
            landings += u32::from(player.on_ground && !was);
        }
        assert!((top - JUMP_HEIGHT).abs() < 0.02, "{top}");
        assert_eq!(landings, 1);
    }

    #[test]
    fn ducking_fits_under_a_beam_and_standing_up_waits_for_room() {
        let world = world("box min 2 -9 1.2 max 4 9 2 texture a");
        assert!(walk(&world, Vec3::ZERO, RUN, 60).position.x < 2.0);
        let duck = Command { duck: true, ..RUN };
        let mut player = walk(&world, Vec3::new(1.0, 0.0, 0.0), duck, 45);
        assert!(player.position.x > 2.0 && player.position.x < 4.0);
        world.move_player(&mut player, &Command::default(), &[], TICK);
        assert!(player.ducked, "no room to stand");
        for _ in 0..90 {
            world.move_player(&mut player, &RUN, &[], TICK);
        }
        assert!(!player.ducked && player.position.x > 4.0);
    }

    #[test]
    fn players_block_each_other_but_never_get_stuck() {
        let world = world("");
        let other = PlayerState::at(Vec3::new(2.0, 0.0, 0.0)).bounds();
        let mut player = PlayerState::at(Vec3::ZERO);
        for _ in 0..60 {
            world.move_player(&mut player, &RUN, &[other], TICK);
        }
        assert!((player.position.x - (2.0 - PLAYER_WIDTH)).abs() < 0.01);
        player.position.x = 1.8;
        for _ in 0..60 {
            world.move_player(&mut player, &RUN, &[other], TICK);
        }
        assert!(player.position.x > 3.0, "walks out of an overlap");
    }

    #[test]
    fn a_conveyor_carries_whoever_stands_on_it() {
        let world = world("force min -3 -3 0 max 3 3 0.2 carry 1.5 0 0");
        let still = Command::default();
        let player = walk(&world, Vec3::ZERO, still, 60);
        assert!((player.velocity - Vec3::X * 1.5).length() < 0.01);
        // At the end it puts them down.
        let player = walk(&world, Vec3::ZERO, still, 240);
        assert!(player.velocity == Vec3::ZERO && (3.0..4.0).contains(&player.position.x));
        // Walking on it adds up, in both directions.
        let back = Command { yaw: PI, ..RUN };
        let speed = |command| walk(&world, Vec3::ZERO, command, 20).velocity.x;
        assert!((speed(RUN) + speed(back) - 3.0).abs() < 0.1);
        // In the air above it, nothing happens.
        let above = walk(&world, Vec3::Z, still, 10);
        assert_eq!(above.velocity.x, 0.0);
    }

    #[test]
    fn a_jump_pad_throws_to_the_same_place_every_time() {
        let world = world("force min -1 -1 0 max 1 1 0.1 throw 4 0 8");
        let still = Command::default();
        let fall = |height: f32| {
            let mut player = PlayerState::at(Vec3::Z * height);
            let (mut top, mut thrown) = (0.0f32, false);
            for _ in 0..600 {
                world.move_player(&mut player, &still, &[], TICK);
                thrown |= player.velocity.z > 4.0;
                if thrown {
                    top = top.max(player.position.z);
                }
                if thrown && player.on_ground && player.velocity == Vec3::ZERO {
                    break;
                }
            }
            (top, player.position.x)
        };
        let (top, x) = fall(0.0);
        assert!(
            (1.5..1.8).contains(&top) && (3.0..4.5).contains(&x),
            "{top} {x}"
        );
        let (other_top, other_x) = fall(3.0);
        assert!(
            (top - other_top).abs() < 0.15 && (x - other_x).abs() < 0.3,
            "{top} {x}, {other_top} {other_x}"
        );
    }

    #[test]
    fn a_throw_straight_up_keeps_the_way_of_a_runner() {
        let world = world("force min -1 -9 0 max 1 9 0.1 throw 0 0 9");
        let player = walk(&world, Vec3::X * -5.0, RUN, 60);
        assert!(!player.on_ground && (player.velocity.x - MAX_SPEED).abs() < 0.1);
        // Less than someone's own speed changes nothing.
        let force = Force {
            throw: Vec3::new(3.0, 0.0, -2.0),
            ..Force::default()
        };
        assert_eq!(
            force.thrown(Vec3::new(5.0, 1.0, -4.0)),
            Vec3::new(5.0, 1.0, -4.0)
        );
        assert_eq!(
            force.thrown(Vec3::new(-5.0, 1.0, 4.0)),
            Vec3::new(3.0, 1.0, -2.0)
        );
    }

    #[test]
    fn a_jump_pad_throws_climbers_and_frees_who_is_stuck() {
        let world = world(
            "ladder min 2 -1 0 max 2.5 1 5 facing 0
            force min 1 -2 0 max 3 2 0.3 throw 0 0 9",
        );
        let player = walk(&world, Vec3::X * 2.0, Command::default(), 20);
        assert!(player.position.z > 1.5, "{player:?}");
        // By as much as rounding can add up to.
        let player = walk(&world, Vec3::new(1.5, 0.0, -0.0015), RUN, 20);
        assert!(player.position.z > 1.5, "{player:?}");
    }

    #[test]
    fn what_switches_a_force_or_water_decides_how_strong_it_is() {
        let mut world = world(
            "entity a name belt\nentity a name river
            force min -3 -3 0 max 3 3 0.2 carry 2 0 0 switch belt
            force min -3 4 0 max 3 8 5 gravity 0.2 push 0 0 2 switch belt
            water min -9 -9 0 max 9 -5 4 texture a current 0 0 1 switch river",
        );
        let still = Command::default();
        let speed = |world: &Classic| walk(world, Vec3::ZERO, still, 60).velocity.x;
        let rise = |world: &Classic| world.water(Vec3::new(0.0, -7.0, 1.0)).unwrap().current.z;
        let jump = |world: &Classic| {
            let space = PlayerState::at(Vec3::Y * 6.0).bounds();
            world.force(&space, None)
        };
        assert!((speed(&world) - 2.0).abs() < 0.01 && rise(&world) == 1.0);
        assert_eq!(jump(&world).gravity, 0.2);
        for (belt, river, gravity) in [(0.0, 0.5, 1.0), (-1.0, 0.0, 1.8), (0.5, 1.0, 0.6)] {
            world.set_strengths(&[belt, river]);
            assert!((speed(&world) - 2.0 * belt).abs() < 0.01, "{belt}");
            assert_eq!(rise(&world), river);
            assert!((jump(&world).gravity - gravity).abs() < 1e-6);
            assert_eq!(jump(&world).push.z, 2.0 * belt);
        }
        world.set_strengths(&[]);
        assert_eq!((rise(&world), jump(&world).gravity), (1.0, 0.2));
    }

    #[test]
    fn a_force_moves_and_turns_with_its_entity() {
        let mut world = world(
            "entity a name fan
            box min -0.5 -0.5 4 max 0.5 0.5 4.5 texture a entity fan
            force min 1 -0.5 0 max 4 0.5 3 push 6 0 0 throw 3 0 0 gravity 0.5 entity fan",
        );
        let at = |world: &Classic, x, y, without| {
            let place = Vec3::new(x, y, 1.0);
            let (min, max) = (place - 0.1, place + 0.1);
            world.force(&Bounds { min, max }, without)
        };
        let nothing = Force::default();
        assert_eq!(at(&world, 3.0, 0.0, None).push, Vec3::X * 6.0);
        assert_eq!(at(&world, 3.0, 0.0, Some(0)), nothing);
        world.place_mover(0, Vec3::Y.into());
        assert_eq!(at(&world, 3.0, 0.0, None), nothing);
        assert_eq!(at(&world, 3.0, 1.0, None).push, Vec3::X * 6.0);
        // By 45 degrees to the left. The box around it is much larger.
        let turn = glam::Quat::from_rotation_z(PI / 4.0);
        world.place_mover(0, Pose::new(Vec3::ZERO, turn, Vec3::ZERO).unwrap());
        assert_eq!(at(&world, 3.0, 0.5, None), nothing);
        let force = at(&world, 1.5, 1.5, None);
        let way = Vec3::new(1.0, 1.0, 0.0).normalize();
        assert!(force.push.distance(way * 6.0) < 1e-5 && force.throw.distance(way * 3.0) < 1e-5);
        assert_eq!(force.gravity, 0.5);
        world.place_mover(0, Pose::GONE);
        assert_eq!(at(&world, 3.0, 0.0, None), nothing);
    }

    #[test]
    fn the_strongest_forces_of_a_map_stay_numbers() {
        for force in [
            "gravity 5",
            "push 0 90 -40",
            "carry 10 0 0",
            "throw 30 30 -5",
        ] {
            let all = format!("force min -9 -9 0 max 9 9 5 {force}\n").repeat(200);
            let world = world(&all);
            let player = walk(&world, Vec3::Z * 2.0, RUN, 100);
            assert!(
                player.position.abs().max_element() < 9.0,
                "{force}: {player:?}"
            );
            assert!(player.on_ground, "{force}: {player:?}");
        }
    }

    #[test]
    fn wind_pushes_and_lifts() {
        let still = Command::default();
        let side = world("force min -5 -5 0 max 5 5 4.9 push 0 8 0");
        let player = walk(&side, Vec3::ZERO, still, 60);
        assert!(player.on_ground && (player.velocity.y - 2.0).abs() < 0.05);
        let player = walk(&side, Vec3::Z * 3.0, still, 15);
        assert!(!player.on_ground && (player.velocity.y - 2.0).abs() < 0.05);
        let fan = world("force min -5 -5 0 max 5 5 4 push 0 0 25");
        let lifted = walk(&fan, Vec3::ZERO, still, 60);
        assert!(lifted.position.z > 1.5, "{lifted:?}");
        let weak = world("force min -5 -5 0 max 5 5 4 push 0 0 20");
        assert!(walk(&weak, Vec3::ZERO, still, 60).on_ground);
    }

    #[test]
    fn jumps_are_higher_with_less_gravity() {
        let jump = Command {
            jump: true,
            ..Command::default()
        };
        let top = |more: &str| {
            let world = world(more);
            let mut player = walk(&world, Vec3::ZERO, Command::default(), 1);
            let mut top = 0.0f32;
            for _ in 0..120 {
                world.move_player(&mut player, &jump, &[], TICK);
                top = top.max(player.position.z);
            }
            top
        };
        let half = "force min -5 -5 0 max 5 5 4.9 gravity 0.5\n";
        assert!((top(half) - 2.0 * JUMP_HEIGHT).abs() < 0.03);
        // Two in the same place.
        let quarter = top(&half.repeat(2));
        assert!(quarter > 2.5 * JUMP_HEIGHT, "{quarter}");
        assert!((top("force min 3 3 0 max 5 5 5 gravity 0") - JUMP_HEIGHT).abs() < 0.03);
    }

    /// A basin, 2.2 metres deep, with an edge this high above the surface at x = 4.
    fn basin(edge: f32, more: &str) -> Classic {
        let top = 2.2 + edge;
        world(&format!(
            "box min 4 -9 0 max 9 9 {top} texture a
            water min -9 -9 0 max 4 9 2.2 texture a {more}"
        ))
    }

    fn look(pitch: f32) -> Command {
        Command { pitch, ..RUN }
    }

    #[test]
    fn swimmers_go_where_they_look_and_sink_without_keys() {
        let world = basin(0.3, "");
        let start = Vec3::new(-8.0, 0.0, 0.8);
        let level = walk(&world, start, RUN, 60);
        assert!((level.velocity.x - MAX_SPEED * SWIM_SPEED).abs() < 0.02);
        assert!((level.position.z - 0.8).abs() < 0.01, "{level:?}");
        let up = walk(&world, start - Vec3::Z * 0.8, look(0.5), 20);
        assert!(up.position.z > 0.5 && !up.on_ground, "{up:?}");
        let still = walk(&world, start, Command::default(), 25);
        assert!((still.velocity.z + SINK_SPEED).abs() < 0.2, "{still:?}");
        let still = walk(&world, start, Command::default(), 120);
        assert!(still.on_ground && still.position.z < 0.05, "{still:?}");
        let jump = Command {
            jump: true,
            ..Default::default()
        };
        assert!(walk(&world, still.position, jump, 30).position.z > 0.7);
    }

    #[test]
    fn nobody_shoots_out_of_the_water_and_the_head_stays_up() {
        let world = basin(2.5, "");
        let jump = Command {
            jump: true,
            ..Default::default()
        };
        for command in [look(1.5), jump] {
            let mut player = PlayerState::at(Vec3::new(-8.0, 0.0, 0.0));
            let mut highest = 0.0f32;
            for _ in 0..240 {
                world.move_player(&mut player, &command, &[], TICK);
                highest = highest.max(player.position.z);
            }
            let wet = world.wet(&player).unwrap();
            assert!(wet.swims && wet.eyes == 0.0, "{wet:?}");
            assert!((highest - player.position.z).abs() < 0.01, "{highest}");
        }
    }

    #[test]
    fn swimmers_climb_onto_edges_that_are_low_enough() {
        for (edge, climbs) in [(0.0, true), (0.3, true), (0.6, true), (0.8, false)] {
            let world = basin(edge, "");
            for (from, command) in [
                (0.8, RUN),
                (0.1, look(0.4)),
                (0.8, Command { yaw: 0.6, ..RUN }),
                (0.8, Command { duck: true, ..RUN }),
            ] {
                let mut player = PlayerState::at(Vec3::new(1.0, -4.0, from));
                for _ in 0..180 {
                    world.move_player(&mut player, &command, &[], TICK);
                }
                let is_out = player.on_ground && player.position.z > 2.2 + edge - 0.01;
                assert_eq!(is_out, climbs, "{edge} {command:?}: {player:?}");
            }
        }
        // Not into a gap that is too low.
        let world = basin(0.3, "\nbox min 4 -9 3.6 max 9 9 5 texture a");
        let player = walk(&world, Vec3::new(1.0, 0.0, 0.8), RUN, 180);
        assert!(player.position.x < 4.0, "{player:?}");
    }

    #[test]
    fn a_current_carries_and_drag_slows() {
        let world = basin(2.5, "current 0 1.5 0");
        let drifts = walk(&world, Vec3::new(-5.0, -8.0, 1.0), Command::default(), 60);
        assert!((drifts.velocity.y - 1.5).abs() < 0.05, "{drifts:?}");
        let against = Command {
            yaw: -std::f32::consts::FRAC_PI_2,
            ..RUN
        };
        let against = walk(&world, Vec3::new(-5.0, 8.0, 1.0), against, 60);
        let expected = 1.5 - MAX_SPEED * SWIM_SPEED;
        assert!((against.velocity.y - expected).abs() < 0.05, "{against:?}");
        let world = basin(2.5, "liquid lava");
        let slow = walk(&world, Vec3::new(-8.0, 0.0, 1.0), RUN, 60);
        let expected = MAX_SPEED * SWIM_SPEED / 3.0;
        assert!((slow.velocity.x - expected).abs() < 0.05, "{slow:?}");
    }

    #[test]
    fn wading_is_slower_the_deeper_it_is_and_jumps_stay() {
        let speed = |depth: f32| {
            let world = world(&format!("water min -9 -9 0 max 9 9 {depth} texture a"));
            let player = walk(&world, Vec3::new(-8.0, 0.0, 0.0), RUN, 60);
            assert!(player.on_ground && !world.wet(&player).unwrap().swims);
            player.velocity.x
        };
        assert!(speed(0.1) > speed(0.4) && speed(0.4) > speed(0.8));
        assert!(speed(0.1) < MAX_SPEED && speed(0.8) > MAX_SPEED * SWIM_SPEED);
        let world = world("water min -9 -9 0 max 9 9 0.4 texture a");
        let jump = Command { jump: true, ..RUN };
        let mut player = walk(&world, Vec3::ZERO, Command::default(), 1);
        let mut top = 0.0f32;
        for _ in 0..40 {
            world.move_player(&mut player, &jump, &[], TICK);
            top = top.max(player.position.z);
        }
        assert!((top - JUMP_HEIGHT).abs() < 0.02, "{top}");
    }

    #[test]
    fn a_ladder_and_a_ramp_lead_out_of_the_water() {
        let ladder = world(
            "box min 4 -9 0 max 9 9 3.1 texture a
            water min -9 -9 0 max 4 9 2.2 texture a
            ladder min 3.8 -1 0 max 4 1 3.1 facing 0",
        );
        let player = walk(&ladder, Vec3::new(2.0, 0.0, 1.0), look(0.5), 240);
        assert!(player.on_ground && player.position.z > 3.0, "{player:?}");
        let ramp = world(
            "wedge min -2 -9 0 max 4 9 2.4 texture a rises +x
            box min 4 -9 0 max 9 9 2.4 texture a
            water min -9 -9 0 max 4 9 2.2 texture a",
        );
        let player = walk(&ramp, Vec3::new(-8.0, 0.0, 0.0), RUN, 180);
        assert!(player.on_ground && player.position.z > 2.3, "{player:?}");
    }

    const LIFT: &str = "entity lift name lift
        box min -1 -1 0 max 1 1 0.2 texture a entity lift";

    #[test]
    fn only_one_of_several_movers_carries_a_player() {
        let mut world = world(
            "entity left name left
            box min -1 -1 0 max 0 1 0.5 texture a entity left
            entity right name right
            box min 0 -1 0 max 1 1 0.5 texture a entity right",
        );
        let mut player = walk(&world, Vec3::Z * 0.6, Command::default(), 30);
        let start = player.position;
        for order in [[0, 1], [1, 0]] {
            for step in [Vec3::Y, Vec3::Z, -Vec3::Z, -Vec3::Y] {
                let (from, before) = (world.movers.list[0].pose.place(), player.position);
                for i in 1..=20 {
                    let to = from + step * i as f32 * 0.05;
                    for mover in order {
                        assert!(world.move_mover(mover, to.into(), &mut [&mut player]));
                    }
                    world.move_player(&mut player, &Command::default(), &[], TICK);
                }
                let carried = player.position - before;
                assert!(carried.distance(step) < 0.01, "{carried} is not {step}");
            }
        }
        assert!(player.position.distance(start) < 0.01);
    }

    /// Stands on the lift, and moves it a step at a time until something is in
    /// the way.
    fn ride(world: &mut Classic, player: &mut PlayerState, step: Vec3, steps: u32) -> u32 {
        let mut place = world.movers.list[0].pose.place();
        for i in 0..steps {
            place += step;
            if !world.move_mover(0, place.into(), &mut [player]) {
                return i;
            }
            world.move_player(player, &Command::default(), &[], TICK);
        }
        steps
    }

    #[test]
    fn a_lift_carries_whoever_stands_on_it() {
        let mut world = world(LIFT);
        let mut player = walk(&world, Vec3::new(0.5, 0.0, 0.3), Command::default(), 30);
        assert_eq!(world.ridden(&player), Some(0));
        let floor = player.position.z;
        for (step, x, z) in [
            (Vec3::Z * 0.04, 0.5, 1.6),
            (Vec3::X * 0.05, 2.5, 1.6),
            (Vec3::Z * -0.04, 2.5, 0.0),
        ] {
            assert_eq!(ride(&mut world, &mut player, step, 40), 40);
            let expected = Vec3::new(x, 0.0, floor + z);
            assert!(player.position.distance(expected) < 0.01, "{player:?}");
            assert!(player.on_ground);
        }
        // Walking works as on any floor, and leads off the lift.
        for _ in 0..30 {
            world.move_player(&mut player, &RUN, &[], TICK);
        }
        assert!(player.position.x > 4.0 && player.position.z < 0.01);
        assert_eq!(world.ridden(&player), None);
        // Others are left alone.
        let start = player;
        assert!(world.move_mover(0, Vec3::Z.into(), &mut [&mut player]));
        assert_eq!(player, start);
    }

    const JUMP: Command = Command {
        jump: true,
        forward: 0,
        ..RUN
    };

    /// As in a game: the lift goes on by `step`, and then everyone moves.
    fn tick(world: &mut Classic, step: Vec3, player: &mut PlayerState, command: &Command) {
        let before = world.movers.list[0].pose.place();
        assert!(world.move_mover(0, (before + step).into(), &mut [player]));
        world.set_before(0, before.into(), TICK);
        world.move_player(player, command, &[], TICK);
    }

    /// On the lift, which has gone on by `step` for a while.
    fn riding(step: Vec3) -> (Classic, PlayerState) {
        let mut world = world(LIFT);
        let mut player = walk(&world, Vec3::new(0.0, 0.0, 0.3), Command::default(), 30);
        for _ in 0..10 {
            tick(&mut world, step, &mut player, &Command::default());
        }
        assert!(player.on_ground && player.velocity == Vec3::ZERO);
        (world, player)
    }

    #[test]
    fn a_jump_on_a_moving_lift_lands_where_it_began() {
        let sideways = Vec3::X * 4.0 * TICK;
        for step in [sideways, Vec3::Z * 0.02, Vec3::Z * -0.002, Vec3::ZERO] {
            let (mut world, mut player) = riding(step);
            let place = |world: &Classic, player: &PlayerState| {
                player.position - world.movers.list[0].pose.place()
            };
            let (start, mut highest) = (place(&world, &player), 0.0f32);
            tick(&mut world, step, &mut player, &JUMP);
            assert!(!player.on_ground);
            let mut ticks = 1;
            while !player.on_ground {
                tick(&mut world, step, &mut player, &Command::default());
                highest = highest.max(place(&world, &player).z - start.z);
                ticks += 1;
            }
            // As high and as long as anywhere else.
            assert!((highest - JUMP_HEIGHT).abs() < 0.02, "{highest} for {step}");
            assert!((39..=43).contains(&ticks), "{ticks} for {step}");
            let gone = place(&world, &player) - start;
            assert!(gone.length() < 0.01, "{gone} for {step}");
            assert!(player.velocity.length() < 0.01, "{player:?}");
        }
    }

    #[test]
    fn a_lift_takes_whoever_lands_along_at_once() {
        for speed in [4.0, 20.0] {
            let step = Vec3::X * speed * TICK;
            let (mut world, mut player) = riding(step);
            let place = |world: &Classic, player: &PlayerState| {
                player.position - world.movers.list[0].pose.place()
            };
            let start = place(&world, &player);
            // Near enough to the floor to be on it when the next tick begins.
            player.position.z += 0.03;
            (player.on_ground, player.velocity) = (false, Vec3::X * speed);
            tick(&mut world, step, &mut player, &Command::default());
            let gone = place(&world, &player) - start;
            assert!(player.on_ground && gone.length() < 0.01, "{gone}");
        }
    }

    #[test]
    fn whoever_walks_off_a_moving_lift_keeps_its_speed() {
        // Across the way of the lift.
        let across = Command {
            yaw: std::f32::consts::FRAC_PI_2,
            ..RUN
        };
        let (mut world, mut player) = riding(Vec3::Z * 0.1);
        for _ in 0..10 {
            tick(&mut world, Vec3::ZERO, &mut player, &Command::default());
        }
        let step = Vec3::X * 4.0 * TICK;
        while player.on_ground {
            tick(&mut world, step, &mut player, &across);
        }
        assert!((player.velocity.x - 4.0).abs() < 0.01, "{player:?}");
        // On the floor it wears off.
        while !player.on_ground {
            tick(&mut world, step, &mut player, &Command::default());
        }
        assert!(player.velocity.x > 3.0, "{player:?}");
        for _ in 0..60 {
            tick(&mut world, Vec3::ZERO, &mut player, &Command::default());
        }
        assert!(player.velocity.length() < 0.01, "{player:?}");
    }

    #[test]
    fn nobody_is_thrown_by_a_lift_that_stops_or_goes_down() {
        // Faster than what leads off the ground.
        let (mut world, mut player) = riding(Vec3::Z * 0.15);
        for _ in 0..10 {
            tick(&mut world, Vec3::ZERO, &mut player, &Command::default());
            assert!(player.on_ground && player.velocity == Vec3::ZERO);
        }
        // Nor by leaving one that goes down.
        let mut last = player.position.z;
        for _ in 0..40 {
            let is_high = world.movers.list[0].pose.place().z > 0.05;
            let step = if is_high { Vec3::Z * -0.04 } else { Vec3::ZERO };
            tick(&mut world, step, &mut player, &RUN);
            assert!(player.position.z <= last + 1e-3, "{player:?}");
            last = player.position.z;
        }
        assert!(player.position.z < 0.01 && player.on_ground);
    }

    #[test]
    fn a_walk_from_a_rising_lift_onto_a_ledge_stays_on_the_ground() {
        let ledge = format!("{LIFT}\nbox min 1 -9 0 max 9 9 1.6 texture a");
        let mut world = world(&ledge);
        let mut player = walk(&world, Vec3::new(0.5, 0.0, 0.3), Command::default(), 30);
        for _ in 0..14 {
            tick(&mut world, Vec3::Z * 0.1, &mut player, &Command::default());
        }
        // Level with the ledge while it still moves.
        while player.position.x < 2.0 {
            world.set_before(
                0,
                (world.movers.list[0].pose.place() - Vec3::Z * 0.1).into(),
                TICK,
            );
            world.move_player(&mut player, &RUN, &[], TICK);
            assert!(player.on_ground, "{player:?}");
        }
    }

    #[test]
    fn whoever_stands_on_a_head_comes_along() {
        let mut world = world(LIFT);
        let start = Vec3::new(0.0, 0.0, 0.201);
        let on_ground = |position| PlayerState {
            on_ground: true,
            ..PlayerState::at(position)
        };
        let height = STANDING_HEIGHT + GAP;
        let mut low = on_ground(start);
        let mut middle = on_ground(start + Vec3::new(0.3, 0.0, height));
        let mut high = on_ground(start + Vec3::new(0.6, 0.0, 2.0 * height));
        // Has no room to stand up.
        high.ducked = true;
        // Beside them, on the floor.
        let mut other = on_ground(Vec3::new(5.0, 0.0, GAP));
        let before = [low, middle, high, other];
        let step = Vec3::new(0.05, 0.02, 0.01);
        let mut all = [&mut high, &mut other, &mut low, &mut middle];
        assert!(world.move_mover(0, step.into(), &mut all));
        for (after, before) in [low, middle, high].iter().zip(before) {
            assert!(after.position.distance(before.position + step) < 1e-4);
        }
        assert_eq!(other, before[3]);

        // The same when the lowest one walks, until there is a wall at 9.
        let below = low.bounds();
        let mut all = [&mut high, &mut other, &mut middle];
        world.carry(&below, Vec3::X * 0.1, &mut all);
        assert!((middle.position.x - before[1].position.x - 0.15).abs() < 1e-4);
        assert!((high.position.x - before[2].position.x - 0.15).abs() < 1e-4);
        assert_eq!(other, before[3]);
        world.carry(&low.bounds(), Vec3::X * 20.0, &mut [&mut middle]);
        let wall = 9.0 - PLAYER_WIDTH / 2.0;
        assert!((middle.position.x - wall).abs() < 0.01, "{middle:?}");
        // Someone in the air doesn't come along.
        high.on_ground = false;
        let before = high;
        world.carry(&high.bounds(), Vec3::X, &mut [&mut high]);
        assert_eq!(high, before);
    }

    #[test]
    fn a_mover_pushes_players_until_they_have_no_room() {
        // The door comes from the left, and the wall is at 9.
        let door = "entity door name door
            box min -1 -1 0 max 0 1 3 texture a entity door";
        let mut door = world(door);
        let mut player = walk(&door, Vec3::new(2.0, 0.0, 0.0), Command::default(), 1);
        let steps = ride(&mut door, &mut player, Vec3::X * 0.05, 1000);
        assert!((player.position.x - (9.0 - PLAYER_WIDTH / 2.0)).abs() < 0.01);
        let free = 9.0 - PLAYER_WIDTH;
        assert_eq!(steps, (free / 0.05) as u32);
        assert!((door.movers.list[0].pose.place().x - free).abs() < 0.06);

        // Up to the ceiling at 5, and down again on someone who stands below.
        let mut lift = world(LIFT);
        let mut player = walk(&lift, Vec3::new(0.0, 0.0, 0.3), Command::default(), 30);
        ride(&mut lift, &mut player, Vec3::Z * 0.05, 1000);
        let top = lift.movers.list[0].pose.place().z;
        assert!(
            (4.7 - STANDING_HEIGHT..4.8 - STANDING_HEIGHT).contains(&top),
            "{top}"
        );
        assert!(player.position.z + STANDING_HEIGHT < 5.0);
        let mut below = walk(&lift, Vec3::new(0.0, 0.0, 0.0), Command::default(), 1);
        let steps = ride(&mut lift, &mut below, Vec3::Z * -0.05, 1000);
        assert!((18..30).contains(&steps), "{steps}");
        assert!(below.position.z.abs() < 0.01);
        // One who is in the way stops it for everyone.
        let (before, mut above) = (player, player);
        let down = lift.movers.list[0].pose.place() - Vec3::Z * 0.05;
        assert!(!lift.move_mover(0, down.into(), &mut [&mut above, &mut below]));
        assert_eq!(above, before);
    }

    #[test]
    fn someone_inside_a_mover_does_not_stop_it_and_can_be_freed() {
        let mut world = world(LIFT);
        let mut player = PlayerState::at(Vec3::new(0.0, 0.0, 0.1));
        assert_eq!(ride(&mut world, &mut player, Vec3::Z * 0.05, 20), 20);
        assert!(player.position.z < 0.2);
        world.place_mover(0, (Vec3::X * 5.0).into());
        for _ in 0..30 {
            world.move_player(&mut player, &Command::default(), &[], TICK);
        }
        assert!(player.on_ground);
        // Numbers of movers can come from a server.
        assert!(world.move_mover(7, Vec3::X.into(), &mut [&mut player]));
        world.place_mover(7, Vec3::X.into());
    }

    /// A ledge 3 metres high with a ladder in front, and a taller wall with a
    /// ladder that ends in the middle of it.
    const LADDERS: &str = "box min 2 -9 0 max 6 9 3 texture a
        ladder min 1.7 -0.5 0 max 2 0.5 3 facing 0
        box min -7 -9 0 max -6 9 5 texture a
        ladder min -6 -0.5 0 max -5 0.5 2 facing 180";

    #[test]
    fn a_ladder_leads_up_and_smoothly_onto_the_ledge() {
        let world = world(LADDERS);
        for degrees in [-30.0f32, 0.0, 30.0, 80.0] {
            for forward in [127, 60, 25] {
                let pitch = degrees.to_radians();
                let command = Command {
                    forward,
                    pitch,
                    ..RUN
                };
                let mut player = PlayerState::at(Vec3::new(1.5, 0.3, 0.0));
                let mut ticks = 0;
                while player.position.x < 2.5 {
                    let before = player.position;
                    world.move_player(&mut player, &command, &[], TICK);
                    let moved = player.position - before;
                    let what = format!("{degrees} {forward}: {player:?}");
                    assert!(moved.length() > 0.001, "sticks, {what}");
                    assert!(moved.length() < 0.15, "jumps, {what}");
                    assert!(moved.z > -0.002 && player.position.z < 3.002, "{what}");
                    ticks += 1;
                    assert!(ticks < 1200, "{what}");
                }
                assert!(player.on_ground && player.position.z > 2.999);
            }
        }
        let steep = Command { pitch: -1.2, ..RUN };
        let below = walk(&world, Vec3::new(1.5, 0.0, 0.0), steep, 120);
        assert!(below.on_ground && below.position.z < 0.01, "{below:?}");
    }

    #[test]
    fn a_ladder_leads_down_from_the_ledge_without_a_fall() {
        let world = world(LADDERS);
        // Looking away from the ladder, and backwards while looking at it.
        for (forward, yaw) in [(127, std::f32::consts::PI), (-127, 0.0)] {
            let command = Command {
                forward,
                yaw,
                pitch: if forward > 0 { -0.5 } else { 0.5 },
                ..RUN
            };
            let mut player = walk(&world, Vec3::new(3.0, 0.0, 3.0), command, 5);
            assert!(player.on_ground && player.position.z > 2.999);
            let mut ticks = 0;
            while player.position.z > 0.01 {
                let before = player.position.z;
                world.move_player(&mut player, &command, &[], TICK);
                assert!(before - player.position.z < 0.13, "falls: {player:?}");
                ticks += 1;
                assert!(ticks < 100, "{player:?}");
            }
            assert!(player.position.x > 1.0);
            for _ in 0..30 {
                world.move_player(&mut player, &command, &[], TICK);
            }
            assert!(player.position.x < 0.0, "walks on: {player:?}");
        }
    }

    #[test]
    fn a_player_hangs_on_a_ladder_and_leaves_it_at_the_sides() {
        let world = world(LADDERS);
        let up = Command {
            yaw: std::f32::consts::PI,
            pitch: 1.0,
            ..RUN
        };
        // Its end is no ledge, so that is as far as it goes.
        let top = walk(&world, Vec3::new(-5.5, 0.0, 0.5), up, 60);
        assert!((top.position.z - 2.0).abs() < 0.002, "{top:?}");
        for command in [up, Command::default()] {
            let mut player = top;
            for _ in 0..60 {
                world.move_player(&mut player, &command, &[], TICK);
                assert!((player.position.z - top.position.z).abs() < 0.001);
            }
        }
        for side in [127, -127] {
            let command = Command {
                forward: 0,
                side,
                ..up
            };
            let mut player = top;
            for _ in 0..5 {
                world.move_player(&mut player, &command, &[], TICK);
            }
            assert!((player.position.z - top.position.z).abs() < 0.001);
            for _ in 0..40 {
                world.move_player(&mut player, &command, &[], TICK);
            }
            assert!(player.on_ground && player.position.y.abs() > 0.9);
        }
        // Whoever runs past along the wall is not held up.
        let past = Command {
            yaw: std::f32::consts::FRAC_PI_2 + 0.1,
            ..RUN
        };
        let player = walk(&world, Vec3::new(-5.5, -4.0, 0.0), past, 60);
        assert!(player.on_ground && player.position.y > 3.0, "{player:?}");
    }

    #[test]
    fn a_new_press_of_jump_pushes_off_a_ladder() {
        let world = world(LADDERS);
        let look = Command {
            forward: 0,
            yaw: std::f32::consts::PI,
            ..RUN
        };
        let jump = Command { jump: true, ..look };
        let start = Vec3::new(-5.5, 0.0, 1.5);
        // Held since before the ladder.
        let mut player = PlayerState {
            jump_held: true,
            ..PlayerState::at(start)
        };
        world.move_player(&mut player, &jump, &[], TICK);
        assert_eq!(player.position, start);
        // A short press is enough to get away, though the ladder is a metre deep.
        world.move_player(&mut player, &look, &[], TICK);
        world.move_player(&mut player, &jump, &[], TICK);
        for _ in 0..60 {
            world.move_player(&mut player, &look, &[], TICK);
        }
        assert!(player.on_ground && player.position.x > -4.0, "{player:?}");
        assert!(!player.off_ladder);
    }

    #[test]
    fn a_ladder_goes_on_where_another_ends() {
        let low = "ladder min 1.7 -0.5 0 max 2 0.5 2 facing 0";
        let high = "ladder min 1.7 -0.5 2 max 2 0.5 3 facing 0";
        for (first, second) in [(low, high), (high, low)] {
            let ledge = "box min 2 -9 0 max 6 9 3 texture a";
            let world = world(&format!("{ledge}\n{first}\n{second}"));
            let player = walk(&world, Vec3::new(1.5, 0.0, 0.0), RUN, 60);
            assert!(player.on_ground && player.position.z > 2.999, "{player:?}");
        }
    }

    #[test]
    fn nobody_is_thrown_off_a_ladder_upwards() {
        let world = world(LADDERS);
        let up = Command {
            yaw: std::f32::consts::PI,
            pitch: 0.7,
            ..RUN
        };
        let start = Vec3::new(-5.5, 0.0, 0.0);
        for ticks in 1..40 {
            let climbing = walk(&world, start, up, ticks);
            // Ducking pulls up the legs, as in any other place.
            let legs = (STANDING_HEIGHT - DUCKED_HEIGHT) / 2.0;
            let duck = Command { duck: true, ..up };
            let mut player = climbing;
            for _ in 0..30 {
                world.move_player(&mut player, &duck, &[], TICK);
                assert!(player.position.z < 2.01 + legs, "{ticks}: {player:?}");
            }
            // Off at the side, just before it would have moved on.
            let mut player = climbing;
            player.position.y = 0.9;
            let aside = Command {
                forward: 0,
                side: 127,
                ..up
            };
            for _ in 0..30 {
                world.move_player(&mut player, &aside, &[], TICK);
                let most = climbing.position.z + 0.01;
                assert!(player.position.z < most, "{ticks}: {player:?}");
            }
        }
    }

    #[test]
    fn a_ladder_beside_a_ramp_does_not_catch_who_runs_past() {
        let ramp = "wedge min -1 -3 0 max 2 3 1 texture a rises +y
            box min 2 -9 0 max 6 9 4 texture a";
        let run = |ladder: &str| {
            let world = world(&format!("{ramp}\n{ladder}"));
            let past = Command {
                yaw: std::f32::consts::FRAC_PI_2,
                ..RUN
            };
            walk(&world, Vec3::new(1.4, -4.0, 0.0), past, 45)
        };
        let player = run("ladder min 1.7 -1 0 max 2 1 4 facing 0");
        assert!(player.on_ground && player.position.y > 1.0, "{player:?}");
        assert_eq!(player, run(""));
    }

    struct Random(u64);

    impl Random {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            self.0
        }

        fn chance(&mut self, one_in: u64) -> bool {
            (self.next() >> 33).is_multiple_of(one_in)
        }

        fn between(&mut self, min: f32, max: f32) -> f32 {
            min + (max - min) * (self.next() >> 40) as f32 / (1 << 24) as f32
        }

        fn command(&mut self) -> Command {
            let random = self.next();
            Command {
                forward: (random >> 40) as i8,
                side: (random >> 48) as i8,
                yaw: (random >> 56) as f32 / 40.0,
                pitch: (random >> 35 & 31) as f32 / 10.0 - 1.55,
                jump: random >> 33 & 1 == 1,
                duck: random >> 34 & 3 == 0,
                use_key: false,
            }
        }
    }

    /// Random input for minutes in a cluttered room, always inside and never stuck.
    #[test]
    fn nobody_leaves_the_room_and_every_run_is_the_same() {
        assert_eq!(wander(), wander());
    }

    fn wander() -> Vec<PlayerState> {
        let mut ends = Vec::new();
        let world = world(
            "wedge min 1 -3 0 max 4 0 1.5 texture a rises +x
            box min 4 -3 0 max 6 0 1.5 texture a turn 20
            wedge min -6 -6 0 max -3 -2 3 texture a rises -y turn 35
            box min -5 3 0 max -4 4 5 texture a turn 45
            box min -4.2 3.4 1 max 2 4 1.4 texture a",
        );
        let mut random = Random(7);
        for run in 0..20 {
            let mut player = PlayerState::at(Vec3::new(0.0, run as f32 * 0.1, 0.0));
            let mut command = RUN;
            for tick in 0..3000 {
                if tick % 20 == 0 {
                    command = random.command();
                }
                world.move_player(&mut player, &command, &[], TICK);
                let p = player.position;
                assert!(p.x.abs() < 9.0 && p.y.abs() < 9.0, "{p}");
                assert!(p.z > -0.01 && p.z < 5.0, "{p}");
                let step = world.step(None);
                assert!(step.fits(&player), "stuck at {p} in run {run}");
            }
            ends.push(player);
        }
        ends
    }

    #[test]
    fn a_look_finds_the_first_mover_and_never_passes_a_wall() {
        let mut world = world(
            "entity near name near
            entity far name far
            box min 2 -1 1 max 2.2 1 2 texture a entity near
            box min 4 -1 1 max 4.2 1 2 texture a entity far
            box min -4 0 0 max -3 2 5 texture a
            box min -4 -2 0 max -3 0 5 texture a
            entity behind name behind
            box min -6 -2 0 max -5 2 5 texture a entity behind",
        );
        let eye = Vec3::new(0.0, 0.0, 1.5);
        let look = |world: &Classic, x, y| world.looked_at(eye, Vec3::new(x, y, 0.0));
        assert_eq!(look(&world, 5.0, 0.0), Some(0));
        assert_eq!(look(&world, 1.9, 0.0), None);
        assert_eq!(look(&world, 5.0, 5.0), None);
        // The two halves of the wall meet exactly where the look goes.
        for y in [0.0, 0.0004, -0.0004, 0.5] {
            assert_eq!(look(&world, -8.0, y), None, "{y}");
        }
        // Movers count where they are now.
        world.place_mover(0, (Vec3::Z * 2.0).into());
        assert_eq!(look(&world, 5.0, 0.0), Some(1));
        world.place_mover(1, (Vec3::X * -2.0).into());
        assert_eq!(look(&world, 2.1, 0.0), Some(1));
        // From inside a shape nothing can be seen.
        world.place_mover(1, (Vec3::X * -4.1).into());
        assert_eq!(look(&world, 5.0, 0.0), None);
    }

    #[test]
    fn a_small_box_meets_what_is_first_in_its_way() {
        let mut world = world(
            "entity door name door
            box min 2 -1 0 max 3 1 2 texture a entity door",
        );
        let half = Vec3::splat(0.1);
        let at = Vec3::new(0.0, 0.0, 1.0);
        let sweep = |world: &Classic, from, by| world.sweep(from, by, half);
        assert_eq!(sweep(&world, at, Vec3::X), None);
        let door = sweep(&world, at, Vec3::X * 4.0).unwrap();
        assert!((door.share * 4.0 - 1.9).abs() < 0.01);
        assert_eq!((door.normal, door.mover), (Vec3::NEG_X, Some(0)));
        let floor = sweep(&world, at, Vec3::NEG_Z * 2.0).unwrap();
        assert_eq!((floor.normal, floor.mover), (Vec3::Z, None));
        world.place_mover(0, (Vec3::X * -2.5).into());
        let stuck = sweep(&world, at, Vec3::X).unwrap();
        assert_eq!((stuck.share, stuck.normal), (0.0, Vec3::ZERO));
    }

    #[test]
    fn a_line_hits_what_is_first_but_not_what_it_starts_in() {
        let mut world = world(
            "entity door name door
            box min 2 -1 0 max 3 1 2 texture a entity door",
        );
        let at = Vec3::new(0.0, 0.0, 1.0);
        assert_eq!(world.trace(at, Vec3::X), None);
        let door = world.trace(at, Vec3::X * 4.0).unwrap();
        assert!((door.share * 4.0 - 2.0).abs() < 0.01);
        assert_eq!((door.normal, door.mover), (Vec3::NEG_X, Some(0)));
        world.place_mover(0, (Vec3::X * -2.5).into());
        let wall = world.trace(at, Vec3::X * 20.0).unwrap();
        assert!((wall.share * 20.0 - 9.0).abs() < 0.01);
        assert_eq!((wall.normal, wall.mover), (Vec3::NEG_X, None));
    }

    #[test]
    fn a_start_needs_room_and_a_floor() {
        let world = world("box min 2 -1 0 max 4 1 1 texture a");
        let beside = 2.0 - PLAYER_WIDTH / 2.0;
        for (x, z, expected) in [
            (0.0, 0.0, Ok(())),
            (0.0, 2.0, Ok(())),
            (3.0, 1.0, Ok(())),
            (beside, 0.0, Ok(())),
            // The fault in the first room: 6 mm inside the stairs.
            (beside + 0.006, 0.0, Err(BadStart::Blocked)),
            (3.0, 0.5, Err(BadStart::Blocked)),
            (0.0, -0.01, Err(BadStart::Blocked)),
            (0.0, 3.5, Err(BadStart::Blocked)),
            (0.0, -3.0, Err(BadStart::NoFloor)),
            (20.0, 0.0, Err(BadStart::NoFloor)),
        ] {
            assert_eq!(world.check_start(Vec3::new(x, 0.0, z)), expected, "{x} {z}");
        }
        let floor = "isotope-map 1\nspawn at 0 0 0\nbox min -1 -1 -1000 max 1 1 -999 texture a";
        let deep = Classic::new(&map_text::parse(floor.as_bytes()).unwrap());
        assert_eq!(deep.check_start(Vec3::Z * MAX_COORDINATE), Ok(()));
    }

    /// Random rooms led players to these places, where they could neither move
    /// nor stand up nor jump.
    #[test]
    fn wedged_players_can_get_out() {
        for (shapes, position) in [
            (
                "wedge min 1.024 -3.041 0 max 1.346 -2.571 0.848 texture a turn -3.5 rises -x
                wedge min 0.843 -3.631 0.626 max 2.749 -3.163 1.833 texture a rises -y
                wedge min 1.484 -2.589 0 max 3.339 -0.338 1.632 texture a turn 40.3 rises -y",
                Vec3::new(1.5387924, -2.7556002, 0.6034771),
            ),
            (
                "box min 904 895 0 max 905 905 5 texture a
                box min 901.815 898.012 0 max 903.831 898.812 0.525 texture a turn 111.8
                wedge min 902.795 899.324 0 max 903.958 900.232 2.556 texture a rises +y",
                Vec3::new(903.59265, 898.98987, 0.20648082),
            ),
            (
                "wedge min 0.09 0.592 0 max 0.434 2.733 1.436 texture a turn 121.5 rises +x
                wedge min 1.527 -0.751 0 max 4.452 1.64 2.837 texture a rises +y
                wedge min -1.338 -1.149 0 max 0.914 1.161 2.428 texture a rises +y",
                Vec3::new(1.1195999, 1.5684, 0.84971845),
            ),
        ] {
            let world = world(shapes);
            let mut wedged = PlayerState::at(position);
            wedged.ducked = true;
            let still = Command {
                duck: true,
                ..Command::default()
            };
            let touched = world.move_player(&mut wedged.clone(), &still, &[], TICK);
            assert_eq!(touched.ground, Some(0), "stands on a slope");
            let gets_out = (0..16).any(|direction| {
                let mut player = wedged;
                for tick in 0..180 {
                    let command = Command {
                        yaw: direction as f32 * std::f32::consts::TAU / 16.0,
                        jump: tick % 2 == 1,
                        ..RUN
                    };
                    world.move_player(&mut player, &command, &[], TICK);
                }
                (player.position - position).truncate().length() > 1.0
            });
            assert!(gets_out, "wedged at {position}");
        }
    }

    #[test]
    fn a_player_barely_inside_a_wall_gets_out_on_the_same_side() {
        let world = world("box min 2 -9 0 max 2.01 9 5 texture a");
        let touching = 2.0 - PLAYER_WIDTH / 2.0;
        let after = |depth: f32| {
            let from = Vec3::new(touching + depth, 0.0, 0.0);
            let back = Command {
                forward: -127,
                ..RUN
            };
            [RUN, back].map(|command| walk(&world, from, command, 60).position.x)
        };
        let [forward, back] = after(0.001);
        assert!(forward <= touching && back < 0.0, "{forward} {back}");
        // Deeper than rounding ever gets: stays, and never comes out behind.
        let deep = touching + 0.1;
        assert_eq!(after(0.1), [deep; 2]);
    }

    /// A closed room, 8 metres wide, full of random shapes. The first `movers` of
    /// them can move.
    fn random_room(random: &mut Random, middle: f32, movers: usize) -> Classic {
        let (low, high) = (middle - 4.0, middle + 4.0);
        let (outer_low, outer_high) = (low - 1.0, high + 1.0);
        let mut text = format!(
            "isotope-map 1
            spawn at 0 0 0
            box min {outer_low} {outer_low} -1 max {outer_high} {outer_high} 0 texture a
            box min {outer_low} {outer_low} 5 max {outer_high} {outer_high} 6 texture a
            box min {outer_low} {outer_low} 0 max {low} {outer_high} 5 texture a
            box min {high} {outer_low} 0 max {outer_high} {outer_high} 5 texture a
            box min {low} {outer_low} 0 max {high} {low} 5 texture a
            box min {low} {high} 0 max {high} {outer_high} 5 texture a\n"
        );
        for i in 0..12 {
            let x = random.between(low, high);
            let y = random.between(low, high);
            let z = if random.chance(2) {
                0.0
            } else {
                random.between(0.0, 3.0)
            };
            let (right, back) = (x + random.between(0.3, 3.0), y + random.between(0.3, 3.0));
            let top = z + random.between(0.2, 3.0);
            let turn = random.between(-180.0, 180.0);
            let kind = if random.chance(3) {
                "box"
            } else {
                "wedge rises +x"
            };
            text +=
                &format!("{kind} min {x} {y} {z} max {right} {back} {top} texture a turn {turn}");
            text += &if i < movers {
                format!(" entity m{i}\nentity mover name m{i}\n")
            } else {
                "\n".into()
            };
        }
        Classic::new(&map_text::parse(text.as_bytes()).unwrap())
    }

    const ROOMS: u32 = 300;

    /// Half of the rooms are far from the middle, where rounding is worst.
    #[test]
    fn nobody_leaves_a_random_room_or_hangs_in_it() {
        let mut random = Random(3);
        for room in 0..ROOMS {
            let middle = if room % 2 == 0 { 0.0 } else { 900.0 };
            let world = random_room(&mut random, middle, 0);
            for _ in 0..4 {
                let mut place = || middle + random.between(-3.5, 3.5);
                let start = Vec3::new(place(), place(), random.between(0.0, 3.0));
                if world.check_start(start).is_err() {
                    continue;
                }
                let mut player = PlayerState::at(start);
                let mut command = RUN;
                for tick in 0..900 {
                    match tick {
                        // Lets go of every key, to come to rest.
                        600.. => command = Command::default(),
                        _ if tick % 20 == 0 => command = random.command(),
                        _ => {}
                    }
                    world.move_player(&mut player, &command, &[], TICK);
                    let p = player.position - Vec3::new(middle, middle, 0.0);
                    assert!(
                        p.x.abs() < 4.0 && p.y.abs() < 4.0,
                        "room {room}: {player:?}"
                    );
                    assert!(p.z > -0.01 && p.z < 5.0, "room {room}: {player:?}");
                    let step = world.step(None);
                    assert!(step.fits(&player), "stuck in room {room}: {player:?}");
                }
                assert!(player.on_ground, "hangs in room {room}: {player:?}");
            }
        }
    }

    /// Everyone looks up and down, as `Random::command` says.
    #[test]
    fn random_ladders_never_leave_anyone_in_a_shape_or_outside() {
        let mut random = Random(11);
        let mut climbed = 0;
        for room in 0..ROOMS {
            let middle = if room % 2 == 0 { 0.0 } else { 900.0 };
            let mut world = random_room(&mut random, middle, 0);
            for _ in 0..6 {
                let mut place = || middle + random.between(-4.0, 3.5);
                let min = Vec3::new(place(), place(), random.between(0.0, 2.0));
                let size = [(); 3].map(|()| random.between(0.1, 2.0));
                let yaw = random.between(-3.2, 3.2);
                world.ladders.push(Ladder {
                    bounds: Bounds {
                        min,
                        max: min + Vec3::from(size) + Vec3::Z,
                    },
                    facing: Vec3::new(yaw.cos(), yaw.sin(), 0.0),
                });
            }
            for _ in 0..4 {
                let mut place = || middle + random.between(-3.5, 3.5);
                let start = Vec3::new(place(), place(), random.between(0.0, 3.0));
                if world.check_start(start).is_err() {
                    continue;
                }
                let mut player = PlayerState::at(start);
                let mut command = RUN;
                for tick in 0..900 {
                    if tick % 20 == 0 {
                        command = random.command();
                    }
                    let before = player.position.z;
                    world.move_player(&mut player, &command, &[], TICK);
                    let p = player.position - Vec3::new(middle, middle, 0.0);
                    let inside = p.x.abs() < 4.0 && p.y.abs() < 4.0 && p.z > -0.01 && p.z < 5.0;
                    assert!(inside, "room {room}, tick {tick}: {player:?}");
                    let step = world.step(None);
                    assert!(step.fits(&player), "room {room}, tick {tick}: {player:?}");
                    let is_higher = player.position.z > before && !player.on_ground;
                    climbed += u32::from(is_higher && step.ladder(&player).is_some());
                }
            }
        }
        assert!(climbed > 10_000, "{climbed}");
    }

    /// Everyone looks up and down, as `Random::command` says.
    #[test]
    fn random_waters_never_leave_anyone_in_a_shape_or_outside() {
        let mut random = Random(17);
        let (mut swum, mut climbed_out) = (0, 0);
        for room in 0..ROOMS {
            let middle = if room % 2 == 0 { 0.0 } else { 900.0 };
            let mut world = random_room(&mut random, middle, 0);
            for _ in 0..3 {
                let mut place = || middle + random.between(-5.0, 1.0);
                let min = Vec3::new(place(), place(), random.between(-1.0, 1.0));
                let size = [(); 3].map(|()| random.between(1.0, 6.0));
                let current = [(); 3].map(|()| random.between(-2.0, 2.0));
                let paint = map_api::Paint {
                    texture: 0,
                    u: Default::default(),
                    v: Default::default(),
                };
                world.volumes.push(Volume {
                    line: None,
                    min,
                    max: min + Vec3::from(size),
                    kind: VolumeKind::Water {
                        paint,
                        liquid: Default::default(),
                        drag: random.between(0.5, 10.0),
                        current: Vec3::from(current),
                    },
                    mover: None,
                    switch: None,
                });
            }
            for _ in 0..4 {
                let mut place = || middle + random.between(-3.5, 3.5);
                let start = Vec3::new(place(), place(), random.between(0.0, 3.0));
                if world.check_start(start).is_err() {
                    continue;
                }
                let mut player = PlayerState::at(start);
                let mut command = RUN;
                for tick in 0..900 {
                    if tick % 20 == 0 {
                        command = random.command();
                    }
                    world.move_player(&mut player, &command, &[], TICK);
                    let p = player.position - Vec3::new(middle, middle, 0.0);
                    let inside = p.x.abs() < 4.0 && p.y.abs() < 4.0 && p.z > -0.01 && p.z < 5.0;
                    assert!(inside, "room {room}, tick {tick}: {player:?}");
                    let step = world.step(None);
                    assert!(step.fits(&player), "room {room}, tick {tick}: {player:?}");
                    swum += u32::from(world.wet(&player).is_some_and(|wet| wet.swims));
                    climbed_out += u32::from(player.velocity.z == CLIMB_OUT_SPEED);
                }
            }
        }
        assert!(swum > 10_000 && climbed_out > 100, "{swum} {climbed_out}");
    }

    #[test]
    fn random_movers_never_leave_anyone_in_a_shape_or_outside() {
        let mut random = Random(5);
        let (mut moved, mut blocked) = (0, 0);
        for room in 0..ROOMS {
            let middle = if room % 2 == 0 { 0.0 } else { 900.0 };
            let mut world = random_room(&mut random, middle, 4);
            let mut players = Vec::new();
            for _ in 0..4 {
                let mut place = || middle + random.between(-3.5, 3.5);
                let start = Vec3::new(place(), place(), random.between(0.0, 3.0));
                if world.check_start(start).is_ok() {
                    players.push(PlayerState::at(start));
                }
            }
            let mut speeds = [Vec3::ZERO; 4];
            let mut command = RUN;
            for tick in 0..600 {
                for (mover, speed) in speeds.iter_mut().enumerate() {
                    if random.chance(60) {
                        // As fast as anything can move, now and then.
                        let most = if random.chance(3) { 0.34 } else { 0.03 };
                        *speed = Vec3::from([(); 3].map(|()| random.between(-most, most)));
                    }
                    let to = world.movers.list[mover].pose.place() + *speed;
                    let mut all: Vec<_> = players.iter_mut().collect();
                    if to.length() < 5.0 && world.move_mover(mover, to.into(), &mut all) {
                        moved += 1;
                    } else {
                        blocked += u32::from(to.length() < 5.0);
                        *speed = -*speed;
                    }
                }
                for player in &mut players {
                    if random.chance(20) {
                        command = random.command();
                    }
                    world.move_player(player, &command, &[], TICK);
                    let p = player.position - Vec3::new(middle, middle, 0.0);
                    let inside = p.x.abs() < 4.0 && p.y.abs() < 4.0 && p.z > -0.01 && p.z < 5.0;
                    assert!(inside, "room {room}, tick {tick}: {player:?}");
                    let step = world.step(None);
                    assert!(step.fits(player), "room {room}, tick {tick}: {player:?}");
                }
            }
        }
        assert!(moved > 100_000 && blocked > 100, "{moved} {blocked}");
    }

    /// Up to 60 shapes in little space. Most lie on a grid, so many touch each
    /// other or are equally near. Each has its own texture.
    fn random_heap(random: &mut Random) -> Map {
        let mut text = String::from(
            "isotope-map 1
            spawn at 0 0 0
            box min -9 -9 -1 max 9 9 0 texture floor
            ladder min 1 1 0 max 2 2 4 facing 90\n",
        );
        for i in 0..random.next() >> 33 & 63 {
            let mut number = |low: f32, high: f32| match i % 4 {
                0 => random.between(low, high),
                _ => (random.between(low, high) * 2.0).round() / 2.0,
            };
            let (x, y, z) = (number(-8.0, 6.0), number(-8.0, 6.0), number(-0.5, 3.0));
            let [a, b, c] = [x, y, z].map(|low| low + number(0.5, 3.0));
            let kind =
                ["box", "box", "wedge rises -y", "box turn 45", "box turn 90"][i as usize % 5];
            text += &format!("{kind} min {x} {y} {z} max {a} {b} {c} texture t{i}");
            text += &match i % 9 {
                8 => format!(" entity m{i}\nentity mover name m{i}\n"),
                _ => "\n".into(),
            };
        }
        map_text::parse(text.as_bytes()).unwrap()
    }

    /// The same world, but every search finds every shape.
    fn without_search(map: &Map) -> Classic {
        let mut world = Classic::new(map);
        let everywhere = (Vec3::NEG_INFINITY, Vec3::INFINITY);
        let count = world.fixed.solids.len();
        world.fixed.places = BoxTree::new(vec![everywhere; count]);
        world.movers.places = BoxTree::new(vec![everywhere; world.movers.list.len()]);
        let nowhere = Vec3::splat(1e9);
        assert!(
            world
                .fixed
                .places
                .near(nowhere, nowhere)
                .into_iter()
                .eq(0..count)
        );
        world
    }

    /// A world from `without_search` needs this after something has moved.
    fn find_every_mover(world: &mut Classic) {
        world.movers.strays.clear();
        let movers = world.movers.list.iter_mut();
        movers.for_each(|mover| mover.is_stray = false);
        let nowhere = Vec3::splat(1e9);
        let everything = world.movers.near(&Bounds {
            min: nowhere,
            max: nowhere,
        });
        assert!(everything.into_iter().eq(0..world.movers.list.len()));
    }

    /// Also at the edge of the largest map, where numbers are the least exact.
    #[test]
    fn movers_are_found_wherever_they_have_gone() {
        const COUNT: usize = 3 * MAX_STRAYS;
        let mut random = Random(7);
        let (mut met, mut stuck) = (0, 0);
        for middle in [0.0, MAX_COORDINATE - 20.0] {
            let mut text = String::from("isotope-map 1\nspawn at 0 0 0\n");
            for i in 0..COUNT {
                let at = [(); 3].map(|()| middle + random.between(-10.0, 10.0));
                let [x, y, z] = at;
                let [a, b, c] = at.map(|low| low + random.between(0.3, 2.0));
                text += &format!(
                    "box min {x} {y} {z} max {a} {b} {c} texture a entity m{i}
                    entity mover name m{i}\n"
                );
            }
            let map = map_text::parse(text.as_bytes()).unwrap();
            let mut worlds = [Classic::new(&map), without_search(&map)];
            for _ in 0..5_000 {
                let mover = random.next() as usize % COUNT;
                let to = Vec3::from([(); 3].map(|()| random.between(-3.0, 3.0)));
                worlds
                    .iter_mut()
                    .for_each(|world| world.place_mover(mover, to.into()));
                find_every_mover(&mut worlds[1]);
                let mover = random.next() as usize % COUNT;
                let by = Vec3::from([(); 3].map(|()| random.between(-2.0, 2.0)));
                let place = worlds[0].movers.list[mover].pose.place();
                let found = worlds
                    .each_ref()
                    .map(|world| Physics::sweep_mover(world, mover, place.into(), by, None));
                assert_eq!(found[0], found[1]);
                let hit = found[0].filter(|hit| hit.mover.is_some());
                met += u32::from(hit.is_some());
                stuck += u32::from(found[0].is_some_and(|hit| hit.normal == Vec3::ZERO));
            }
        }
        assert!(met > 1000 && stuck > 1000, "{met} {stuck}");
    }

    /// To the last bit, or client and server would move players differently.
    #[test]
    fn the_search_changes_nothing() {
        let bits = |v: Vec3| v.to_array().map(f32::to_bits);
        let mut random = Random(161);
        let (mut hits, mut stuck, mut grounds) = (0, 0, 0);
        for round in 0..300 {
            let map = random_heap(&mut random);
            let mut worlds = [Classic::new(&map), without_search(&map)];
            for mover in 0..map.movers.len() {
                let to = Vec3::from([(); 3].map(|()| random.between(-2.0, 2.0).round()));
                worlds
                    .iter_mut()
                    .for_each(|world| world.place_mover(mover, to.into()));
            }
            find_every_mover(&mut worlds[1]);
            for i in 0..200 {
                let mut place = |most: f32| match i % 2 {
                    0 => Vec3::from([(); 3].map(|()| random.between(-most, most))),
                    _ => Vec3::from([(); 3].map(|()| random.between(-most, most).round())),
                };
                let (from, by) = (place(9.0), place([0.1, 2.0, 20.0][i % 3]));
                let found = worlds.each_ref().map(|world| {
                    let step = world.step(None);
                    let hit = step.sweep(&PlayerState::at(from), by);
                    let of_map =
                        |s: &&Solid| world.fixed.solids.iter().position(|o| std::ptr::eq(o, *s));
                    hits += u32::from(hit.solid.is_some());
                    stuck += u32::from(hit.stuck);
                    (
                        (hit.fraction.to_bits(), bits(hit.normal), hit.stuck),
                        (hit.solid.is_some(), hit.solid.as_ref().and_then(of_map)),
                        (world.looked_at(from, by), world.check_start(from)),
                    )
                });
                assert_eq!(found[0], found[1], "round {round}: {from} {by}");
            }

            let mut start = PlayerState::at(Vec3::new(0.0, 0.0, 4.0));
            start.velocity = Vec3::from([(); 3].map(|()| random.between(-50.0, 50.0)));
            let mut players = [start; 2];
            let mut command = RUN;
            let other = PlayerState::at(Vec3::new(2.0, 0.0, 0.0)).bounds();
            for tick in 0..300 {
                if tick % 20 == 0 {
                    command = random.command();
                }
                let to = Vec3::Z * (tick as f32 * 0.05).sin();
                let ends = [0, 1].map(|i| {
                    let (world, player) = (&mut worlds[i], &mut players[i]);
                    let touched = world.move_player(player, &command, &[other], TICK);
                    let moved = world.move_mover(0, to.into(), &mut [player]);
                    grounds += u32::from(touched.ground.is_some());
                    (
                        touched,
                        moved,
                        world.ridden(player),
                        bits(player.position),
                        bits(player.velocity),
                    )
                });
                find_every_mover(&mut worlds[1]);
                assert_eq!(ends[0], ends[1], "round {round}, tick {tick}");
                assert_eq!(players[0], players[1]);
            }
        }
        assert!(
            hits > 10_000 && stuck > 10_000 && grounds > 10_000,
            "{hits} {stuck} {grounds}"
        );
    }

    #[test]
    fn a_step_that_is_not_a_number_finds_the_same() {
        let map = random_heap(&mut Random(2));
        let found = [Classic::new(&map), without_search(&map)].map(|world| {
            let mut player = PlayerState::at(Vec3::new(f32::NAN, 0.0, 1.0));
            player.velocity = Vec3::new(1.0, f32::INFINITY, 0.0);
            format!(
                "{:?} {player:?}",
                world.move_player(&mut player, &RUN, &[], TICK)
            )
        });
        assert_eq!(found[0], found[1]);
    }
}
