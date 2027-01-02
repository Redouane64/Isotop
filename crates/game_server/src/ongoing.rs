// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The sounds that go on and the areas with a sound or an echo, for each player.

use crate::lights::{Held, first_of, held};
use crate::movers::Movers;
use game_shared::protocol::{Holder, MAX_SEEN_AREAS, MAX_SEEN_ONGOING, SeenOngoing, YOU};
use glam::Vec3;
use world::{PlayerId, SoundArea, Sounding, World};

/// A sound that goes on now, and what moves it.
pub struct Ongoing<'a> {
    sounding: &'a Sounding,
    held: Held,
}

/// All that can be heard now. `players` have their numbers, which are also their places in
/// `eyes`.
pub fn now<'a>(
    world: &'a World,
    movers: &Movers,
    players: &[(PlayerId, u8)],
    eyes: &[Vec3],
) -> Vec<Ongoing<'a>> {
    let sounds = world.ongoing().filter_map(|sounding| {
        let held = held(world, movers, players, eyes, sounding.carrier)?;
        Some(Ongoing { sounding, held })
    });
    sounds.collect()
}

/// What to tell one player with this number, who sees these others: if there are too many,
/// those that can be heard nearest to the ear.
pub fn heard_by(
    sounds: &[Ongoing],
    player: u8,
    ear: Vec3,
    sees: impl Fn(u8) -> bool,
) -> Vec<SeenOngoing> {
    let heard = sounds.iter().filter_map(|Ongoing { sounding, held }| {
        let range = sounding.sound.range();
        let (holder, place) = match held.by {
            // The player knows nothing that this could move with. Whole metres, so that there
            // is something new to tell only now and then.
            Some(by) if by != player && !sees(by) => {
                let place = held.place.round();
                (place.distance(ear) < range).then_some((Holder::Place(place), place))?
            }
            _ if held.holder == Holder::Player(player) => (Holder::Player(YOU), held.place),
            _ => (held.holder, held.place),
        };
        Some((place.distance(ear) - range, holder, *sounding))
    });
    let heard = first_of(heard.collect(), MAX_SEEN_ONGOING, |a, b| {
        a.0.total_cmp(&b.0)
    });
    let seen = heard.into_iter().map(|(_, holder, sounding)| SeenOngoing {
        number: sounding.number,
        sound: sounding.sound.clone(),
        holder,
    });
    seen.collect()
}

/// The areas to tell a player with their ears here: if there are too many, the nearest, and
/// of those around the ear the smallest.
pub fn areas_near(world: &World, ear: Vec3) -> Vec<(u32, SoundArea)> {
    let areas = world.sound_areas().collect();
    let order = |area: &SoundArea| (area.distance(ear), area.size());
    let areas = first_of(areas, MAX_SEEN_AREAS, |(first, a), (second, b)| {
        let (a, b) = (order(a), order(b));
        let nearer = a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1));
        // The one that counts among equals.
        nearer.then(first.cmp(second))
    });
    let areas = areas.into_iter();
    areas.map(|(number, area)| (number, area.clone())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use world::{Carrier, EntityType, EntityTypes, OngoingSound};

    fn sounding(number: u32, range: f32) -> Sounding {
        Sounding {
            number,
            sound: OngoingSound::new("hum", range, 1.0, 0.0).unwrap(),
            carrier: Carrier::Place(Vec3::ZERO),
        }
    }

    fn at(sounding: &Sounding, x: f32, by: Option<u8>) -> Ongoing<'_> {
        let place = Vec3::X * x;
        let holder = by.map_or(Holder::Place(place), Holder::Player);
        let held = Held { holder, by, place };
        Ongoing { sounding, held }
    }

    #[test]
    fn of_too_many_sounds_the_nearest_are_told_in_their_order() {
        let most = MAX_SEEN_ONGOING as u32;
        let mut all: Vec<_> = (0..=most).map(|number| sounding(number, 1.0)).collect();
        // This one reaches farther.
        all.push(sounding(99, 50.0));
        all.reverse();
        let place = |sounding: &Sounding| match sounding.number {
            99 => 52.0,
            number => number as f32,
        };
        let sounds: Vec<_> = all.iter().map(|s| at(s, place(s), None)).collect();
        let heard = heard_by(&sounds, 0, Vec3::ZERO, |_| true);
        let heard: Vec<u32> = heard.iter().map(|seen| seen.number).collect();
        let near = (0..most - 1).rev();
        assert!(heard.into_iter().eq([99].into_iter().chain(near)));
    }

    #[test]
    fn someone_out_of_sight_is_heard_about_where_they_are() {
        let own = sounding(1, 10.0);
        let holders = |x, player, sees: bool| -> Vec<Holder> {
            let heard = heard_by(&[at(&own, x, Some(1))], player, Vec3::ZERO, |_| sees);
            heard.iter().map(|seen| seen.holder).collect()
        };
        assert_eq!(holders(4.2, 0, true), [Holder::Player(1)]);
        assert_eq!(holders(4.2, 0, false), [Holder::Place(Vec3::X * 4.0)]);
        assert_eq!(holders(10.2, 0, false), []);
        // Nobody sees themselves.
        assert_eq!(holders(4.2, 1, false), [Holder::Player(YOU)]);
    }

    #[test]
    fn of_too_many_areas_the_smallest_around_the_ear_and_the_nearest_are_told() {
        let mut types = EntityTypes::default();
        types.register(EntityType::new("room", "")).unwrap();
        let mut world = World::new(types, Duration::from_millis(10));
        let add = |world: &mut World, min: Vec3, max: Vec3| {
            let id = world.create("room").unwrap();
            let area = SoundArea::new([min, max], None, 1.0, 0.5, 1.0).unwrap();
            world.set_sound_area(id, Some(area)).unwrap();
        };
        add(&mut world, Vec3::splat(-90.0), Vec3::splat(90.0));
        // Further and further away.
        for x in 1..MAX_SEEN_AREAS {
            let min = Vec3::X * x as f32;
            add(&mut world, min, min + Vec3::ONE);
        }
        add(&mut world, Vec3::splat(-1.0), Vec3::splat(0.5));
        let told = |world: &World| -> Vec<u32> {
            let areas = areas_near(world, Vec3::ZERO);
            areas.iter().map(|(number, _)| *number).collect()
        };
        let last = MAX_SEEN_AREAS as u32 + 1;
        let expected: Vec<u32> = (1..last - 1).chain([last]).collect();
        assert_eq!(told(&world), expected);
        // As many around the ear as can be told, and one more.
        for _ in 1..MAX_SEEN_AREAS {
            add(&mut world, Vec3::splat(-2.0), Vec3::splat(2.0));
        }
        let told = told(&world);
        assert_eq!(told.len(), MAX_SEEN_AREAS);
        assert!(told.iter().all(|number| *number >= last));
    }
}
