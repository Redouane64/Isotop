// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::movers::Movers;
use game_shared::TICKS_PER_SECOND;
use game_shared::protocol::{Holder, MAX_SEEN_LIGHTS, SeenLight, YOU};
use glam::Vec3;
use std::cmp::Ordering;
use std::collections::VecDeque;
use world::{Carrier, MAX_FLASHES, PlayerId, Shining, World};

/// Ticks for which players are still told of a flash that is over. They see it a moment
/// later, and end it themselves.
const AFTERWARDS: u32 = TICKS_PER_SECOND / 2;

/// The lights of the world that move, for everyone.
#[derive(Default)]
pub struct Lights {
    /// Oldest first, longer than the world has them.
    flashes: VecDeque<Shining>,
    /// Flashes are new that began at this tick of the world or later.
    new_from: u32,
}

/// A light as players get it, unless it is their own.
pub struct Shown {
    light: SeenLight,
    /// Only whoever sees this player sees the light.
    by: Option<u8>,
    /// Where it is now, or what carries it.
    place: Vec3,
}

impl Lights {
    /// Call it once after every step of the world.
    pub fn step(&mut self, world: &World) {
        let (now, step) = (world.tick(), world.step_length().as_secs_f32());
        self.flashes.retain(|flash| {
            let length = (flash.fades.unwrap_or(0.0) / step).ceil() as u32;
            now.saturating_sub(flash.since) < length + AFTERWARDS
        });
        let flashes = world.lights().filter(|light| light.fades.is_some());
        let new = flashes.filter(|flash| flash.since >= self.new_from);
        self.flashes.extend(new);
        let too_many = self.flashes.len().saturating_sub(MAX_FLASHES);
        self.flashes.drain(..too_many);
        self.new_from = now;
    }

    /// All that can be seen now. `players` have their numbers, which are also their places
    /// in `eyes`.
    pub fn now(
        &self,
        world: &World,
        movers: &Movers,
        players: &[(PlayerId, u8)],
        eyes: &[Vec3],
    ) -> Vec<Shown> {
        let steady = world.lights().filter(|light| light.fades.is_none());
        let shown = steady.chain(&self.flashes).filter_map(|shining| {
            let Held { holder, by, place } = held(world, movers, players, eyes, shining.carrier)?;
            let light = SeenLight {
                light: shining.light,
                holder,
                since: shining.since,
                fades: shining.fades,
            };
            Some(Shown { light, by, place })
        });
        shown.collect()
    }
}

/// What moves a light or a sound, as everyone could be told.
pub struct Held {
    pub holder: Holder,
    /// The player who carries it.
    pub by: Option<u8>,
    /// Where it is now.
    pub place: Vec3,
}

/// `None` for what is hidden or gone. `players` and `eyes` are as for [`Lights::now`].
pub fn held(
    world: &World,
    movers: &Movers,
    players: &[(PlayerId, u8)],
    eyes: &[Vec3],
    carrier: Carrier,
) -> Option<Held> {
    let number = |player| players.iter().find(|(id, _)| *id == player).map(|p| p.1);
    let (holder, by, place) = match carrier {
        Carrier::Place(at) => (Holder::Place(at), None, at),
        Carrier::Player(id) => {
            let id = number(id)?;
            (Holder::Player(id), Some(id), eyes[usize::from(id)])
        }
        Carrier::Entity(id) => {
            let body = world.body(id).ok()?;
            // Only the map makes shapes, so each body is a mover. What is hidden or
            // broken is gone.
            let pose = movers.pose(body.mover).filter(|pose| !pose.is_gone())?;
            let middle = (body.bounds.min + body.bounds.max) / 2.0;
            let by = body.carried_by.and_then(number);
            let holder = Holder::Mover(body.mover as u16, middle);
            (holder, by, pose.apply(middle))
        }
        Carrier::Flight(id) => {
            let flying = world.flying().iter().find(|flying| flying.id() == id)?;
            let at = flying.path().at(f64::from(world.tick()));
            (Holder::Flight(id), None, at)
        }
    };
    Some(Held { holder, by, place })
}

/// Of too many things the first ones in this order. They stay in their own order, so that
/// the list only changes when another thing is in it.
pub fn first_of<T>(things: Vec<T>, most: usize, order: impl Fn(&T, &T) -> Ordering) -> Vec<T> {
    let mut things: Vec<_> = things.into_iter().enumerate().collect();
    if things.len() > most {
        things.sort_by(|(_, a), (_, b)| order(a, b));
        things.truncate(most);
        things.sort_by_key(|(place, _)| *place);
    }
    things.into_iter().map(|(_, thing)| thing).collect()
}

/// What to tell one player with this number, who sees these others: if there are too many,
/// those that reach nearest to the eye.
pub fn seen_by(
    lights: &[Shown],
    player: u8,
    eye: Vec3,
    sees: impl Fn(u8) -> bool,
) -> Vec<SeenLight> {
    let is_seen = |shown: &&Shown| shown.by.is_none_or(|by| by == player || sees(by));
    let distance = |shown: &Shown| shown.place.distance(eye) - shown.light.light.radius();
    let seen = lights.iter().filter(is_seen).collect();
    let seen = first_of(seen, MAX_SEEN_LIGHTS, |a, b| {
        distance(a).total_cmp(&distance(b))
    });
    let own = |light: SeenLight| match light.holder {
        Holder::Player(id) if id == player => SeenLight {
            holder: Holder::Player(YOU),
            ..light
        },
        _ => light,
    };
    seen.into_iter().map(|shown| own(shown.light)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use world::{EntityType, EntityTypes, Light};

    fn shown(x: f32, radius: f32, holder: Holder, by: Option<u8>) -> Shown {
        Shown {
            light: SeenLight {
                light: Light::new([9; 3], 1.0, radius).unwrap(),
                holder,
                since: 0,
                fades: None,
            },
            by,
            place: Vec3::X * x,
        }
    }

    #[test]
    fn of_too_many_the_nearest_are_told_in_their_order() {
        let at = |x: f32| Holder::Place(Vec3::X * x);
        let far = |x: f32| shown(x, 1.0, at(x), None);
        let mut lights: Vec<_> = (0..MAX_SEEN_LIGHTS + 1).map(|x| far(x as f32)).collect();
        // This one reaches farther.
        lights.push(shown(100.0, 50.0, at(100.0), None));
        lights.push(shown(52.0, 50.0, at(52.0), None));
        lights.reverse();
        let seen = seen_by(&lights, 0, Vec3::ZERO, |_| true);
        let seen: Vec<_> = seen.iter().map(|light| light.holder).collect();
        let near = (0..MAX_SEEN_LIGHTS - 1).rev().map(|x| at(x as f32));
        assert!(seen.into_iter().eq([at(52.0)].into_iter().chain(near)));
    }

    #[test]
    fn nobody_is_told_of_a_light_of_someone_out_of_sight() {
        let player = Holder::Player(1);
        let mover = Holder::Mover(0, Vec3::ZERO);
        let lights = [
            shown(0.0, 1.0, player, Some(1)),
            shown(0.0, 1.0, mover, Some(1)),
        ];
        let holders = |player, sees: bool| -> Vec<Holder> {
            let seen = seen_by(&lights, player, Vec3::ZERO, |_| sees);
            seen.iter().map(|light| light.holder).collect()
        };
        assert_eq!(holders(0, false), []);
        assert_eq!(holders(0, true), [player, mover]);
        // Nobody sees themselves.
        assert_eq!(holders(1, false), [Holder::Player(YOU), mover]);
    }

    #[test]
    fn a_short_flash_is_told_for_long_enough_but_once() {
        let mut world = World::new(EntityTypes::default(), Duration::from_nanos(16_666_667));
        let light = Light::new([9; 3], 1.0, 1.0).unwrap();
        let mut lights = Lights::default();
        let mut counts = Vec::new();
        for tick in 0..50 {
            if tick == 3 {
                for _ in 0..2 {
                    let here = Carrier::Place(Vec3::ZERO);
                    world.flash_light(here, light, 0.03).unwrap();
                }
            }
            world.step();
            lights.step(&world);
            counts.push(lights.flashes.len());
        }
        // Two ticks long.
        let told = 2 + AFTERWARDS as usize - 1;
        let expected = [vec![0; 3], vec![2; told], vec![0; 47 - told]].concat();
        assert_eq!(counts, expected);
    }

    #[test]
    fn players_are_told_even_of_the_shortest_flash() {
        let mut types = EntityTypes::default();
        let flasher = EntityType::new("flasher", "").logic(|world, _| {
            let light = Light::new([9; 3], 1.0, 1.0).unwrap();
            match world.tick() {
                0 => world.flash_light(Carrier::Place(Vec3::ZERO), light, 0.001),
                _ => Ok(()),
            }
        });
        types.register(flasher).unwrap();
        let mut world = World::new(types, Duration::from_nanos(16_666_667));
        world.create("flasher").unwrap();
        world.step();
        let mut lights = Lights::default();
        lights.step(&world);
        assert_eq!(lights.flashes.len(), 1);
    }
}
