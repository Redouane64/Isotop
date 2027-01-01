// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lights that move with players, movers and what flies, or flash for a moment.

use game_shared::protocol::{Holder, SeenLight, YOU};
use game_shared::tick_time;
use glam::{Quat, Vec3};
use world::Light;

/// A light of the server as it shines at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeardLight {
    pub place: Vec3,
    /// Of a spotlight: where it shines, with a length of 1, and its angle from one edge to
    /// the other in degrees.
    pub direction: Option<(Vec3, f32)>,
    /// Linear, and as bright as it is now.
    pub color: Vec3,
    /// In metres.
    pub radius: f32,
}

impl HeardLight {
    /// `at` and `turn` are of what carries the light, and `left` is the share of its
    /// brightness that it still has.
    pub fn new(light: &Light, (at, turn): (Vec3, Quat), left: f32) -> Self {
        let color = Vec3::from(light.color().map(f32::from)) / 255.0;
        let beam = light.beam();
        Self {
            place: at + turn * light.offset(),
            direction: beam.map(|beam| (turn * beam.direction, beam.angle)),
            color: color * color * light.brightness() * left,
            radius: light.radius(),
        }
    }
}

/// What the server said last.
#[derive(Default)]
pub(crate) struct CarriedLights {
    tick: u32,
    list: Vec<SeenLight>,
}

impl CarriedLights {
    pub fn hear(&mut self, tick: u32, lights: Vec<SeenLight>) {
        if tick >= self.tick {
            (self.tick, self.list) = (tick, lights);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// The times are the server's, in seconds: one for what this player carries, and one for
    /// everything else. `holder` says where what carries a light is, and how it is turned.
    /// What isn't known gives no light.
    pub fn at(
        &self,
        [own, others]: [f64; 2],
        holder: impl Fn(&Holder) -> Option<(Vec3, Quat)>,
    ) -> Vec<HeardLight> {
        let lights = self.list.iter().filter_map(|seen| {
            let time = match seen.holder {
                Holder::Player(YOU) => own,
                _ => others,
            };
            let left = match seen.fades {
                Some(seconds) => {
                    let share = (time - tick_time(seen.since)) / f64::from(seconds);
                    (0.0..1.0).contains(&share).then_some(1.0 - share as f32)?
                }
                None => 1.0,
            };
            Some(HeardLight::new(&seen.light, holder(&seen.holder)?, left))
        });
        lights.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(holder: Holder, since: u32, fades: Option<f32>) -> SeenLight {
        let light = Light::new([255, 0, 0], 2.0, 8.0).unwrap();
        SeenLight {
            light: light.at(Vec3::Y).unwrap(),
            holder,
            since,
            fades,
        }
    }

    #[test]
    fn a_flash_fades_evenly_and_ends_by_itself() {
        let mut lights = CarriedLights::default();
        let holders = [Holder::Place(Vec3::ZERO), Holder::Player(YOU)];
        lights.hear(70, holders.map(|h| seen(h, 60, Some(0.5))).to_vec());
        let red = |own, others| -> Vec<f32> {
            let here = |_: &Holder| Some((Vec3::ZERO, Quat::IDENTITY));
            let lights = lights.at([own, others], here);
            lights.iter().map(|light| light.color.x).collect()
        };
        assert_eq!(red(1.0, 0.9), [2.0]);
        assert_eq!(red(1.25, 1.0), [2.0, 1.0]);
        assert_eq!(red(1.5, 1.375), [0.5]);
        assert_eq!(red(1.6, 1.5), [0.0; 0]);
    }

    #[test]
    fn only_the_newest_list_counts() {
        let mut lights = CarriedLights::default();
        let light = seen(Holder::Player(3), 0, None);
        lights.hear(8, Vec::new());
        lights.hear(6, vec![light]);
        assert!(lights.is_empty());
        lights.hear(10, vec![light]);
        // Turned to the left, its own left is behind.
        let turn = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let [shown] = lights.at([0.0; 2], |_| Some((Vec3::X, turn)))[..] else {
            panic!("there is one light");
        };
        assert!(shown.place.length() < 1e-6, "{shown:?}");
        assert_eq!(lights.at([0.0; 2], |_| None), []);
    }
}
