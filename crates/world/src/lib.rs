// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The world: every door, enemy, item and player, and the rules for running them.
//!
//! Modules describe their entity types in an [`EntityTypes`] list. A program
//! builds a [`World`] from that list, fills it from a map and calls
//! [`World::step`] at a fixed rate.
//!
//! All state is plain data ([`Value`]), never hidden inside the logic, so it can
//! be saved with [`World::save`], sent over the network and shown to scripts and
//! editors. Entities with shapes in the map also have a [`Body`].
//!
//! Entities start each other by name: see [`World::activate_linked`]. Players use
//! them with a key: see [`World::take_press`] and [`World::take_release`]. Logic
//! can look around with [`World::trace`] and make itself heard with
//! [`World::play_sound`], or show players an [`Effect`] with [`World::show`].
//! [`World::write`] leaves a text on their screens, such as a score. [`World::hold`]
//! puts something into their hand, and [`World::put_player`] puts them somewhere else. With
//! [`World::control`], they control an entity instead of themselves, and with [`World::fall`], they go limp. [`World::launch`] lets something fly, such as a
//! ball, and [`World::take_flight_hit`] tells what it hit. [`World::strike`] gives an
//! entity a blow, and [`World::reach_entities`] finds what is near a place. Entities of
//! any type can [`World::tell`] each other something. [`World::ask`] is for what goes
//! beyond the world, such as saving the game.
//!
//! ```
//! use std::time::Duration;
//! use world::{EntityType, EntityTypes, Vec3, World};
//!
//! let mut types = EntityTypes::default();
//! types.register(
//!     EntityType::new("lift", "A platform that rises")
//!         .property("origin", Vec3::ZERO, "Position in metres")
//!         .property("speed", 2.0, "Metres per second")
//!         .logic(|world, id| {
//!             let origin: Vec3 = world.get(id, "origin")?;
//!             let speed: f64 = world.get(id, "speed")?;
//!             let rise = speed * world.step_length().as_secs_f64();
//!             world.set(id, "origin", origin + Vec3::Z * rise as f32)
//!         }),
//! )?;
//!
//! let mut world = World::new(types, Duration::from_millis(10));
//! let lift = world.create("lift")?;
//! world.step();
//! assert_eq!(world.get::<Vec3>(lift, "origin")?, Vec3::new(0.0, 0.0, 0.02));
//! # Ok::<(), world::Error>(())
//! ```

mod allows;
mod asks;
mod body;
mod burst;
mod carrying;
mod control;
mod effect;
mod error;
mod falling;
mod following;
mod happened;
mod held;
mod keeping;
mod light;
mod links;
mod map;
mod mark;
mod messages;
mod music;
mod noticing;
mod ongoing;
mod players;
mod projectile;
mod reach;
mod screen;
mod shine;
mod sound;
mod strength;
mod strike;
mod talk;
mod trace;
mod turning;
mod types;
mod using;
mod value;
mod world;

pub use allows::{Allows, Choice, Meaning};
pub use asks::Ask;
pub use body::{Body, Free};
pub use burst::{Burst, MAX_BURSTS};
pub use control::{Control, LookLimits, View, standing};
pub use effect::{Effect, EffectKind};
pub use error::Error;
pub use falling::{Fall, MAX_LEFT, MAX_LEFT_SECONDS};
pub use following::Follows;
pub use glam::Vec3;
pub use happened::Happened;
pub use held::Item;
pub use keeping::{MAX_KEPT, MAX_KEPT_TEXT};
pub use light::{Carrier, Light, MAX_FLASHES, MAX_LIGHTS, Owner, Shining, Spot};
pub use links::MAX_LINKED;
pub use map::{MAX_WARNINGS, MapEntity, MapWarning, MapWarnings, parse_vector};
pub use mark::{MAX_MARKS_PER_STEP, Mark};
pub use messages::{Detail, Message};
pub use music::Track;
pub use ongoing::{MAX_ONGOING, MAX_SOUND_AREAS, OngoingSound, SoundArea, Sounding};
pub use players::{Actions, Arrival, Player, PlayerId};
pub use projectile::{Ended, FlightHit, Flying, MAX_PROJECTILES, Path, Projectile, ProjectileId};
pub use reach::Reached;
pub use screen::{ScreenPlace, ScreenText};
pub use shine::Shine;
pub use sound::{MAX_SOUNDS, Sound, is_name};
pub use strength::Strength;
pub use strike::Blow;
pub use talk::{
    Channel, Columns, HeardText, Listed, ListedPlayer, PlayerName, Said, Sent, TalkText,
    is_column_value,
};
pub use trace::{SharedPhysics, Sight, Sighted, Trace};
pub use types::{EntityType, EntityTypes, GivenLight, Property, Role, Tour};
pub use value::{EntityId, Value};
pub use world::{MAX_ENTITIES, MAX_PUSH, SharedValue, World};
