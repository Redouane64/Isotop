// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, Error, PlayerId, ProjectileId, Sound, World};
use glam::Vec3;

/// Lights that move, in the whole world at once.
pub const MAX_LIGHTS: usize = 96;
/// More short flashes at once end the oldest. So they never leave too little room for
/// lights that stay.
pub const MAX_FLASHES: usize = 32;

/// A light that can be anywhere, such as in a hand or on a car. It casts no shadows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    color: [u8; 3],
    brightness: f32,
    radius: f32,
    spot: Option<Spot>,
    offset: Vec3,
}

/// Where a light shines that doesn't shine all around.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// From one edge to the other, in degrees.
    pub angle: f32,
    /// 1 long, and turned as [`Light::offset`].
    pub direction: Vec3,
}

impl Light {
    /// As bright as lights of maps can be.
    pub const MAX_BRIGHTNESS: f32 = 100.0;
    /// In metres.
    pub const MAX_RADIUS: f32 = 50.0;
    /// From what carries it, in metres.
    pub const MAX_OFFSET: f32 = 100.0;
    /// Of a spotlight, in degrees.
    pub const MAX_ANGLE: f32 = 170.0;

    /// Shines all around. The values mean the same as for a `light` of a map, and can come
    /// from a stranger, also those of the others.
    pub fn new(color: [u8; 3], brightness: f32, radius: f32) -> Result<Self, String> {
        // All of these are false for what is not a number.
        if !(brightness > 0.0 && brightness <= Self::MAX_BRIGHTNESS) {
            let max = Self::MAX_BRIGHTNESS;
            return Err(format!("the brightness is from more than 0 to {max}"));
        }
        if !(0.1..=Self::MAX_RADIUS).contains(&radius) {
            let max = Self::MAX_RADIUS;
            return Err(format!("the radius is from 0.1 to {max} metres"));
        }
        Ok(Self {
            color,
            brightness,
            radius,
            spot: None,
            offset: Vec3::ZERO,
        })
    }

    /// Shines only in one direction, of any length but 0.
    pub fn spot(mut self, angle: f32, direction: Vec3) -> Result<Self, String> {
        if !(1.0..=Self::MAX_ANGLE).contains(&angle) {
            let max = Self::MAX_ANGLE;
            return Err(format!("the angle is from 1 to {max} degrees"));
        }
        // What was saved stays exactly the same.
        let direction = match direction.is_normalized() {
            true => Some(direction),
            false => direction.try_normalize(),
        };
        let direction = direction.ok_or("the direction of the light points nowhere")?;
        self.spot = Some(Spot { angle, direction });
        Ok(self)
    }

    /// How far it is from what carries it. For a player, that is from the eyes: forward,
    /// to the left and up, as they look. For an entity, it is as in the map, and turns with
    /// its shapes. What flies and what is fixed never turn it.
    pub fn at(mut self, offset: Vec3) -> Result<Self, String> {
        if !offset.abs().cmple(Vec3::splat(Self::MAX_OFFSET)).all() {
            let max = Self::MAX_OFFSET;
            return Err(format!(
                "it can be at most {max} metres from what carries it"
            ));
        }
        self.offset = offset;
        Ok(self)
    }

    pub fn color(&self) -> [u8; 3] {
        self.color
    }

    pub fn brightness(&self) -> f32 {
        self.brightness
    }

    pub fn radius(&self) -> f32 {
        self.radius
    }

    pub fn beam(&self) -> Option<Spot> {
        self.spot
    }

    pub fn offset(&self) -> Vec3 {
        self.offset
    }
}

/// What carries a light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Carrier {
    /// Nothing: it stays at this place.
    Place(Vec3),
    Player(PlayerId),
    /// From the middle of its shapes, where the map puts them.
    Entity(EntityId),
    Flight(ProjectileId),
}

/// Whose light it is. Each has one at most.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LightOwner {
    Player(PlayerId),
    Entity(EntityId),
    Flight(ProjectileId),
}

/// A light that shines now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shining {
    pub light: Light,
    pub carrier: Carrier,
    /// The tick at which it began, and for a flash also how many seconds it takes. It
    /// fades evenly until then.
    pub since: u32,
    pub fades: Option<f32>,
}

/// All of a world.
#[derive(Default)]
pub(crate) struct Lights {
    pub steady: std::collections::BTreeMap<LightOwner, Shining>,
    /// Oldest first.
    pub flashes: std::collections::VecDeque<Shining>,
}

impl World {
    /// The longest a flash can take, in seconds.
    pub const MAX_FLASH: f32 = 10.0;

    /// Gives something a light until it is taken away or its owner or carrier is gone. It
    /// replaces the one that the owner had.
    pub fn set_light(
        &mut self,
        owner: LightOwner,
        carrier: Carrier,
        light: Light,
    ) -> Result<(), Error> {
        self.check_carrier(carrier)?;
        if !self.has_owner(owner) {
            return Err(Error::Logic("what should own the light is gone".into()));
        }
        let is_new = !self.lights.steady.contains_key(&owner);
        if is_new && self.lights.steady.len() == MAX_LIGHTS - MAX_FLASHES {
            let most = MAX_LIGHTS - MAX_FLASHES;
            let why = format!("there can be only {most} moving lights at once");
            return Err(Error::Logic(why));
        }
        let since = self.tick();
        let old = self.lights.steady.get(&owner);
        let same = old.filter(|old| (old.light, old.carrier) == (light, carrier));
        let shining = Shining {
            light,
            carrier,
            since: same.map_or(since, |old| old.since),
            fades: None,
        };
        self.lights.steady.insert(owner, shining);
        Ok(())
    }

    /// Takes the light of something away, if it has one.
    pub fn take_light(&mut self, owner: LightOwner) {
        self.lights.steady.remove(&owner);
    }

    /// The light that it has, without flashes.
    pub fn light_of(&self, owner: LightOwner) -> Option<&Shining> {
        self.lights.steady.get(&owner)
    }

    /// What its type says with [`EntityType::gives_light`](crate::EntityType::gives_light).
    pub fn light_at_rest(&self, id: EntityId) -> Result<Option<(Carrier, Light)>, Error> {
        let Some(lit) = self.type_of(id)?.lit else {
            return Ok(None);
        };
        let lit = lit(self, id)?;
        if let Some((carrier, _)) = lit {
            self.check_carrier(carrier)?;
        }
        Ok(lit)
    }

    /// Shows a light that fades away within this many seconds. It takes two steps at least, or
    /// it could be over before anyone is told.
    pub fn flash_light(
        &mut self,
        carrier: Carrier,
        light: Light,
        seconds: f32,
    ) -> Result<(), Error> {
        self.check_carrier(carrier)?;
        if !(seconds > 0.0 && seconds <= Self::MAX_FLASH) {
            let max = Self::MAX_FLASH;
            let why = format!("a flash takes from more than 0 to {max} seconds");
            return Err(Error::Logic(why));
        }
        let seconds = seconds.max(2.0 * self.step_length().as_secs_f32());
        if self.lights.flashes.len() == MAX_FLASHES {
            self.lights.flashes.pop_front();
        }
        self.lights.flashes.push_back(Shining {
            light,
            carrier,
            since: self.tick(),
            fades: Some(seconds),
        });
        Ok(())
    }

    /// All that shine now: first those that stay, and then flashes, oldest first.
    pub fn lights(&self) -> impl Iterator<Item = &Shining> {
        self.lights.steady.values().chain(&self.lights.flashes)
    }

    fn check_carrier(&self, carrier: Carrier) -> Result<(), Error> {
        let why = match carrier {
            // False for what is not a number.
            Carrier::Place(at) if !at.abs().cmple(Vec3::splat(Sound::MAX_PLACE)).all() => {
                "the place is too far from the map"
            }
            Carrier::Entity(id) => {
                self.body(id)?;
                return Ok(());
            }
            carrier if !self.is_there(carrier) => "what should carry the light is gone",
            _ => return Ok(()),
        };
        Err(Error::Logic(why.into()))
    }

    fn is_there(&self, carrier: Carrier) -> bool {
        match carrier {
            Carrier::Place(_) => true,
            Carrier::Player(id) => self.has_owner(LightOwner::Player(id)),
            Carrier::Entity(id) => self.has_owner(LightOwner::Entity(id)),
            Carrier::Flight(id) => self.has_owner(LightOwner::Flight(id)),
        }
    }

    fn has_owner(&self, owner: LightOwner) -> bool {
        match owner {
            LightOwner::Player(id) => self.player(id).is_some(),
            LightOwner::Entity(id) => self.contains(id),
            LightOwner::Flight(id) => self.flying().iter().any(|flying| flying.id() == id),
        }
    }

    /// Forgets those that are over or whose owner or carrier is gone.
    pub(crate) fn forget_lights(&mut self) {
        let mut lights = std::mem::take(&mut self.lights);
        (lights.steady)
            .retain(|owner, shining| self.has_owner(*owner) && self.is_there(shining.carrier));
        let (tick, step) = (self.tick(), self.step_length().as_secs_f32());
        lights.flashes.retain(|shining| {
            let age = tick.saturating_sub(shining.since) as f32 * step;
            shining.fades.is_some_and(|seconds| age < seconds) && self.is_there(shining.carrier)
        });
        self.lights = lights;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EntityType, EntityTypes};
    use std::time::Duration;

    fn world() -> World {
        let mut types = EntityTypes::default();
        types.register(EntityType::new("car", "")).unwrap();
        World::new(types, Duration::from_millis(100))
    }

    fn light() -> Light {
        Light::new([255, 200, 100], 2.0, 8.0).unwrap()
    }

    #[test]
    fn values_of_strangers_have_limits() {
        for bad in [f32::NAN, f32::INFINITY, -1.0, 0.0, 101.0] {
            assert!(Light::new([0; 3], bad, 1.0).is_err());
            assert!(Light::new([0; 3], 1.0, bad).is_err());
            assert!(light().at(Vec3::Y * bad).is_err() == (bad.abs() > 100.0 || bad.is_nan()));
        }
        for bad in [f32::NAN, 0.0, 171.0] {
            assert!(light().spot(bad, Vec3::X).is_err());
        }
        assert!(light().spot(40.0, Vec3::ZERO).is_err());
        let beam = light().spot(40.0, Vec3::X * 9.0).unwrap().beam().unwrap();
        assert_eq!(beam.direction, Vec3::X);
    }

    #[test]
    fn a_flash_is_over_in_time_and_too_many_end_the_oldest() {
        let mut world = world();
        let at = |x: usize| Carrier::Place(Vec3::X * x as f32);
        for x in 0..MAX_FLASHES + 2 {
            world.flash_light(at(x), light(), 0.25).unwrap();
        }
        assert_eq!(world.lights().count(), MAX_FLASHES);
        assert_eq!(world.lights().next().unwrap().carrier, at(2));
        world.step();
        world.step();
        assert_eq!(world.lights().count(), MAX_FLASHES);
        world.step();
        assert_eq!(world.lights().count(), 0);
        assert!(world.flash_light(at(0), light(), 11.0).is_err());
        assert!(world.flash_light(at(0), light(), f32::NAN).is_err());
    }

    #[test]
    fn a_light_ends_with_its_owner() {
        let mut world = world();
        let here = Carrier::Place(Vec3::ZERO);
        let car = world.create("car").unwrap();
        let owner = LightOwner::Entity(car);
        world.set_light(owner, here, light()).unwrap();
        world.step();
        world.set_light(owner, here, light()).unwrap();
        assert_eq!(world.light_of(owner).unwrap().since, 0, "nothing changed");
        // It has no shapes.
        assert!(
            world
                .set_light(owner, Carrier::Entity(car), light())
                .is_err()
        );
        world.remove(car).unwrap();
        world.step();
        assert_eq!(world.lights().count(), 0);
        assert!(world.set_light(owner, here, light()).is_err());
    }

    #[test]
    fn there_are_only_so_many() {
        let mut world = world();
        let mut set = || {
            let car = world.create("car").unwrap();
            let here = Carrier::Place(Vec3::ZERO);
            world.set_light(LightOwner::Entity(car), here, light())
        };
        for _ in 0..MAX_LIGHTS - MAX_FLASHES {
            set().unwrap();
        }
        assert!(set().is_err());
    }
}
