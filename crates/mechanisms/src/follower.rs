// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What follows a train on its path, such as a wagon.

use crate::train::checks;
use physics_api::Faces;
use world::{EntityId, EntityType, Error, Follows, World};

pub fn follower() -> EntityType {
    EntityType::new(
        "follower",
        "Follows a train on its path, as a wagon does. All of them stop if one has no room",
    )
    .with_icon("train")
    .property(
        "leader",
        None,
        "The train, or another follower. Without one, it stays where it is",
    )
    .property(
        "distance",
        0.0,
        "How far behind its leader it is, along the path. 0 for as far as they are apart when \
         it begins to follow. Negative to go in front",
    )
    .unit("m", 0.25)
    .range(-1000.0, 1000.0)
    .property(
        "axles",
        0.0,
        "How far apart its two axles are, which both stay on the path. 0 for that of its leader",
    )
    .unit("m", 0.25)
    .range(0.0, 100.0)
    .property("faces", LIKE_LEADER, "How it turns with the path")
    .choices(&[
        (LIKE_LEADER, "Like its leader"),
        (Faces::Nowhere.name(), "Not at all"),
        (Faces::Sides.name(), "Only to the sides, and stays level"),
        (Faces::Everywhere.name(), "Also uphill and downhill"),
    ])
    .needs_shapes()
    .logic(run)
    .also_check(checks::has_a_path_to_follow)
    .also_check(checks::is_near_its_path)
    .also_check(checks::fits_its_path)
    .also_check(checks::has_room_on_its_path)
    .also_check(checks::overlaps_no_other)
}

const LIKE_LEADER: &str = "leader";

fn run(world: &mut World, id: EntityId) -> Result<(), Error> {
    if !(world.take_start(id)? | world.take_change(id)?) {
        return Ok(());
    }
    let Some(leader) = world.get(id, "leader")? else {
        return world.let_go(id);
    };
    let axles: f64 = world.get(id, "axles")?;
    let mut follows = Follows::new(leader);
    follows.distance = world.get(id, "distance")?;
    follows.axles = (axles > 0.0).then_some(axles as f32);
    follows.faces = Faces::named(world.get(id, "faces")?);
    world.follow(id, follows)
}
