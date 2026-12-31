// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What players hear behind everything else.

use world::{EntityType, Error, Track};

pub fn music() -> EntityType {
    EntityType::new(
        "music",
        "Plays a file again and again for everyone. Activating it turns it on or off",
    )
    .property(
        "track",
        "theme",
        "The file in the folder `music`, without its ending",
    )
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
        if !wanted.is_empty() {
            world.set_music(Some(Track::new(&wanted).map_err(Error::Logic)?));
        } else if world.music().is_some_and(|track| track.name() == playing) {
            // Another one may have begun meanwhile.
            world.set_music(None);
        }
        Ok(())
    })
}
