// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Light of the map that changes, because lamps are switched or flicker, or because
//! something like a door gets out of the way.

use glam::{DVec3, Vec3};
use map_api::Brush;
use map_build::{Air, Layer, Mixer, Rows};
use physics_api::Pose;

/// How many points of what blocks light show how far it is out of the way.
const SAMPLES: usize = 64;
/// How many places are tried for them, because shapes may fill little of their box.
const TRIES: u32 = 2048;
/// From one place to the next, in shares of the box. So they are even along each axis too,
/// and the light changes evenly whichever way a door slides.
const STEP: DVec3 = DVec3::new(0.8191725134, 0.6710436067, 0.5497004779);

pub(crate) struct ChangingLight {
    mixer: Mixer,
    /// The lamp and the blocker of each layer.
    layers: Vec<(Option<usize>, Option<usize>)>,
    /// In the order of `Map::movers`.
    blockers: Vec<Blocker>,
    /// For each of `Map::movers`, which lamp it is.
    lamps: Vec<Option<usize>>,
    /// How much light each lamp gives now.
    shines: Vec<f32>,
    /// How far each of `Map::movers` is out of the way of light.
    open: Vec<f32>,
}

impl ChangingLight {
    /// `None` if nothing changes the light. `shadows` are the shapes of each mover that block
    /// it, and `lamps` says which of them are lamps.
    pub fn new(
        pages: &[Vec<u8>],
        layers: &[Layer],
        shadows: Vec<Vec<Brush>>,
        lamps: Vec<Option<usize>>,
    ) -> Option<Self> {
        Some(Self {
            mixer: Mixer::new(pages, layers)?,
            layers: layers.iter().map(|l| (l.lamp, l.blocker)).collect(),
            blockers: shadows.into_iter().map(Blocker::new).collect(),
            lamps,
            shines: Vec::new(),
            open: Vec::new(),
        })
    }

    /// The light for these lamps and movers, as for `Scene::set_light`. Returns which parts of
    /// the lightmaps changed, or `None` if nothing at all did.
    pub fn set(&mut self, air: &mut Air, lamps: &[f32], movers: &[Pose]) -> Option<Vec<Rows>> {
        self.open = self.open(movers);
        let shares = self.shares(lamps);
        self.shines = lamps.to_vec();
        let changed = self.mixer.set(&shares);
        // It can change without any lightmap.
        let is_air_new = air.set(&shares);
        (is_air_new || !changed.is_empty()).then_some(changed)
    }

    /// The share of its glow that a mover shows now: less only for the shapes of a lamp.
    pub fn glow(&self, mover: usize) -> f32 {
        let lamp = self.lamps.get(mover).copied().flatten();
        let shine = lamp.and_then(|lamp| self.shines.get(lamp));
        shine.copied().unwrap_or(1.0)
    }

    /// Whether a mover lets no light through that could change, or never holds any back.
    pub fn is_closed(&self, mover: usize) -> bool {
        let holds_back = self.layers.iter().any(|(_, by)| *by == Some(mover));
        !holds_back || self.open.get(mover).is_none_or(|open| *open == 0.0)
    }

    /// Whether the last call of `set` changed one of these layers.
    pub fn has_changed(&self, layers: &[usize]) -> bool {
        layers.iter().any(|layer| self.mixer.has_changed(*layer))
    }

    pub fn lightmaps(&self) -> &[Vec<u8>] {
        self.mixer.pages()
    }

    fn open(&self, movers: &[Pose]) -> Vec<f32> {
        let blockers = self.blockers.iter().enumerate().map(|(mover, blocker)| {
            let pose = movers.get(mover).copied().unwrap_or_default();
            blocker.out_of_the_way(pose)
        });
        blockers.collect()
    }

    /// How much of each layer there is.
    fn shares(&self, lamps: &[f32]) -> Vec<f32> {
        let share = |list: &[f32], index: Option<usize>| {
            let share = index.and_then(|index| list.get(index));
            share.copied().unwrap_or(1.0)
        };
        let layers = self.layers.iter();
        layers
            .map(|&(lamp, blocker)| share(lamps, lamp) * share(&self.open, blocker))
            .collect()
    }
}

/// Something that blocks light while it is where the map puts it.
struct Blocker {
    shapes: Vec<Brush>,
    /// Points inside the shapes, where the map puts them.
    samples: Vec<Vec3>,
}

impl Blocker {
    fn new(shapes: Vec<Brush>) -> Self {
        let bounds = shapes.iter().map(Brush::bounds);
        let bounds = bounds.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
        let (min, max) = bounds.unwrap_or_default();
        let places = (0..TRIES).map(|i| {
            let share = (STEP * f64::from(i) + 0.5).fract().as_vec3();
            min + (max - min) * share
        });
        let is_inside = |place: &Vec3| shapes.iter().any(|shape| shape.contains(*place));
        let mut samples: Vec<Vec3> = places.filter(is_inside).take(SAMPLES).collect();
        // A shape that is small beside the others counts as well.
        for shape in &shapes {
            if !samples.iter().any(|place| shape.contains(*place)) {
                let corners = shape.faces().iter().flat_map(|face| face.corners());
                let count = corners.clone().count() as f32;
                samples.push(corners.sum::<Vec3>() / count);
            }
        }
        Self { shapes, samples }
    }

    /// The share of the place where the map puts it that it leaves free now. That is all of
    /// it for what is gone, broken or carried, because its pose is then far away.
    fn out_of_the_way(&self, pose: Pose) -> f32 {
        if pose == Pose::HOME && !self.samples.is_empty() {
            return 0.0;
        }
        let is_free = |place: &&Vec3| {
            let on_it = pose.undo(**place);
            !self.shapes.iter().any(|shape| shape.contains(on_it))
        };
        let free = self.samples.iter().filter(is_free).count();
        match self.samples.len() {
            0 => 1.0,
            all => free as f32 / all as f32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Quat;
    use std::f32::consts::{FRAC_PI_2, PI};

    fn blocker(shapes: &str) -> Blocker {
        let map = format!("isotope-map 1\nspawn at 0 0 0\nentity door name door\n{shapes}");
        let mut map = map_text::parse(map.as_bytes()).unwrap();
        Blocker::new(map.movers.remove(0).brushes)
    }

    const DOOR: &str = "box min 0 0 0 max 1 0.1 2 texture a entity door shadow";

    #[test]
    fn a_sliding_door_opens_evenly_whichever_way() {
        let door = blocker(DOOR);
        assert_eq!(door.samples.len(), SAMPLES);
        for size in [Vec3::X, Vec3::NEG_Y * 0.1, Vec3::Z * 2.0] {
            let mut before = 0.0;
            for i in 0..=100 {
                let moved = i as f32 / 100.0;
                let open = door.out_of_the_way((size * moved).into());
                assert!(
                    open >= before && (open - moved).abs() < 0.06,
                    "{moved} {open}"
                );
                before = open;
            }
            assert_eq!(before, 1.0);
        }
    }

    #[test]
    fn what_turns_gets_out_of_the_way_too() {
        let door = blocker(DOOR);
        let turned = |angle, pivot| {
            let pose = Pose::new(Vec3::ZERO, Quat::from_rotation_z(angle), pivot);
            door.out_of_the_way(pose.unwrap())
        };
        let hinge = Vec3::new(0.0, 0.05, 0.0);
        assert!(turned(-FRAC_PI_2, hinge) > 0.9);
        assert!((0.01..0.9).contains(&turned(-0.1, hinge)));
        // Half a turn around its middle puts it where it was.
        assert!(turned(PI, Vec3::new(0.5, 0.05, 1.0)) < 0.05);
    }

    #[test]
    fn what_is_gone_blocks_nothing() {
        let door = blocker(DOOR);
        assert_eq!(door.out_of_the_way(Pose::HOME), 0.0);
        assert_eq!(door.out_of_the_way(Pose::GONE), 1.0);
        let nothing = Blocker::new(Vec::new());
        assert_eq!(nothing.out_of_the_way(Pose::HOME), 1.0);
    }

    #[test]
    fn a_shape_that_is_small_beside_the_others_counts() {
        let small = "box min 90 90 90 max 90.01 90.01 90.01 texture a entity door shadow";
        let both = blocker(&format!("{DOOR}\n{small}"));
        for shape in &both.shapes {
            assert!(both.samples.iter().any(|place| shape.contains(*place)));
        }
        assert_eq!(both.out_of_the_way((Vec3::X * 5.0).into()), 1.0);
    }

    #[test]
    fn a_layer_needs_its_lamp_and_the_way_free() {
        let layer = |lamp, blocker| Layer {
            lamp,
            blocker,
            patches: Vec::new(),
        };
        let layers = [
            layer(Some(1), None),
            layer(None, Some(0)),
            layer(Some(1), Some(0)),
        ];
        let shapes = blocker(DOOR).shapes;
        let mut light =
            ChangingLight::new(&[], &layers, vec![shapes.clone()], vec![Some(1)]).unwrap();
        light.open = light.open(&[]);
        assert_eq!(light.shares(&[]), [1.0, 0.0, 0.0]);
        assert!(light.is_closed(0));
        light.open = light.open(&[Pose::GONE]);
        assert_eq!(light.shares(&[1.0, 0.5]), [0.5, 1.0, 0.5]);
        assert!(!light.is_closed(0));
        assert!(ChangingLight::new(&[], &[], vec![shapes], vec![None]).is_none());
    }
}
