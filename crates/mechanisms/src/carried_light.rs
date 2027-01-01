// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lights that move along with something, such as a train.

use world::{Carrier, EntityId, EntityType, Error, Light, LightOwner, Meaning, Vec3, World};

pub fn carried_light() -> EntityType {
    EntityType::new(
        "moving_light",
        "A light that moves along with something, and casts no shadows. Activating it turns it \
         on or off",
    )
    .with_icon("light")
    .property("origin", Vec3::ZERO, "Where the map puts it")
    .unit("m", 0.25)
    .means(Meaning::Place)
    .property(
        "carrier",
        None,
        "What takes it along, such as a door or a wagon. It needs shapes. Without one, the \
         light stays where it is",
    )
    .property("color", Vec3::splat(255.0), "Red, green and blue")
    .means(Meaning::Color)
    .property(
        "brightness",
        1.0,
        "1 shows a texture as it is, right next to the light",
    )
    .range(0.0, f64::from(Light::MAX_BRIGHTNESS))
    .property("radius", 8.0, "Where its light ends")
    .unit("m", 0.5)
    .range(0.1, f64::from(Light::MAX_RADIUS))
    .property(
        "cone",
        0.0,
        "Angle of a spotlight, from edge to edge. 0 to shine all around",
    )
    .unit("degrees", 5.0)
    .range(0.0, f64::from(Light::MAX_ANGLE))
    .property(
        "toward",
        Vec3::ZERO,
        "The place that a spotlight points to, where the map puts both. It turns with the carrier",
    )
    .unit("m", 0.25)
    .means(Meaning::Place)
    .property("on", true, "Whether it shines")
    .activatable()
    .also_check(|world, id| light(world, id, world.get(id, "carrier")?).map(|_| ()))
    .gives_light(shining)
    .logic(run)
}

fn run(world: &mut World, id: EntityId) -> Result<(), Error> {
    let mut on: bool = world.get(id, "on")?;
    if world.take_activation(id)? {
        on = !on;
        world.set(id, "on", on)?;
    }
    let owner = LightOwner::Entity(id);
    let Some((carrier, light)) = shining(world, id)? else {
        world.take_light(owner);
        return Ok(());
    };
    let old = world.light_of(owner);
    match old.is_some_and(|old| (old.carrier, old.light) == (carrier, light)) {
        true => Ok(()),
        false => world.set_light(owner, carrier, light),
    }
}

/// The light that it gives now. None if it is off or dark, or if its carrier is gone.
fn shining(world: &World, id: EntityId) -> Result<Option<(Carrier, Light)>, Error> {
    let carrier: Option<EntityId> = world.get(id, "carrier")?;
    let is_gone = carrier.is_some_and(|carrier| !world.contains(carrier));
    let is_dark = world.get::<f64>(id, "brightness")? as f32 == 0.0;
    if !world.get::<bool>(id, "on")? || is_gone || is_dark {
        return Ok(None);
    }
    light(world, id, carrier).map(Some)
}

/// What its properties say. Without any brightness it is as if it had some, so that the rest
/// can be checked.
fn light(
    world: &World,
    id: EntityId,
    carrier: Option<EntityId>,
) -> Result<(Carrier, Light), Error> {
    let wrong = |why: &str| Error::Logic(why.into());
    let number = |name| world.get::<f64>(id, name).map(|number| number as f32);
    let color = world.get::<Vec3>(id, "color")?.to_array();
    if !color.iter().all(|part| (0.0..=255.0).contains(part)) {
        return Err(wrong("\"color\" has red, green and blue from 0 to 255"));
    }
    let color = color.map(|part| part.round() as u8);
    let brightness = match number("brightness")? {
        0.0 => 1.0,
        brightness => brightness,
    };
    let light = Light::new(color, brightness, number("radius")?);
    let mut light = light.map_err(Error::Logic)?;
    let origin: Vec3 = world.get(id, "origin")?;
    let cone = number("cone")?;
    if cone != 0.0 {
        let way = world.get::<Vec3>(id, "toward")? - origin;
        if way == Vec3::ZERO {
            return Err(wrong(
                "\"toward\" is where the light is, so it points nowhere: move one of them",
            ));
        }
        light = light.spot(cone, way).map_err(Error::Logic)?;
    }
    let Some(carrier) = carrier else {
        return Ok((Carrier::Place(origin), light));
    };
    let body = world.body(carrier);
    let bounds = body
        .map_err(|_| wrong("its \"carrier\" has no shapes, so nothing takes the light along"))?
        .bounds;
    let light = light.at(origin - (bounds.min + bounds.max) / 2.0);
    Ok((Carrier::Entity(carrier), light.map_err(Error::Logic)?))
}
