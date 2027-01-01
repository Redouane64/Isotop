// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Swinging doors and levers: shapes that turn to another angle, wait there and return.

use crate::NEVER;
use crate::slide::{HELD, HELD_DOC, next_way};
use crate::turning::{Around, is_near, line, tell, telling, tour, turn, turned, turning};
use world::{EntityId, EntityType, Error, World};

pub fn swinging_door() -> EntityType {
    hinged(
        EntityType::new(
            "swinging_door",
            "Swings open on a hinge when something activates it, and closes again",
        )
        .with_icon("door"),
        (90.0, 180.0, 3.0, true),
    )
}

pub fn lever() -> EntityType {
    hinged(
        EntityType::new(
            "lever",
            "Turns between two angles when a player uses it, and activates others",
        )
        .with_icon("rotate"),
        (60.0, 180.0, -1.0, false),
    )
}

fn hinged(
    entity_type: EntityType,
    (angle, speed, wait, both_ways): (f64, f64, f64, bool),
) -> EntityType {
    let entity_type = entity_type
        .property(
            "angle",
            angle,
            "How far it turns. Seen against its axis, such as from above, to the left, and \
             negative angles to the right",
        )
        .unit("degrees", 15.0)
        .range(-360.0, 360.0)
        .property(
            "both_ways",
            both_ways,
            "It turns away from the player who starts it. If false, always the same way",
        );
    telling(turning(entity_type, Around::Edge, speed), "both")
        .property(
            "wait",
            wait,
            "Seconds until it returns. If negative, it stays until it is activated again",
        )
        .unit("s", 0.5)
        .property("touch", false, "Players start it by touching it")
        .property("use", true, "Players start it with the use key")
        .state(
            "away",
            false,
            "It is to leave where it was at first, or to stay away",
        )
        .state("touched", false, "A player touches it")
        .state(HELD, NEVER, HELD_DOC)
        .state("turns_back", false, "It turns against `angle` this time")
        .activatable()
        .logic(run)
        .tours(|world, id| tour(world, id, Around::Edge, world.get(id, "angle")?))
}

fn run(world: &mut World, id: EntityId) -> Result<(), Error> {
    let turned = turned(world, id)?;
    let angle: f64 = world.get(id, "angle")?;
    let far = |turns_back: bool| if turns_back { -angle } else { angle };
    let turns_back = world.get(id, "turns_back")?;
    tell(world, id, far(turns_back))?;
    let Some((goes_away, start)) = next_way(world, id, 0.0)? else {
        return Ok(());
    };
    let mut to = 0.0;
    if goes_away {
        let chooses = is_near(turned, 0.0) && world.get(id, "both_ways")?;
        let turns_back = match chooses {
            true => hits_user(world, id, angle)?,
            false => turns_back,
        };
        world.set(id, "turns_back", turns_back)?;
        to = far(turns_back);
    }
    turn(world, id, Around::Edge, to, start)
}

/// Whether whoever started it is on the side where it goes. Nobody is if no player did.
fn hits_user(world: &World, id: EntityId, angle: f64) -> Result<bool, Error> {
    let user = world.user(id)?.and_then(|user| world.player(user));
    let Some(user) = user.map(|player| player.state.bounds()) else {
        return Ok(false);
    };
    let (place, axis) = line(world, id, Around::Edge)?;
    let bounds = world.body(id)?.bounds;
    let middle = (bounds.min + bounds.max) / 2.0;
    let way = axis.cross(middle - place) * angle.signum() as f32;
    Ok(way.dot((user.min + user.max) / 2.0 - middle) > 0.0)
}
