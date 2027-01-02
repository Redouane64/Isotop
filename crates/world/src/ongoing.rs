// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Sounds that go on until something stops them, and areas with a sound or an echo of
//! their own.

use crate::sound::is_name;
use crate::{Carrier, EntityId, Error, Owner, Sound, World};
use glam::Vec3;
use std::collections::BTreeMap;

/// Sounds that go on, in the whole world at once.
pub const MAX_ONGOING: usize = 128;
/// Areas with a sound or an echo.
pub const MAX_SOUND_AREAS: usize = 128;

/// A sound that is repeated without a pause.
#[derive(Clone, Debug, PartialEq)]
pub struct OngoingSound {
    name: String,
    range: f32,
    volume: f32,
    fade: f32,
}

impl OngoingSound {
    /// Seconds.
    pub const MAX_FADE: f32 = 60.0;

    /// `name` and `range` are as for a [`Sound`], and `volume` goes from 0 to 1. `fade` is how
    /// many seconds it takes to begin, to end and to get to another volume. The values can
    /// come from a stranger.
    pub fn new(name: &str, range: f32, volume: f32, fade: f32) -> Result<Self, String> {
        let Sound { name, range, .. } = Sound::new(name, Vec3::ZERO, range)?;
        check_share("volume", volume)?;
        check_fade(fade)?;
        Ok(Self {
            name,
            range,
            volume,
            fade,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// How far away it becomes silent, in metres.
    pub fn range(&self) -> f32 {
        self.range
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    pub fn fade(&self) -> f32 {
        self.fade
    }
}

/// What players hear as long as their ears are in a box. Where several overlap, only the
/// smallest counts, so that a room can be in a larger area.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundArea {
    min: Vec3,
    max: Vec3,
    sound: Option<String>,
    volume: f32,
    echo: f32,
    fade: f32,
}

impl SoundArea {
    /// Between two opposite corners. `sound` is as for a [`Sound`], and has no place. `volume`
    /// goes from 0 to 1, and so does `echo`, from none to that of a huge hall. `fade` is how
    /// many seconds both take to come and go. The values can come from a stranger.
    pub fn new(
        corners: [Vec3; 2],
        sound: Option<&str>,
        volume: f32,
        echo: f32,
        fade: f32,
    ) -> Result<Self, String> {
        let [min, max] = corners;
        let most = Vec3::splat(Sound::MAX_PLACE);
        // False for what is not a number.
        if !(min.abs().cmple(most).all() && max.abs().cmple(most).all()) {
            return Err("the area is too far from the map".into());
        }
        if !min.cmplt(max).all() {
            return Err("each number of `min` must be less than that of `max`".into());
        }
        if sound.is_some_and(|name| !is_name(name, Sound::MAX_NAME)) {
            return Err(Sound::name_error());
        }
        check_share("volume", volume)?;
        check_share("echo", echo)?;
        check_fade(fade)?;
        Ok(Self {
            min,
            max,
            sound: sound.map(String::from),
            volume,
            echo,
            fade,
        })
    }

    /// The lowest and the highest one.
    pub fn corners(&self) -> [Vec3; 2] {
        [self.min, self.max]
    }

    pub fn sound(&self) -> Option<&str> {
        self.sound.as_deref()
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    pub fn echo(&self) -> f32 {
        self.echo
    }

    pub fn fade(&self) -> f32 {
        self.fade
    }

    /// In metres, and 0 inside.
    pub fn distance(&self, place: Vec3) -> f32 {
        place.distance(place.clamp(self.min, self.max))
    }

    /// In cubic metres.
    pub fn size(&self) -> f32 {
        (self.max - self.min).element_product()
    }
}

/// False for what is not a number.
fn check_share(what: &str, share: f32) -> Result<(), String> {
    match (0.0..=1.0).contains(&share) {
        true => Ok(()),
        false => Err(format!("the {what} is from 0 to 1")),
    }
}

fn check_fade(seconds: f32) -> Result<(), String> {
    let max = OngoingSound::MAX_FADE;
    match (0.0..=max).contains(&seconds) {
        true => Ok(()),
        false => Err(format!("it can take from 0 to {max} seconds to fade")),
    }
}

/// A sound that goes on now.
#[derive(Clone, Debug, PartialEq)]
pub struct Sounding {
    /// Stays the same as long as its owner has a sound, whatever changes about it. No other
    /// one in this world gets it for a very long time.
    pub number: u32,
    pub sound: OngoingSound,
    pub carrier: Carrier,
}

/// All of a world.
#[derive(Default)]
pub(crate) struct Ongoing {
    pub sounds: BTreeMap<Owner, Sounding>,
    /// With numbers as in [`Sounding`], which they share.
    pub areas: BTreeMap<EntityId, (u32, SoundArea)>,
    pub last: u32,
}

impl Ongoing {
    pub fn next(&mut self) -> u32 {
        // Scripts can use up all of them in hours, and that must not stop the game.
        self.last = self.last.wrapping_add(1);
        self.last
    }
}

impl World {
    /// Lets something sound until [`take_ongoing`](Self::take_ongoing), or until its owner or
    /// carrier is gone. Each owner has one at most, which this replaces.
    pub fn set_ongoing(
        &mut self,
        owner: Owner,
        carrier: Carrier,
        sound: OngoingSound,
    ) -> Result<(), Error> {
        self.check_carrier(carrier)?;
        if !self.has_owner(owner) {
            return Err(Error::Logic("what should own the sound is gone".into()));
        }
        if let Some(old) = self.ongoing.sounds.get_mut(&owner) {
            (old.sound, old.carrier) = (sound, carrier);
            return Ok(());
        }
        if self.ongoing.sounds.len() == MAX_ONGOING {
            let why = format!("only {MAX_ONGOING} sounds can go on at once");
            return Err(Error::Logic(why));
        }
        let number = self.ongoing.next();
        let sounding = Sounding {
            number,
            sound,
            carrier,
        };
        self.ongoing.sounds.insert(owner, sounding);
        Ok(())
    }

    /// Ends the sound of something, if it has one.
    pub fn take_ongoing(&mut self, owner: Owner) {
        self.ongoing.sounds.remove(&owner);
    }

    pub fn ongoing_of(&self, owner: Owner) -> Option<&Sounding> {
        self.ongoing.sounds.get(&owner)
    }

    /// All sounds that go on now.
    pub fn ongoing(&self) -> impl Iterator<Item = &Sounding> {
        self.ongoing.sounds.values()
    }

    /// Gives an entity an area with a sound or an echo, instead of the one that it had.
    /// Removing the entity ends it too.
    pub fn set_sound_area(&mut self, id: EntityId, area: Option<SoundArea>) -> Result<(), Error> {
        self.entity(id)?;
        let Some(area) = area else {
            self.ongoing.areas.remove(&id);
            return Ok(());
        };
        if let Some((_, old)) = self.ongoing.areas.get_mut(&id) {
            *old = area;
            return Ok(());
        }
        if self.ongoing.areas.len() == MAX_SOUND_AREAS {
            let why = format!("there can be only {MAX_SOUND_AREAS} areas with a sound or an echo");
            return Err(Error::Logic(why));
        }
        let number = self.ongoing.next();
        self.ongoing.areas.insert(id, (number, area));
        Ok(())
    }

    pub fn sound_area(&self, id: EntityId) -> Option<&SoundArea> {
        self.ongoing.areas.get(&id).map(|(_, area)| area)
    }

    /// All areas with a sound or an echo, each with a number as in [`Sounding`].
    pub fn sound_areas(&self) -> impl Iterator<Item = (u32, &SoundArea)> {
        let areas = self.ongoing.areas.values();
        areas.map(|(number, area)| (*number, area))
    }

    /// Ends those whose owner or carrier is gone.
    pub(crate) fn forget_ongoing(&mut self) {
        let mut ongoing = std::mem::take(&mut self.ongoing);
        (ongoing.sounds)
            .retain(|owner, sounding| self.has_owner(*owner) && self.is_there(sounding.carrier));
        self.ongoing = ongoing;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EntityType, EntityTypes};
    use std::time::Duration;

    fn world() -> World {
        let mut types = EntityTypes::default();
        types.register(EntityType::new("fan", "")).unwrap();
        World::new(types, Duration::from_millis(10))
    }

    fn hum(volume: f32) -> OngoingSound {
        OngoingSound::new("hum", 20.0, volume, 0.5).unwrap()
    }

    #[test]
    fn a_sound_keeps_its_number_until_it_ends() {
        let mut world = world();
        let owner = Owner::Entity(world.create("fan").unwrap());
        let here = Carrier::Place(Vec3::ZERO);
        world.set_ongoing(owner, here, hum(1.0)).unwrap();
        world.step();
        world.set_ongoing(owner, here, hum(0.5)).unwrap();
        let numbers = |world: &World| world.ongoing().map(|s| s.number).collect::<Vec<_>>();
        assert_eq!(numbers(&world), [1]);
        assert_eq!(world.ongoing_of(owner).unwrap().sound.volume(), 0.5);
        world.take_ongoing(owner);
        world.set_ongoing(owner, here, hum(1.0)).unwrap();
        assert_eq!(numbers(&world), [2]);
    }

    #[test]
    fn what_is_removed_is_silent() {
        let mut world = world();
        let fan = world.create("fan").unwrap();
        let area = SoundArea::new([Vec3::ZERO, Vec3::ONE], None, 1.0, 0.5, 1.0).unwrap();
        world.set_sound_area(fan, Some(area)).unwrap();
        let here = Carrier::Place(Vec3::ZERO);
        world
            .set_ongoing(Owner::Entity(fan), here, hum(1.0))
            .unwrap();
        world.remove(fan).unwrap();
        world.step();
        assert_eq!(
            (world.ongoing().count(), world.sound_areas().count()),
            (0, 0)
        );
        assert!(
            world
                .set_ongoing(Owner::Entity(fan), here, hum(1.0))
                .is_err()
        );
    }

    #[test]
    fn there_are_never_too_many() {
        let mut world = world();
        let here = Carrier::Place(Vec3::ZERO);
        let mut add = || {
            let owner = Owner::Entity(world.create("fan").unwrap());
            world.set_ongoing(owner, here, hum(1.0))
        };
        assert!((0..MAX_ONGOING).all(|_| add().is_ok()));
        assert!(add().is_err());
    }

    #[test]
    fn wrong_values_are_refused() {
        let sound = OngoingSound::new;
        assert!(sound("../hum", 20.0, 1.0, 0.0).is_err());
        assert!(sound("hum", 0.0, 1.0, 0.0).is_err());
        for wrong in [-0.1, 1.1, f32::NAN] {
            assert!(sound("hum", 20.0, wrong, 0.0).is_err());
            let area = |volume, echo| {
                SoundArea::new([Vec3::ZERO, Vec3::ONE], Some("rain"), volume, echo, 0.0)
            };
            assert!(area(wrong, 0.0).is_err() && area(0.0, wrong).is_err());
        }
        assert!(sound("hum", 20.0, 1.0, 61.0).is_err());
        let area = |max, sound| SoundArea::new([Vec3::ZERO, max], sound, 1.0, 0.0, 0.0);
        assert!(area(Vec3::ONE, Some("rain")).is_ok());
        assert!(area(Vec3::ONE, Some("../rain")).is_err());
        assert!(area(Vec3::new(1.0, 0.0, 1.0), None).is_err());
        assert!(area(Vec3::splat(f32::NAN), None).is_err());
        assert!(area(Vec3::splat(1e30), None).is_err());
    }

    #[test]
    fn the_distance_to_an_area_is_0_inside() {
        let corners = [Vec3::ZERO, Vec3::new(4.0, 2.0, 2.0)];
        let area = SoundArea::new(corners, None, 1.0, 0.0, 0.0).unwrap();
        assert_eq!(area.distance(Vec3::ONE), 0.0);
        assert_eq!(area.distance(Vec3::new(7.0, 6.0, 1.0)), 5.0);
        assert_eq!(area.size(), 16.0);
    }
}
