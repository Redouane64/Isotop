// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Glowing pieces that fly apart and shrink, as the server tells of them. Like things that
//! fly, they are shown a moment in the past.

use crate::pieces::Dice;
use crate::scene::{create_cube, single_color};
use game_shared::protocol::ShownBurst;
use game_shared::{TICKS_PER_SECOND, tick_time};
use glam::{Mat4, Quat, Vec3};
use render_api::*;
use std::collections::{BTreeMap, HashMap};
use std::f32::consts::PI;
use world::{Burst, MAX_BURSTS};

/// How long one can be seen.
const SECONDS: f32 = 0.7;
/// After this many ticks it is over, also for whoever sees it late.
const OVER: u32 = 2 * TICKS_PER_SECOND;
/// Of one burst.
const PIECES: usize = 80;
/// How far they get and how large they are, as parts of its size.
const REACH: (f32, f32) = (0.11, 1.0);
const SIZE: (f32, f32) = (0.07, 0.27);
/// Colors that the renderer keeps. All that are seen at once have room.
const MAX_COLORS: usize = 4 * MAX_BURSTS;

/// A burst at the moment that is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeenBurst {
    /// Everyone sees the pieces fly the same way.
    seed: usize,
    pub burst: Burst,
    /// How long ago it began, in seconds.
    pub age: f32,
}

impl SeenBurst {
    /// How far from its place there can be something to see.
    pub(crate) fn reach(&self) -> f32 {
        self.burst.size() * (REACH.1 + SIZE.1)
    }
}

/// What the server has told of, by its tick and number.
#[derive(Default)]
pub(crate) struct Bursts(BTreeMap<(u32, u8), Burst>);

impl Bursts {
    pub fn hear(&mut self, shown: ShownBurst) {
        self.0.insert((shown.tick, shown.number), shown.burst);
        if self.0.len() > MAX_BURSTS {
            self.0.pop_first();
        }
    }

    /// Forgets what is long over. `now` is the tick of the newest snapshot.
    pub fn forget(&mut self, now: u32) {
        self.0 = self.0.split_off(&(now.saturating_sub(OVER), 0));
    }

    /// `time` is in seconds by the server's clock.
    pub fn at(&self, time: f64) -> Vec<SeenBurst> {
        let seen = self.0.iter().filter_map(|((tick, number), burst)| {
            let age = (time - tick_time(*tick)) as f32;
            (0.0..SECONDS).contains(&age).then_some(SeenBurst {
                seed: (*tick as usize) << 8 | usize::from(*number),
                burst: *burst,
                age,
            })
        });
        seen.collect()
    }
}

/// What the renderer keeps to draw them.
pub(crate) struct Sparks {
    mesh: MeshId,
    colors: HashMap<[u8; 3], TextureId>,
}

impl Sparks {
    pub fn new(renderer: &mut dyn Renderer) -> Result<Self, RenderError> {
        Ok(Self {
            mesh: create_cube(renderer)?,
            colors: HashMap::new(),
        })
    }

    /// Makes the colors of these ready to draw, and frees others if there are too many.
    pub fn load(
        &mut self,
        renderer: &mut dyn Renderer,
        seen: &[SeenBurst],
    ) -> Result<(), RenderError> {
        let needed = || seen.iter().flat_map(|seen| seen.burst.colors());
        for color in needed() {
            if self.colors.contains_key(&color) {
                continue;
            }
            if self.colors.len() >= MAX_COLORS {
                let unused = |color: &[u8; 3], _: &mut _| !needed().any(|other| other == *color);
                for (_, old) in self.colors.extract_if(unused) {
                    renderer.destroy_texture(old);
                }
            }
            self.colors.insert(color, single_color(renderer, color)?);
        }
        Ok(())
    }

    pub fn destroy(self, renderer: &mut dyn Renderer) {
        renderer.destroy_mesh(self.mesh);
        for texture in self.colors.into_values() {
            renderer.destroy_texture(texture);
        }
    }

    /// After `load` with the same one.
    pub fn draws(&self, seen: &SeenBurst) -> impl Iterator<Item = Draw<'static>> {
        let mesh = self.mesh;
        let (place, size) = (seen.burst.place(), seen.burst.size());
        let colors = seen
            .burst
            .colors()
            .map(|color| self.colors.get(&color).copied());
        let mut dice = Dice::new(seen.seed);
        let share = seen.age / SECONDS;
        // Fast at first.
        let way = 1.0 - (1.0 - share).powi(3);
        (0..PIECES).filter_map(move |_| {
            let direction = dice.within(1.0).normalize_or(Vec3::Z);
            let reach = dice.between(REACH.0, REACH.1);
            let width = size * dice.between(SIZE.0, SIZE.1) * (1.0 - share);
            let turned = Quat::from_scaled_axis(dice.within(PI));
            // Those further out are colder.
            let heat = share + reach * way * 0.45 + dice.between(-0.4, 0.4);
            let color = ((heat * 2.0) as usize).min(colors.len() - 1);
            Some(Draw {
                mesh,
                material: Material::Unlit {
                    albedo: colors[color]?,
                },
                transform: Mat4::from_scale_rotation_translation(
                    Vec3::splat(width),
                    turned,
                    place + direction * (size * reach * way),
                ),
                bones: &[],
                vertices: &[],
                lights: 0,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(tick: u32, number: u8) -> ShownBurst {
        ShownBurst {
            tick,
            number,
            burst: Burst::new(Vec3::ZERO, 2.0, &[]).unwrap(),
        }
    }

    #[test]
    fn a_burst_is_seen_once_and_for_a_moment() {
        let mut bursts = Bursts::default();
        for _ in 0..3 {
            bursts.hear(shown(60, 0));
        }
        bursts.hear(shown(60, 1));
        assert_eq!(bursts.at(0.99), []);
        let seen = bursts.at(1.5);
        assert_eq!(seen.len(), 2);
        assert_ne!(seen[0].seed, seen[1].seed);
        assert!((seen[0].age - 0.5).abs() < 1e-4);
        assert_eq!(bursts.at(1.71), []);
        bursts.forget(60 + OVER);
        assert_eq!(bursts.0.len(), 2);
        bursts.forget(61 + OVER);
        assert!(bursts.0.is_empty());
    }

    #[test]
    fn a_hostile_server_cannot_fill_the_memory() {
        let mut bursts = Bursts::default();
        for number in 0..2000 {
            bursts.hear(shown(number, 0));
        }
        assert_eq!(bursts.0.len(), MAX_BURSTS);
        assert_eq!(bursts.0.first_key_value().unwrap().0.0, 2000 - 64);
    }
}
