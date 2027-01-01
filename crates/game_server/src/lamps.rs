// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::told::Told;
use game_shared::protocol::{MAX_LAMPS, ToClient};
use map_api::Map;
use physics_api::Physics;
use world::{EntityId, Shine, Strength, World};

/// The entities that can change lights, by their positions in `Map::switched`, or those that
/// can change forces and currents, by their positions in `Map::flows`. `None` for one that was
/// never created, because this program doesn't know its type: what it would change stays as the
/// map says.
pub struct Switches(pub Vec<Option<EntityId>>);

impl Switches {
    /// `world` has just been filled from this map, so its entities have the same order.
    /// `switches` are indices into `Map::entities`.
    pub fn new(world: &World, map: &Map, switches: Vec<usize>) -> Self {
        let mut ids = world.ids();
        let entities = map.entities.iter();
        let ids: Vec<_> = entities
            .map(|entity| {
                world
                    .types()
                    .get(&entity.type_name)
                    .and_then(|_| ids.next())
            })
            .collect();
        let id = |entity: usize| ids.get(entity).copied().flatten();
        Self(switches.into_iter().map(id).collect())
    }

    /// How each of them shines now.
    pub fn shines(&self, world: &World) -> Vec<Shine> {
        let shine = |id: &Option<EntityId>| id.map_or_else(Shine::default, |id| world.shine(id));
        self.0.iter().map(shine).collect()
    }

    /// How strong what each of them switches is.
    pub fn strengths(&self, world: &World) -> Vec<Strength> {
        let strength =
            |id: &Option<EntityId>| id.map_or_else(Strength::default, |id| world.strength(id));
        self.0.iter().map(strength).collect()
    }

    /// Makes forces and currents as strong as they are at this tick of the world.
    pub fn apply(&self, world: &World, physics: &mut dyn Physics) {
        let strengths = self.strengths(world).into_iter();
        let strengths: Vec<f32> = strengths.map(|s| s.at(world.tick())).collect();
        physics.set_strengths(&strengths);
    }
}

/// What one player was told about the lamps, in parts that each fit in a packet.
pub struct ToldLamps(Vec<Told<Vec<Shine>>>);

impl ToldLamps {
    pub fn new(lamps: &Switches) -> Self {
        let parts = lamps.0.chunks(MAX_LAMPS);
        let untold = |part: &[_]| Told::knowing(vec![Shine::default(); part.len()]);
        Self(parts.map(untold).collect())
    }

    /// The packets to send with the snapshot of this tick, as in [`Told::news`].
    pub fn news(&mut self, session: u64, tick: u32, shines: &[Shine]) -> Vec<ToClient> {
        let parts = self.0.iter_mut().zip(shines.chunks(MAX_LAMPS)).enumerate();
        let news = parts.filter_map(|(part, (told, now))| {
            Some(ToClient::Lamps {
                session,
                tick,
                first: (part * MAX_LAMPS) as u8,
                shines: told.news(tick, now.to_vec())?,
            })
        });
        news.collect()
    }

    pub fn sent(&mut self, first: u8) {
        self.0[usize::from(first) / MAX_LAMPS].sent();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_parts_with_a_lamp_that_has_changed_are_told() {
        let mut shines = vec![Shine::default(); MAX_LAMPS + 2];
        let mut told = ToldLamps::new(&Switches(vec![None; shines.len()]));
        let ticks = || (2..=60).step_by(2);
        assert!(ticks().all(|tick| told.news(1, tick, &shines).is_empty()));
        for shine in [Shine::dark(), Shine::default()] {
            shines[MAX_LAMPS] = shine;
            let news = told.news(1, 62, &shines);
            let expected = ToClient::Lamps {
                session: 1,
                tick: 62,
                first: MAX_LAMPS as u8,
                shines: shines[MAX_LAMPS..].to_vec(),
            };
            assert_eq!(news, [expected]);
            told.sent(MAX_LAMPS as u8);
        }
        // No map without lamps costs a packet.
        let mut none = ToldLamps::new(&Switches(Vec::new()));
        assert!(ticks().all(|tick| none.news(1, tick, &[]).is_empty()));
    }
}
