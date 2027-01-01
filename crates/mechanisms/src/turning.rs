// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What everything that turns shares. Angles are in degrees.

use physics_api::{Bounds, Motion, Pose, Turn, Way};
use world::{EntityId, EntityType, Error, Meaning, Vec3, World};

/// Angles that are as close as this are the same.
const NEAR: f64 = 0.01;

/// Which place something turns around unless the map chooses one.
#[derive(Clone, Copy)]
pub enum Around {
    /// The end of its longest side across the axis, as doors and levers do.
    Edge,
    Middle,
}

impl Around {
    fn property(self) -> &'static str {
        match self {
            Self::Edge => "hinge",
            Self::Middle => "center",
        }
    }

    fn of(self, bounds: &Bounds, axis: Vec3) -> Vec3 {
        let Bounds { min, max } = *bounds;
        let mut place = (min + max) / 2.0;
        if let Self::Edge = self {
            let along = axis.abs().max_position();
            let mut across = (max - min).to_array();
            across[along] = -1.0;
            let longest = Vec3::from(across).max_position();
            place[longest] = min[longest];
        }
        place
    }
}

/// Adds the properties that [`turn`] needs.
pub fn turning(entity_type: EntityType, around: Around, speed: f64) -> EntityType {
    let place = match around {
        Around::Edge => {
            "A place in the map on the line that it turns around. With 0 0 0, an end of its \
             longest side"
        }
        Around::Middle => {
            "A place in the map on the line that it turns around. With 0 0 0, the middle of its \
             shapes"
        }
    };
    entity_type
        .property("speed", speed, "How fast it turns")
        .unit("degrees/s", 15.0)
        .range(0.0, 680.0)
        .property(around.property(), Vec3::ZERO, place)
        .unit("m", 0.25)
        .means(Meaning::Place)
        .property(
            "axis",
            Vec3::Z,
            "The direction of the line that it turns around. Upright by default",
        )
        .means(Meaning::Way)
        .state("turned", 0.0, "How far it is turned")
        .needs_shapes()
}

/// Adds the properties that [`tell`] needs.
pub fn telling(entity_type: EntityType, tells_at: &str) -> EntityType {
    entity_type
        .links("target", "What it activates when it has turned")
        .property("tells_at", tells_at, "Where it activates others")
        .choices(&[
            ("both", "At both ends"),
            ("away", "Only when it is fully turned"),
            ("home", "Only when it is back where the map puts it"),
        ])
        .state("told", false, "The end where it was last is the other one")
}

pub fn is_near(a: f64, b: f64) -> bool {
    (a - b).abs() < NEAR
}

/// How far it is turned now. Call this at every step, because something in its way makes
/// its motion forget the angle.
pub fn turned(world: &mut World, id: EntityId) -> Result<f64, Error> {
    if let Way::Turn(turn) = world.body(id)?.motion.way() {
        let angle = turn.angle(world.tick().saturating_sub(turn.start));
        world.set(id, "turned", f64::from(angle.to_degrees()))?;
    }
    world.get(id, "turned")
}

/// Activates others when it gets to an end: `far`, or where the map puts it.
pub fn tell(world: &mut World, id: EntityId, far: f64) -> Result<(), Error> {
    let turned: f64 = world.get(id, "turned")?;
    let is_away = is_near(turned, far);
    if !is_away && !is_near(turned, 0.0) || is_away == world.get::<bool>(id, "told")? {
        return Ok(());
    }
    world.set(id, "told", is_away)?;
    let tells = match world.get::<&str>(id, "tells_at")? {
        "away" => is_away,
        "home" => !is_away,
        _ => true,
    };
    match tells {
        true => world.activate_linked(id, "target"),
        false => Ok(()),
    }
}

/// The line that it turns around: a place on it, and its direction.
pub fn line(world: &World, id: EntityId, around: Around) -> Result<(Vec3, Vec3), Error> {
    let axis: Vec3 = world.get(id, "axis")?;
    let axis = axis.try_normalize().unwrap_or(Vec3::Z);
    let place: Vec3 = world.get(id, around.property())?;
    Ok(match place == Vec3::ZERO {
        true => (around.of(&world.body(id)?.bounds, axis), axis),
        false => (place, axis),
    })
}

/// Sets off at a tick, from where it is to an angle.
pub fn turn(
    world: &mut World,
    id: EntityId,
    around: Around,
    to: f64,
    start: u32,
) -> Result<(), Error> {
    let from: f64 = world.get(id, "turned")?;
    let turn = Turn {
        start,
        ..turn_of(world, id, around, from, to)?
    };
    world.turn_to(id, turn)
}

fn turn_of(world: &World, id: EntityId, around: Around, from: f64, to: f64) -> Result<Turn, Error> {
    let (place, axis) = line(world, id, around)?;
    let base = Pose::new(Vec3::ZERO, Pose::HOME.turn(), place);
    let base =
        base.ok_or_else(|| Error::Logic("it can't turn around a place so far away".into()))?;
    let speed: f64 = world.get(id, "speed")?;
    let per_step = speed * world.step_length().as_secs_f64();
    Ok(Turn {
        base,
        axis,
        from: (from as f32).to_radians(),
        to: (to as f32).to_radians(),
        start: 0,
        speed: (per_step as f32).to_radians(),
    })
}

/// From where the map puts it to another angle, in degrees, for
/// [`EntityType::tours`](world::EntityType::tours).
pub fn tour(
    world: &World,
    id: EntityId,
    around: Around,
    to: f64,
) -> Result<Vec<(EntityId, Motion)>, Error> {
    let motion = Motion::turning(turn_of(world, id, around, 0.0, to)?);
    Ok(motion.map(|motion| (id, motion)).into_iter().collect())
}
