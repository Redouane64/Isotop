// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Chooses which of the lights that move a renderer draws, and what each shines on.

use crate::carried_lights::HeardLight;
use glam::Vec3;
use map_visibility::{Areas, Visibility};
use render_api::{Beam, Light, MAX_LIGHTS};

/// The share of the angle of a spotlight that has its full light, as for those of maps.
const FULL: f32 = 0.6;

/// The lights of one picture.
#[derive(Default)]
pub(crate) struct MovingLights(Vec<Light>);

impl MovingLights {
    /// The nearest to an eye of those whose light `may_show` in the picture, which gets a
    /// box around it.
    pub fn new(heard: &[HeardLight], eye: Vec3, may_show: impl Fn((Vec3, Vec3)) -> bool) -> Self {
        let lights = heard.iter().map(light);
        let lights = lights.filter(|light| {
            let is_dark = light.color.max_element() <= 0.0;
            !is_dark && light.validate().is_ok() && may_show(reach(light))
        });
        let mut lights: Vec<Light> = lights.collect();
        let away = |light: &Light| light.position.distance(eye) - light.radius;
        lights.sort_by(|a, b| away(a).total_cmp(&away(b)));
        lights.truncate(MAX_LIGHTS);
        Self(lights)
    }

    pub fn list(&self) -> &[Light] {
        &self.0
    }

    /// Those that reach anything in a box, as `Draw::lights` has them. Closed walls hold
    /// them back as they hold back a look. `areas` are those that it is in, if they are known.
    pub fn on(
        &self,
        bounds: (Vec3, Vec3),
        areas: Option<&Areas>,
        visibility: Option<&Visibility>,
    ) -> u8 {
        let mut bits = 0;
        for (i, light) in self.0.iter().enumerate() {
            let sees = |v: &Visibility| match (areas, v.area(light.position)) {
                (Some(areas), Some(from)) => v.visible(from).overlaps(areas),
                _ => v.sees_box(light.position, bounds.0, bounds.1),
            };
            if reaches(light, bounds) && visibility.is_none_or(sees) {
                bits |= 1 << i;
            }
        }
        bits
    }
}

fn light(heard: &HeardLight) -> Light {
    Light {
        position: heard.place,
        color: heard.color,
        radius: heard.radius,
        beam: heard.direction.map(|(direction, angle)| {
            let half = angle.to_radians() / 2.0;
            Beam {
                direction,
                edge: half.cos(),
                full: (half * FULL).cos(),
            }
        }),
    }
}

fn reach(light: &Light) -> (Vec3, Vec3) {
    (light.position - light.radius, light.position + light.radius)
}

fn reaches(light: &Light, (min, max): (Vec3, Vec3)) -> bool {
    let nearest = light.position.clamp(min, max);
    if nearest.distance_squared(light.position) >= light.radius * light.radius {
        return false;
    }
    // A spotlight leaves out what is behind it.
    light.beam.is_none_or(|beam| {
        let (middle, half) = ((min + max) / 2.0 - light.position, (max - min) / 2.0);
        let way = beam.direction;
        beam.edge < 0.0 || way.dot(middle) + way.abs().dot(half) > 0.0
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(x: f32, radius: f32) -> HeardLight {
        HeardLight {
            place: Vec3::X * x,
            direction: None,
            color: Vec3::ONE,
            radius,
        }
    }

    #[test]
    fn the_nearest_that_show_are_drawn() {
        let mut all: Vec<_> = (0..20).map(|x| heard(20.0 - x as f32, 1.0)).collect();
        // Its light ends much nearer than its middle is.
        all.push(heard(-30.0, 29.5));
        all.push(HeardLight {
            color: Vec3::ZERO,
            ..heard(0.0, 1.0)
        });
        let lights = MovingLights::new(&all, Vec3::ZERO, |(min, _)| min.x != 1.0);
        let places: Vec<_> = lights.list().iter().map(|l| l.position.x).collect();
        assert_eq!(places, [1.0, -30.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]);
    }

    #[test]
    fn only_what_is_near_and_in_front_gets_light() {
        let beam = HeardLight {
            direction: Some((Vec3::X, 40.0)),
            ..heard(0.0, 5.0)
        };
        let lights = MovingLights::new(&[heard(0.0, 5.0), beam], Vec3::ZERO, |_| true);
        let on = |x: f32| lights.on((Vec3::X * x - 1.0, Vec3::X * x + 1.0), None, None);
        assert_eq!([-7.0, -3.0, 0.0, 3.0, 7.0].map(on), [0, 1, 3, 3, 0]);
    }
}
