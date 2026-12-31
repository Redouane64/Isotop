// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What players hear behind everything else.

use world::{EntityType, Error, Meaning, Track};

pub fn music() -> EntityType {
    EntityType::new(
        "music",
        "Plays a file again and again for everyone. Activating it turns it on or off",
    )
    .with_icon("music")
    .property(
        "track",
        "theme",
        "The file in the folder `music`, without its ending",
    )
    .means(Meaning::Music)
    .property("on", true, "Whether it plays")
    .state("playing", "", "The track that it plays")
    .activatable()
    .logic(|world, id| {
        let mut on: bool = world.get(id, "on")?;
        if world.take_activation(id)? {
            on = !on;
            world.set(id, "on", on)?;
        }
        let wanted = match on {
            true => world.get::<String>(id, "track")?,
            false => String::new(),
        };
        let playing: String = world.get(id, "playing")?;
        if wanted == playing {
            return Ok(());
        }
        world.set(id, "playing", wanted.clone())?;
        let track = match wanted.is_empty() {
            true => None,
            false => Some(Track::new(&wanted).map_err(Error::Logic)?),
        };
        world.set_music(id, track)
    })
}
