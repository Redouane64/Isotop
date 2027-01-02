// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Things that players push, pull, carry and throw, such as crates. They fall,
//! float, stack and ride on lifts.
//!
//! They always stay upright, unless the map wants them to turn freely and the program has a
//! simulation for that. Then that moves them, and only how players push, carry and throw
//! them is decided here.
//!
//! Only the server calculates them. It tells the clients each movement as a
//! `Motion` that goes a little further ahead, so that these can show it on time.

use modules::{Info, Module, RegisterError, Registry};
use physics_api::{
    Bounds, Contact, MAX_CARRIED_SIZE, MAX_PER_TICK, Motion, Physics, Pose, carried_place,
};
use std::cell::Ref;
use world::{
    Body, EntityId, EntityType, EntityTypes, Error, Free, Meaning, Player, PlayerId, Vec3, World,
};

pub struct PushablesModule;

impl Module for PushablesModule {
    fn info(&self) -> Info {
        Info {
            name: "pushables",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.slot::<EntityTypes>().register(pushable())?;
        Ok(())
    }
}

const GRAVITY: f32 = 20.32;
/// In metres a second. Faster ones could jump over a player.
const FASTEST: f32 = 30.0;
/// How quickly it gets as fast as it is pushed, and stops again.
const GRIP: f32 = 20.0;
/// How far below it the ground may be.
const GROUND_REACH: f32 = 0.02;
/// How far what lies on it can be in it, until the server separates them.
const LOAD_SUNK: f32 = 0.003;
/// Edges up to this high don't stop it, such as that of a lift in the floor.
const STEP: f32 = 0.05;
/// Steeper slopes don't hold it: the upward part of their normal.
const LEVEL: f32 = 0.7;
/// Who is this close pushes it. Players fall behind a little while they push.
const TOUCH: f32 = 0.15;
/// Pulling is this much faster than pushing, to keep up with who walks.
const PULL: f32 = 2.0;
/// A pulled one stops this far from the player.
const PULL_GAP: f32 = 0.1;
/// How fast it rises in water if it floats, and sinks if it doesn't.
const RISE: f32 = 1.2;
const SINK: f32 = 1.5;
const WATER_GRIP: f32 = 4.0;
/// It floats without moving once its middle is this close to the surface, in metres,
/// and it is this slow. Otherwise it would go up and down forever.
const CALM_DEPTH: f32 = 0.03;
const CALM_SPEED: f32 = 0.1;
/// After as many steps at rest, it sleeps. One is not enough: the logic of what it
/// lies on may have put that elsewhere, where it only gets after the step.
const ASLEEP: f64 = 2.0;
/// How many ticks ahead the clients know its way.
const AHEAD: u32 = 12;
/// A way that differs by less after most of these ticks need not be told anew.
const SAME: f32 = 2e-4;
/// How fast something that turns freely turns when it is thrown, in radians for each metre
/// that it flies.
const THROWN_SPIN: f32 = 0.5;
/// The same as `GRIP` for something that turns freely: its friction is not part of this, and
/// others may lie on it.
const STRENGTH: f32 = 80.0;
/// What turns freely can be this far in what it lies on or leans against, in metres, and has
/// to get out of it to stand up.
const ROOM: f32 = 0.01;

fn pushable() -> EntityType {
    EntityType::new(
        "pushable",
        "A thing that players push by walking against it, and pull with the use key",
    )
    .with_icon("package")
    .property(
        "speed",
        2.5,
        "How fast a player pushes it",
    )
    .unit("m/s", 0.25)
    .range(0.0, None)
    .property(
        "carry",
        false,
        "Players pick it up with the use key instead of pulling it. It must be at most 0.8 metres in each direction",
    )
    .property(
        "throw_action",
        "throw",
        "The action of the game that throws it, by its name in the controls. Without that action, players can only set it down",
    )
    .means(Meaning::Action)
    .property("throw", 8.0, "How fast it flies when thrown")
    .unit("m/s", 0.5)
    .range(0.0, None)
    .property("floats", true, "It floats in water")
    .property(
        "turns",
        false,
        "It turns freely: it falls over edges, rolls down stairs and tips over. In a game without such a simulation it stays upright",
    )
    .property("use", true, "Players see that they can use it")
    .state("velocity", Vec3::ZERO, "In metres a second, relative to what it stands on")
    .state("pulled", false, "A player pulls it")
    .state("rest", 0.0, "For how many steps it has been lying still, up to 2")
    .state("ground", None, "What it lies on, unless that belongs to the map itself")
    .state("above", Vec3::ZERO, "Where its middle would be if its ground were where the map puts that")
    .needs_shapes()
    .logic(run)
}

fn run(world: &mut World, id: EntityId) -> Result<(), Error> {
    let pressed = world.take_press(id)?;
    let released = world.take_release(id)?;
    // Also when it is not free to move, or it would fly off later.
    let blow = world.take_blow(id)?;
    let body = *world.body(id)?;
    if !body.loose {
        world.body_mut(id)?.loose = true;
    }
    let turns = follow_choice(world, id)?;
    let body = *world.body(id)?;
    if let Some(holder) = body.carried_by {
        return carry(world, id, holder, pressed);
    }
    if !body.is_there || body.hidden {
        return Ok(()); // Waits for room.
    }
    if pressed && world.get(id, "carry")? {
        let size = body.bounds.max - body.bounds.min;
        let user = world.user(id)?.filter(|user| !has_something(world, *user));
        if let Some(user) = user
            && size.max_element() <= MAX_CARRIED_SIZE
        {
            world.body_mut(id)?.carried_by = Some(user);
            // `World::put_down` can end the carrying without asking here.
            world.set(id, "velocity", Vec3::ZERO)?;
            return carry(world, id, user, false);
        }
    }
    if pressed || released {
        let pulls = pressed && !released && !world.get::<bool>(id, "carry")?;
        world.set(id, "pulled", pulls)?;
    }
    let pusher = wanted(world, id, turns)?;
    if turns {
        let push = blow.map_or(Vec3::ZERO, |blow| blow.push);
        return push_freely(world, id, pusher, push);
    }
    let has_changed = world.take_change(id)? || blow.is_some();
    let rest: f64 = world.get(id, "rest")?;
    let is_as_before =
        rest > 0.0 && !has_changed && pusher == Vec3::ZERO && lies_as_before(world, id, &body)?;
    if is_as_before && rest >= ASLEEP {
        return Ok(());
    }
    let floats = world.get(id, "floats")?;
    let here = world.pose(id)?.place();
    let velocity: Vec3 = world.get(id, "velocity")?;
    let velocity = match blow {
        Some(blow) => (velocity + blow.push).clamp_length_max(FASTEST),
        None => velocity,
    };
    let Some(step) = Step::new(world, &body, here).map(|step| step.run(velocity, pusher, floats))
    else {
        return Ok(());
    };
    world.body_mut(id)?.motion = step.motion;
    world.set(id, "velocity", step.velocity)?;
    let now = world.tick();
    let above = match step.rests_on {
        Some(ground) if is_still(step.motion, now) => above(world, &body, step.motion, ground),
        _ => None,
    };
    let Some((ground, above)) = step.rests_on.zip(above) else {
        return match rest > 0.0 {
            true => world.set(id, "rest", 0.0),
            false => Ok(()),
        };
    };
    let is_same = is_as_before && world.get::<Option<EntityId>>(id, "ground")? == ground;
    world.set(id, "rest", if is_same { rest + 1.0 } else { 1.0 })?;
    world.set(id, "ground", ground)?;
    world.set(id, "above", above)
}

/// Whether it turns freely now: if the map or a script wants it, and the program can.
fn follow_choice(world: &mut World, id: EntityId) -> Result<bool, Error> {
    let body = *world.body(id)?;
    let turns = world.get(id, "turns")? && world.has_simulation() && !body.stays_upright;
    match body.free {
        None if turns => {
            let free = Free {
                velocity: world.get(id, "velocity")?,
                ..Free::default()
            };
            world.body_mut(id)?.free = Some(free);
        }
        Some(_) if !turns => {
            world.body_mut(id)?.free = None;
            stand_up(world, id)?;
        }
        // The program could not let it turn after all, such as one from a saved game.
        None if body.stays_upright && world.pose(id)?.is_turned() => stand_up(world, id)?,
        _ => {}
    }
    Ok(turns)
}

/// Puts it upright where its middle is, or beside that if it has no room there: on the same
/// ground, and away from a wall that it leans against.
fn stand_up(world: &mut World, id: EntityId) -> Result<(), Error> {
    let body = *world.body(id)?;
    let (pose, middle) = (world.pose(id)?, middle(&body));
    let here = pose.apply(middle) - middle;
    let half = |bounds: Bounds| (bounds.max - bounds.min) / 2.0;
    let missing = half(body.bounds) - half(pose.bounds(body.bounds)) + ROOM;
    let missing = missing.max(Vec3::ZERO);
    let sides = [0.0, 1.0, -1.0];
    let ways = sides
        .iter()
        .flat_map(|x| sides.map(|y| Vec3::new(*x, y, 1.0)));
    let free = world.physics().and_then(|physics| {
        let mut places = ways.map(|way| here + way * missing);
        places.find(|place| {
            let inside = physics.sweep_mover(body.mover, (*place).into(), Vec3::ZERO, None);
            inside.is_none()
        })
    });
    world.body_mut(id)?.jump(free.unwrap_or(here));
    world.set(id, "rest", 0.0)
}

/// For one that turns freely: players and blows only change how fast it is, and the program
/// moves it.
fn push_freely(world: &mut World, id: EntityId, wanted: Vec3, blow: Vec3) -> Result<(), Error> {
    let body = *world.body(id)?;
    let Some(mut free) = body.free else {
        return Ok(());
    };
    free.floats = world.get(id, "floats")?;
    if blow != Vec3::ZERO {
        free.velocity = (free.velocity + blow).clamp_length_max(FASTEST);
    }
    if wanted != Vec3::ZERO
        && let Some(drag) = grip(world, id, &body)?
    {
        let (way, wanted) = (wanted.normalize(), wanted.length() / drag);
        // What is faster already rolls on.
        let missing = (wanted - free.velocity.dot(way)).max(0.0);
        free.velocity += way * missing.min(STRENGTH * world.step_length().as_secs_f32());
    }
    if Some(free) != body.free {
        world.body_mut(id)?.free = Some(free);
    }
    let rest = if free.rests { ASLEEP } else { 0.0 };
    if world.get::<f64>(id, "rest")? != rest {
        world.set(id, "rest", rest)?;
    }
    if world.get::<Vec3>(id, "velocity")? != free.velocity {
        world.set(id, "velocity", free.velocity)?;
    }
    Ok(())
}

/// How much what is around it slows down who pushes it: 1 on the ground, and the drag of
/// water. `None` in the air, where nobody can push it.
fn grip(world: &World, id: EntityId, body: &Body) -> Result<Option<f32>, Error> {
    let pose = world.pose(id)?;
    let Some(physics) = world.physics() else {
        return Ok(None);
    };
    if let Some(water) = physics.water(pose.apply(middle(body))) {
        return Ok(Some(water.drag.max(1.0)));
    }
    let ground = physics.sweep_mover(body.mover, pose, Vec3::NEG_Z * 2.0 * GROUND_REACH, None);
    Ok(ground.map(|_| 1.0))
}

/// Whether neither it nor what it lies on has moved since that was written down.
/// Then only wind or water that has just begun to move can make it move: whatever comes into
/// it moves it.
fn lies_as_before(world: &World, id: EntityId, body: &Body) -> Result<bool, Error> {
    let ground = world.get(id, "ground")?;
    Ok(is_still(body.motion, world.tick())
        && !is_swept(world, body)
        && above(world, body, body.motion, ground) == Some(world.get(id, "above")?))
}

fn is_swept(world: &World, body: &Body) -> bool {
    let pose = body.motion.at(world.tick(), world.paths());
    world.physics().is_some_and(|physics| {
        let water = physics.water(pose.apply(middle(body)));
        let force = physics.force(&pose.bounds(body.bounds), Some(body.mover));
        match water {
            Some(water) => water.current != Vec3::ZERO || force.throws(),
            None => force.moves(GRAVITY),
        }
    })
}

/// Where its middle would be if its ground were where the map puts that. `None` if the
/// ground moves or is not there.
fn above(world: &World, body: &Body, motion: Motion, ground: Option<EntityId>) -> Option<Vec3> {
    let now = world.tick();
    let ground = match ground {
        Some(id) => {
            let body = world.body(id).ok().filter(|body| body.is_there)?;
            is_still(body.motion, now).then(|| world.pose(id).ok())??
        }
        None => Pose::HOME,
    };
    let place = motion.at(now, world.paths()).place();
    Some(ground.undo(middle(body) + place))
}

/// The middle of its shapes, where the map puts them.
fn middle(body: &Body) -> Vec3 {
    (body.bounds.min + body.bounds.max) / 2.0
}

fn is_still(motion: Motion, now: u32) -> bool {
    motion.has_arrived(now)
}

/// Whether a player already carries another one.
fn has_something(world: &World, player: PlayerId) -> bool {
    world
        .ids()
        .filter_map(|id| world.body(id).ok())
        .any(|body| body.carried_by == Some(player))
}

fn carry(world: &mut World, id: EntityId, holder: PlayerId, pressed: bool) -> Result<(), Error> {
    let body = *world.body(id)?;
    let here = body.motion.end(world.paths()).place();
    let player = world.player(holder).copied();
    let Some(player) = player.filter(|_| world.fallen(holder).is_none()) else {
        // Left, or fallen. It appears once nobody else is in the way.
        let body = world.body_mut(id)?;
        body.carried_by = None;
        body.jump(here);
        set_free(body, Vec3::ZERO, Vec3::ZERO);
        return world.set(id, "velocity", Vec3::ZERO);
    };
    let (min, max) = (body.bounds.min, body.bounds.max);
    let (middle, half) = ((min + max) / 2.0, (max - min) / 2.0);
    let held = world
        .physics()
        .map(|physics| carried_place(&**physics, &player.state, player.direction, half));
    let to = held.map_or(here, |held| held - middle);
    world.body_mut(id)?.motion = Motion::still(to);
    let is_free = !world.players().iter().any(|player| {
        let body = player.state.bounds();
        // Who lies there is in nobody's way.
        world.fallen(player.id).is_none()
            && (min + to).cmplt(body.max).all()
            && (max + to).cmpgt(body.min).all()
    });
    // Not every game has the action.
    let action = world.action(world.get(id, "throw_action")?).ok();
    let throws = action.is_some_and(|number| player.actions.held & 1 << number != 0);
    if (pressed || throws) && is_free {
        let speed = match throws {
            true => world.get::<f64>(id, "throw")?.clamp(0.0, FASTEST.into()) as f32,
            false => 0.0,
        };
        let velocity = player.state.velocity + player.direction * speed;
        let velocity = velocity.clamp_length_max(FASTEST);
        // Its upper side goes ahead.
        let spin = Vec3::Z.cross(player.direction) * speed * THROWN_SPIN;
        let body = world.body_mut(id)?;
        body.carried_by = None;
        body.jump(to);
        set_free(body, velocity, spin);
        world.set(id, "pulled", false)?;
        world.set(id, "velocity", velocity)?;
    }
    Ok(())
}

/// For one that turns freely. Nothing happens to others.
fn set_free(body: &mut Body, velocity: Vec3, spin: Vec3) {
    if let Some(free) = &mut body.free {
        (free.velocity, free.spin) = (velocity, spin);
    }
}

/// How fast the players around it want to move it.
fn wanted(world: &World, id: EntityId, turns: bool) -> Result<Vec3, Error> {
    let speed = world.get::<f64>(id, "speed")?.clamp(0.0, 20.0) as f32;
    let puller = match world.get(id, "pulled")? {
        true => world.user(id)?,
        false => None,
    };
    let Bounds { min, max } = world.bounds(id)?;
    let mut sum = Vec3::ZERO;
    let players = world.players().iter();
    // Who lies there has no feet on the ground.
    for player in players.filter(|player| world.fallen(player.id).is_none()) {
        if Some(player.id) == puller {
            sum += pull(player, min, max, speed * PULL);
            continue;
        }
        let side = match turns {
            true if !is_near(player, min, max) => None,
            true => side_ahead(world, world.body(id)?.mover, player),
            false => side_of(player, min, max),
        };
        let Some(side) = side else {
            continue;
        };
        let push = player.wish.dot(side);
        // Not someone who only walks along it.
        if push > 0.5 * player.wish.length() {
            sum += side * push * speed;
        }
    }
    Ok(sum.clamp_length_max(speed * PULL))
}

/// Which way a player who touches the box pushes it. `None` if they don't, or
/// stand on it.
fn side_of(player: &Player, min: Vec3, max: Vec3) -> Option<Vec3> {
    let body = player.state.bounds();
    if body.min.z > max.z - 0.05 || body.max.z < min.z + 0.05 {
        return None;
    }
    // How far they are apart on each side. Less than nothing if they overlap.
    let sides = [
        (Vec3::X, min.x - body.max.x),
        (Vec3::NEG_X, body.min.x - max.x),
        (Vec3::Y, min.y - body.max.y),
        (Vec3::NEG_Y, body.min.y - max.y),
    ];
    let (side, apart) = sides.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    (-TOUCH..TOUCH).contains(&apart).then_some(side)
}

fn is_near(player: &Player, min: Vec3, max: Vec3) -> bool {
    let body = player.state.bounds();
    (body.min - TOUCH).cmplt(max).all() && (body.max + TOUCH).cmpgt(min).all()
}

/// The same for something that is turned in any way: the side that the player walks against.
fn side_ahead(world: &World, mover: usize, player: &Player) -> Option<Vec3> {
    let way = player.wish.try_normalize()?;
    let Bounds { min, max } = player.state.bounds();
    // What only touches the player is not in the way, nor is the ground.
    let half = (max - min) / 2.0 - Vec3::new(0.01, 0.01, 0.05);
    let hit = (world.physics()?).sweep((min + max) / 2.0, way * TOUCH, half)?;
    let side = -hit.normal.with_z(0.0);
    (hit.mover == Some(mover) && hit.normal.z < LEVEL)
        .then(|| side.try_normalize())
        .flatten()
}

/// It follows whoever pulls it, and also goes back with them.
fn pull(player: &Player, min: Vec3, max: Vec3, speed: f32) -> Vec3 {
    let velocity = player.state.velocity.with_z(0.0).clamp_length_max(speed);
    let body = player.state.bounds();
    if body.min.z > max.z - 0.05 {
        // It would carry whoever stands on it, who then gets ever further.
        return Vec3::ZERO;
    }
    let nearest = player.state.position.clamp(min, max);
    let away = (player.state.position - nearest).with_z(0.0);
    let is_close = (body.min - PULL_GAP).cmplt(max).all() && (body.max + PULL_GAP).cmpgt(min).all();
    match is_close && velocity.dot(away) < 0.0 {
        // Walks against it, which pushes it.
        true => velocity / PULL,
        false => velocity,
    }
}

/// One step of one of them.
struct Step<'a> {
    world: &'a World,
    physics: Ref<'a, Box<dyn Physics>>,
    body: &'a Body,
    now: u32,
    seconds: f32,
    place: Vec3,
}

/// What it stands on.
struct Ground {
    /// The mover, and how it moves.
    mover: Option<(usize, Motion)>,
    /// How far below it that is, in metres.
    below: f32,
    /// How far it has to go up to be on it.
    sunk: f32,
    /// The entity of the mover.
    entity: Option<EntityId>,
    /// It is known what holds it, and that this will go on.
    is_sure: bool,
}

/// What became of it in one step.
struct Moved {
    /// How it moves from here.
    motion: Motion,
    velocity: Vec3,
    /// If it came to rest: the entity it lies on, or `None` for the map and water.
    rests_on: Option<Option<EntityId>>,
}

impl<'a> Step<'a> {
    fn new(world: &'a World, body: &'a Body, place: Vec3) -> Option<Self> {
        let now = world.tick();
        Some(Self {
            world,
            physics: world.physics()?,
            body,
            now,
            seconds: world.step_length().as_secs_f32(),
            place,
        })
    }

    fn sweep(&self, place: Vec3, by: Vec3, without: Option<usize>) -> Option<Contact> {
        (self.physics).sweep_mover(self.body.mover, place.into(), by, without)
    }

    fn run(&self, mut velocity: Vec3, wanted: Vec3, floats: bool) -> Moved {
        // A player is below it or in the way, who has no room.
        if self.body.blocked {
            velocity = Vec3::ZERO;
        }
        let middle = middle(self.body) + self.place;
        let water = self.physics.water(middle);
        let space = Pose::from(self.place).bounds(self.body.bounds);
        let force = self.physics.force(&space, Some(self.body.mover));
        let mut place = self.place;
        let mut ground = self.ground(velocity);
        // In water, only a jump pad is strong enough.
        let flies = force.throw.z > 0.0 || water.is_none() && force.lifts(GRAVITY);
        if flies && let Some(ground) = ground.take() {
            // It keeps the speed of a lift that it leaves.
            place.z += ground.sunk;
            velocity += self.ride(&ground, middle) / self.seconds;
        }
        velocity = force.thrown(velocity);
        let is_thrown = force.throws();
        let drift = if water.is_none() {
            force.drift()
        } else {
            Vec3::ZERO
        };
        let wanted = wanted + drift;
        let drifts = water.is_some_and(|water| water.current != Vec3::ZERO);
        let is_afloat = floats && water.is_some_and(|water| water.depth < CALM_DEPTH);
        if let Some(water) = water {
            let share = 1.0 - (-WATER_GRIP * water.drag * self.seconds).exp();
            let up = match floats {
                // Until its middle is at the surface.
                true => RISE.min(water.depth / self.seconds),
                false => -SINK / water.drag,
            };
            let goal = water.current + wanted / water.drag + Vec3::Z * up;
            velocity += (goal - velocity) * share;
            let is_calm = is_afloat && !drifts && wanted == Vec3::ZERO;
            if is_calm && velocity.length() < CALM_SPEED {
                velocity = Vec3::ZERO;
            }
        } else if ground.is_some() || self.body.blocked {
            let missing = wanted - velocity.with_z(0.0);
            let gain = missing.clamp_length_max(GRIP * self.seconds);
            velocity = velocity.with_z(0.0) + gain;
        }
        if ground.is_none() && water.is_none() {
            velocity += (force.push - Vec3::Z * GRAVITY * force.gravity) * self.seconds;
        }
        velocity = velocity.clamp_length_max(FASTEST);

        let (mut ride, mut stepped) = (None, false);
        // Onto the ground, and not only close to it.
        if let Some(ground) = &ground
            && water.is_none()
            && ground.below > SAME
        {
            place.z -= ground.below;
            stepped = true;
        }
        if let Some(ground) = &ground
            && let Some((mover, motion)) = ground.mover
        {
            let by = self.ride(ground, middle) + Vec3::Z * ground.sunk;
            let hit = self.carried(place, by, mover);
            place += by * hit.map_or(1.0, |hit| hit.share);
            ride = hit.is_none().then_some((mover, motion));
        }
        if velocity.length() < 1e-3 && ground.is_some() {
            velocity = Vec3::ZERO;
        } else if let Some(over) = ground.as_ref().and_then(|_| self.step_up(place, velocity)) {
            (place, stepped) = (over, true);
        } else {
            place += self.slide(place, &mut velocity);
        }
        let motion = match stepped {
            // It does not go on upwards or downwards.
            true => Motion::new(self.place, place, self.now, 1).unwrap_or(Motion::still(place)),
            false => self.motion(place, ride, velocity),
        };
        // Something above it may hold down what floats and is not at the surface.
        let could_rise = floats && water.is_some() && !is_afloat;
        let is_held = match &ground {
            Some(ground) => ground.is_sure && !could_rise,
            None => is_afloat,
        };
        let is_at_rest = is_held
            && !drifts
            && !is_thrown
            && velocity == Vec3::ZERO
            && wanted == Vec3::ZERO
            && !self.body.blocked;
        Moved {
            motion,
            velocity,
            rests_on: is_at_rest.then(|| ground?.entity),
        }
    }

    /// How far its ground takes it along in this step.
    fn ride(&self, ground: &Ground, middle: Vec3) -> Vec3 {
        ground.mover.map_or(Vec3::ZERO, |(_, motion)| {
            let at = |tick| motion.at(tick, self.world.paths());
            at(self.now).carry_by(at(self.now + 1), middle)
        })
    }

    /// The first thing in its way when its ground takes it along. What lies on it is none,
    /// because that goes the same way.
    fn carried(&self, place: Vec3, by: Vec3, ground: usize) -> Option<Contact> {
        let hit = self.sweep(place, by, Some(ground))?;
        let (place, hit) = match hit.normal == Vec3::ZERO {
            true => {
                let place = place - Vec3::Z * LOAD_SUNK;
                (place, self.sweep(place, by, Some(ground))?)
            }
            false => (place, hit),
        };
        let load = hit.mover.and_then(|mover| self.world.entity_of(mover));
        let load = load.and_then(|id| self.world.body(id).ok());
        if hit.normal.z < -LEVEL && load.is_some_and(|body| body.loose) {
            let below = place - Vec3::Z * (by.z.max(0.0) + LOAD_SUNK);
            return self.sweep(below, by, Some(ground));
        }
        Some(hit)
    }

    /// Where it gets to over a low edge, if one is in its way.
    fn step_up(&self, place: Vec3, velocity: Vec3) -> Option<Vec3> {
        let by = velocity.with_z(0.0) * self.seconds;
        let edge = self.sweep(place, by, None)?;
        if edge.normal == Vec3::ZERO || edge.normal.z > 0.01 {
            return None;
        }
        let up = Vec3::Z * STEP;
        let is_free = self.sweep(place, up, None).is_none();
        if !is_free || self.sweep(place + up, by, None).is_some() {
            return None;
        }
        let down = self.sweep(place + up + by, -up, None)?;
        Some(place + by + up * (1.0 - down.share))
    }

    fn ground(&self, velocity: Vec3) -> Option<Ground> {
        if velocity.z > 0.01 {
            return None;
        }
        let hit = self.sweep(self.place, Vec3::NEG_Z * GROUND_REACH, None)?;
        if hit.normal == Vec3::ZERO
            && let Some((mover, sunk)) = self.sunk()
        {
            return Some(self.ground_on(Some(mover), 0.0, sunk, true));
        }
        // Inside something it stays where it is, instead of falling through.
        if hit.normal != Vec3::ZERO && hit.normal.z < LEVEL {
            return None;
        }
        let below = GROUND_REACH * hit.share;
        Some(self.ground_on(hit.mover, below, 0.0, hit.normal != Vec3::ZERO))
    }

    /// The mover that it has to go up a little to lie on, and how far.
    fn sunk(&self) -> Option<(usize, f32)> {
        let sunk = |most| (self.physics).sunk_into(self.body.mover, self.place.into(), most);
        sunk(GROUND_REACH).or_else(|| {
            // What turns freely moves after this one, so it can have come up by a whole step.
            let (mover, up) = sunk(MAX_PER_TICK / 2.0)?;
            let body = self.world.body(self.world.entity_of(mover)?).ok()?;
            body.free.map(|_| (mover, up))
        })
    }

    fn ground_on(&self, mover: Option<usize>, below: f32, sunk: f32, is_known: bool) -> Ground {
        let entity = mover.and_then(|mover| self.world.entity_of(mover));
        let body = entity.and_then(|id| self.world.body(id).ok());
        Ground {
            below,
            sunk,
            mover: mover.zip(body.map(|body| body.motion)),
            entity,
            is_sure: is_known && mover.is_some() == entity.is_some(),
        }
    }

    /// Moves along surfaces, and returns how far.
    fn slide(&self, place: Vec3, velocity: &mut Vec3) -> Vec3 {
        let (mut by, mut done) = (*velocity * self.seconds, Vec3::ZERO);
        let mut surfaces: Vec<Vec3> = Vec::new();
        for _ in 0..4 {
            let Some(hit) = self.sweep(place + done, by, None) else {
                return done + by;
            };
            if hit.normal == Vec3::ZERO {
                *velocity = Vec3::ZERO;
                return done;
            }
            done += by * hit.share;
            surfaces.push(hit.normal);
            by = along(by * (1.0 - hit.share), &surfaces);
            // A slope below it only turns the way, and doesn't slow it down.
            if hit.normal.z < LEVEL || velocity.z < 0.0 {
                *velocity = along(*velocity, &surfaces);
            }
        }
        done
    }

    /// The way to a place at the next tick, and on in the same direction. It stays the
    /// one that the clients already know, if that is as good.
    fn motion(&self, to: Vec3, ride: Option<(usize, Motion)>, velocity: Vec3) -> Motion {
        let now = self.now;
        let old = self.body.motion;
        let by = to - self.place;
        let is_same = |new: Motion| {
            let place = |motion: Motion, tick| motion.at(tick, self.world.paths()).place();
            let near = |tick| place(old, tick).distance(place(new, tick)) < SAME;
            near(now + 1) && near(now + AHEAD / 2) && !self.body.jumped
        };
        let ride = ride.filter(|(_, ride)| velocity == Vec3::ZERO && !ride.has_arrived(now));
        let beside = ride.and_then(|(_, ride)| {
            let ground = ride.at(now, self.world.paths());
            // It stays upright on what is turned.
            let ride = (!ground.is_turned()).then_some(ride)?;
            ride.beside(self.place - ground.place())
        });
        let new = if let Some(beside) = beside {
            // Goes exactly where its ground goes, also when that arrives.
            beside
        } else if velocity == Vec3::ZERO && ride.is_none() {
            Motion::still(to)
        } else if by.length_squared() < 1e-12 {
            Motion::still(self.place)
        } else {
            let ticks = AHEAD as f32;
            let ground = ride.map(|(mover, _)| mover);
            let free = self.sweep(to, by * (ticks - 1.0), ground);
            let free = 1.0 + (free.map_or(1.0, |hit| hit.share) * (ticks - 1.0)).floor();
            let end = self.place + by * free;
            Motion::new(self.place, end, now, free as u32).unwrap_or(Motion::still(to))
        };
        if is_same(new) { old } else { new }
    }
}

/// The part of a way that leads into none of the surfaces.
fn along(way: Vec3, surfaces: &[Vec3]) -> Vec3 {
    let is_free = |way: Vec3| surfaces.iter().all(|normal| way.dot(*normal) >= -1e-5);
    let mut tries = surfaces.iter().map(|n| way - *n * way.dot(*n).min(0.0));
    if let Some(way) = tries.find(|way| is_free(*way)) {
        return way;
    }
    for (i, a) in surfaces.iter().enumerate() {
        for b in &surfaces[i + 1..] {
            let crease = a.cross(*b).normalize_or_zero();
            let way = crease * crease.dot(way);
            if is_free(way) {
                return way;
            }
        }
    }
    Vec3::ZERO
}
