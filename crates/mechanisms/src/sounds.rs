// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Sounds that go on or come again and again, and areas with a sound or an echo.

use crate::{NEVER, seconds_to_steps};
use world::{
    Carrier, EntityId, EntityType, Error, Meaning, OngoingSound, Owner, Sound, SoundArea, Vec3,
    World,
};

/// How far away a sound is heard unless the map says so, as for doors.
const DISTANCE: f64 = 22.0;
/// Limits of a pause between sounds, in seconds.
const PAUSE: [f64; 2] = [0.1, 3600.0];

pub fn sound_source() -> EntityType {
    let entity_type = EntityType::new(
        "sound_source",
        "A sound that goes on without a pause, in its place or moving along with something. \
         Activating it turns it on or off",
    )
    .with_icon("sound")
    .property("origin", Vec3::ZERO, "Where it is heard, without a carrier")
    .unit("m", 0.25)
    .means(Meaning::Place)
    .property(
        "carrier",
        None,
        "What takes it along, such as a lift or a wagon. It needs shapes, and the sound comes \
         from their middle",
    );
    let entity_type = distance(sound(entity_type, NAME));
    fading(volume(entity_type), 0.5)
        .property("on", true, "Whether it is heard")
        .activatable()
        .also_check(|world, id| source(world, id, world.get(id, "carrier")?).map(|_| ()))
        .logic(|world, id| {
            let on = switched(world, id)?;
            let owner = Owner::Entity(id);
            let carrier: Option<EntityId> = world.get(id, "carrier")?;
            let is_gone = carrier.is_some_and(|carrier| !world.contains(carrier));
            if !on || is_gone {
                world.take_ongoing(owner);
                return Ok(());
            }
            let (carrier, sound) = source(world, id, carrier)?;
            world.set_ongoing(owner, carrier, sound)
        })
}

/// What its properties say.
fn source(
    world: &World,
    id: EntityId,
    carrier: Option<EntityId>,
) -> Result<(Carrier, OngoingSound), Error> {
    let name: String = world.get(id, "sound")?;
    check_chosen(&name)?;
    let number = |name| number(world, id, name);
    let sound = OngoingSound::new(
        &name,
        number("distance")?,
        number("volume")?,
        number("fade")?,
    );
    let carrier = match carrier {
        Some(carrier) if world.body(carrier).is_err() => {
            let why = "its \"carrier\" has no shapes, so nothing takes the sound along";
            return Err(Error::Logic(why.into()));
        }
        Some(carrier) => Carrier::Entity(carrier),
        None => {
            let origin = world.get(id, "origin")?;
            Sound::new(&name, origin, number("distance")?).map_err(Error::Logic)?;
            Carrier::Place(origin)
        }
    };
    Ok((carrier, sound.map_err(Error::Logic)?))
}

pub fn random_sound() -> EntityType {
    let entity_type = EntityType::new(
        "random_sound",
        "Plays a sound again and again after pauses of random length, each time at a random place \
         in an area. Activating it turns it on or off",
    )
    .with_icon("sound");
    let entity_type = area(entity_type);
    let entity_type = sound(
        entity_type,
        "The file in the folder `sounds`, without its ending. Of several names with spaces \
         between them, one is chosen each time",
    );
    let pause = |entity_type: EntityType, name, seconds, description| {
        let entity_type = entity_type.property(name, seconds, description);
        entity_type.unit("s", 0.5).range(PAUSE[0], PAUSE[1])
    };
    let entity_type = pause(distance(entity_type), "least", 5.0, "The shortest pause");
    pause(entity_type, "most", 15.0, "The longest pause")
        .property("on", true, "Whether it plays")
        .state("due", NEVER, "The step at which it plays next")
        .activatable()
        .also_check(|world, id| RandomSound::read(world, id).map(|_| ()))
        .logic(|world, id| {
            if !switched(world, id)? {
                return world.set(id, "due", NEVER);
            }
            let (now, due) = (f64::from(world.tick()), world.get::<f64>(id, "due")?);
            if due != NEVER && now < due {
                return Ok(());
            }
            let random = RandomSound::read(world, id)?;
            if due != NEVER {
                random.play(world)?;
            }
            let [least, most] = random.pause;
            let pause = least + (most - least) * world.random();
            let steps = seconds_to_steps(world, pause).max(1);
            world.set(id, "due", now + f64::from(steps))
        })
}

/// What the properties of a `random_sound` say.
struct RandomSound {
    corners: [Vec3; 2],
    /// One at least.
    names: Vec<String>,
    range: f32,
    pause: [f64; 2],
}

impl RandomSound {
    fn read(world: &World, id: EntityId) -> Result<Self, Error> {
        let wrong = |why: String| Err(Error::Logic(why));
        let corners: [Vec3; 2] = [world.get(id, "min")?, world.get(id, "max")?];
        if !corners[0].cmple(corners[1]).all() {
            return wrong("no number of \"min\" can be more than that of \"max\"".into());
        }
        let pause: [f64; 2] = [world.get(id, "least")?, world.get(id, "most")?];
        let [shortest, longest] = PAUSE;
        if !(shortest <= pause[0] && pause[0] <= pause[1] && pause[1] <= longest) {
            return wrong(format!(
                "\"least\" and \"most\" are from {shortest} to {longest} seconds, and \"least\" \
                 can't be more than \"most\""
            ));
        }
        let sound: String = world.get(id, "sound")?;
        check_chosen(&sound)?;
        let names: Vec<String> = sound.split_whitespace().map(String::from).collect();
        let range = number(world, id, "distance")?;
        for name in &names {
            // All places between two corners that are right are right too.
            for corner in corners {
                Sound::new(name, corner, range).map_err(Error::Logic)?;
            }
        }
        Ok(Self {
            corners,
            names,
            range,
            pause,
        })
    }

    fn play(&self, world: &mut World) -> Result<(), Error> {
        let name = &self.names[(world.random() * self.names.len() as f64) as usize];
        let shares = Vec3::from([(); 3].map(|()| world.random() as f32));
        let place = self.corners[0] + (self.corners[1] - self.corners[0]) * shares;
        let sound = Sound::new(name, place, self.range).map_err(Error::Logic)?;
        world.play_sound(sound);
        Ok(())
    }
}

pub fn sound_area() -> EntityType {
    let entity_type = EntityType::new(
        "sound_area",
        "What players hear as long as they are in an area: a sound all around them that goes on, \
         an echo, or both. Activating it turns it off or on",
    )
    .with_icon("sound");
    let entity_type = sound(
        area(entity_type),
        "The file in the folder `sounds`, without its ending. Empty for none",
    );
    let entity_type = volume(entity_type)
        .property(
            "echo",
            0.0,
            "How much everything else that is heard in it echoes: 0 for not at all, 1 for a huge \
             hall",
        )
        .range(0.0, 1.0);
    fading(entity_type, 1.0)
        .property("on", true, "Whether it counts")
        .activatable()
        .also_check(|world, id| heard_in(world, id).map(|_| ()))
        .logic(|world, id| {
            let on = switched(world, id)?;
            let area = on.then(|| heard_in(world, id)).transpose()?;
            world.set_sound_area(id, area)
        })
}

fn heard_in(world: &World, id: EntityId) -> Result<SoundArea, Error> {
    let sound: String = world.get(id, "sound")?;
    let number = |name| number(world, id, name);
    let area = SoundArea::new(
        [world.get(id, "min")?, world.get(id, "max")?],
        Some(&*sound).filter(|name| !name.is_empty()),
        number("volume")?,
        number("echo")?,
        number("fade")?,
    );
    area.map_err(Error::Logic)
}

const NAME: &str = "The file in the folder `sounds`, without its ending";

fn sound(entity_type: EntityType, description: &str) -> EntityType {
    let entity_type = entity_type.property("sound", "", description);
    entity_type.means(Meaning::Sound)
}

fn area(entity_type: EntityType) -> EntityType {
    entity_type
        .property("min", Vec3::ZERO, "The lowest corner of the area")
        .unit("m", 0.25)
        .means(Meaning::Place)
        .property("max", Vec3::ZERO, "The highest corner of the area")
        .unit("m", 0.25)
        .means(Meaning::Place)
}

fn distance(entity_type: EntityType) -> EntityType {
    entity_type
        .property("distance", DISTANCE, "How far away it becomes silent")
        .unit("m", 1.0)
        .range(0.1, f64::from(Sound::MAX_RANGE))
}

fn volume(entity_type: EntityType) -> EntityType {
    entity_type
        .property(
            "volume",
            1.0,
            "From 0 for silent to 1 for as loud as the file",
        )
        .range(0.0, 1.0)
}

fn fading(entity_type: EntityType, seconds: f64) -> EntityType {
    entity_type
        .property(
            "fade",
            seconds,
            "How long it takes to come, to go and to change",
        )
        .unit("s", 0.5)
        .range(0.0, f64::from(OngoingSound::MAX_FADE))
}

/// Whether it is on, after an activation too.
fn switched(world: &mut World, id: EntityId) -> Result<bool, Error> {
    let mut on: bool = world.get(id, "on")?;
    if world.take_activation(id)? {
        on = !on;
        world.set(id, "on", on)?;
    }
    Ok(on)
}

fn number(world: &World, id: EntityId, name: &str) -> Result<f32, Error> {
    Ok(world.get::<f64>(id, name)? as f32)
}

fn check_chosen(sound: &str) -> Result<(), Error> {
    match sound.trim().is_empty() {
        true => Err(Error::Logic(
            "\"sound\" has to name a file in the folder `sounds`, without its ending".into(),
        )),
        false => Ok(()),
    }
}
