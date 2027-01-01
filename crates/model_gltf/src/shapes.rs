// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Shape keys, which glTF calls morph targets, and how animations change them.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use assets::{Mistake, Model, Shape, ShapeTrack, Skeleton};

use crate::Place;
use crate::file::{self, F32, File, get, name_or};
use crate::skeleton::sampler;

/// What was found of all shapes in the scene.
#[derive(Default)]
pub struct Shapes {
    pub all: Vec<Shape>,
    /// For each place, which shapes the targets of its mesh are.
    pub places: Vec<Rc<[u32]>>,
    /// For each animation in the file.
    pub tracks: Vec<Vec<ShapeTrack>>,
    /// How many values these have in the file.
    pub keys: usize,
}

/// Meshes share a shape if they have the same name for it and it always shows as
/// much in all of them. So an eye that is there twice blinks as one.
#[derive(PartialEq)]
struct Found {
    name: String,
    /// How many before it in its mesh have the same name.
    before: usize,
    rest: f32,
    /// With the numbers of the animations.
    tracks: Vec<(usize, ShapeTrack)>,
}

impl Shapes {
    /// Nobody sees the shapes of `hidden` objects.
    pub fn read(file: &File, places: &[Place], hidden: &HashSet<usize>) -> Result<Self, Mistake> {
        let animations = &file.document.animations;
        let mut channels: HashMap<usize, Vec<_>> = HashMap::new();
        for (index, animation) in animations.iter().enumerate() {
            for channel in &animation.channels {
                if let ("weights", Some(node)) = (channel.target.path.as_str(), channel.target.node)
                {
                    let of_node = channels.entry(node).or_default();
                    of_node.push((index, animation, channel));
                }
            }
        }
        let mut new = Self {
            tracks: vec![Vec::new(); animations.len()],
            ..Self::default()
        };
        let mut found: Vec<Found> = Vec::new();
        let mut counts: HashMap<usize, usize> = HashMap::new();
        // The shapes of meshes without weights or an animation of their own.
        let mut plain: HashMap<usize, Rc<[u32]>> = HashMap::new();
        let mut offsets = 0;
        for place in places {
            let count = match counts.get(&place.mesh) {
                Some(count) => *count,
                None => {
                    let count = targets(file, place.mesh, &mut offsets)?;
                    counts.insert(place.mesh, count);
                    count
                }
            };
            let channels = match count {
                0 => None,
                _ => channels.remove(&place.node),
            };
            let node = &file.document.nodes[place.node];
            let is_plain = channels.is_none() && node.weights.is_none();
            if let (true, Some(known)) = (is_plain, plain.get(&place.mesh)) {
                new.places.push(known.clone());
                continue;
            }
            let mut own = keys(file, place, count)?;
            for (index, animation, channel) in channels.into_iter().flatten() {
                let tracks = new.weights(file, animation, channel, count)?;
                // A channel always has every shape of its mesh, also those that
                // its author didn't animate.
                let rests = |track: &ShapeTrack, key: &Found| {
                    track.weights.iter().all(|&weight| weight == key.rest)
                };
                let all = tracks.iter().zip(&own).all(|(t, key)| rests(t, key));
                for (track, key) in tracks.into_iter().zip(&mut own) {
                    if all || !rests(&track, key) {
                        key.tracks.push((index, track));
                    }
                }
            }
            let own = own.into_iter().map(|key| {
                if let Some(known) = found.iter().position(|other| *other == key) {
                    return Ok(known as u32);
                }
                Skeleton::check_shapes(found.len() + 1)?;
                let shape = found.len() as u32;
                let tracks = key.tracks.iter().cloned();
                for (index, track) in tracks {
                    new.tracks[index].push(ShapeTrack { shape, ..track });
                }
                new.all.push(Shape {
                    name: free_name(|n| new.all.iter().any(|s| s.name == n), &key.name),
                    rest: key.rest,
                });
                found.push(key);
                Ok(shape)
            });
            let own = own.collect::<Result<Rc<[_]>, Mistake>>()?;
            if is_plain {
                plain.insert(place.mesh, own.clone());
            }
            new.places.push(own);
        }
        match channels.keys().all(|node| hidden.contains(node)) {
            true => Ok(new),
            false => Err(Mistake::with_fix(
                "has an animation of shape keys that nothing in its scene has",
                "export the model again without that animation",
            )),
        }
    }

    /// One track for each shape of a mesh, and always with at least one value.
    fn weights(
        &mut self,
        file: &File,
        animation: &file::Animation,
        channel: &file::Channel,
        count: usize,
    ) -> Result<Vec<ShapeTrack>, Mistake> {
        let (step, sampler) = sampler(animation, channel)?;
        let times = file.elements(sampler.input, "SCALAR", &[F32])?;
        let weights = file.values(sampler.output, "SCALAR")?;
        if times.count == 0 || Some(weights.count) != times.count.checked_mul(count) {
            return Err("has an animation without a time for each value".into());
        }
        self.keys = self.keys.saturating_add(weights.count);
        Skeleton::check_keys(self.keys)?;
        let number = |list: &file::Elements, at| Ok::<_, Mistake>(list.floats::<1>(at)?[0]);
        let last = times.count - 1;
        let tracks = (0..count).map(|shape| {
            let weight = |at| number(&weights, at * count + shape);
            let mut track = ShapeTrack {
                shape: 0,
                step,
                times: Vec::new(),
                weights: Vec::new(),
            };
            // A frame of a cloth shows only for a moment, so most are the same
            // as those around them.
            for at in 0..=last {
                let own = weight(at)?;
                if at == 0 || at == last || weight(at - 1)? != own || weight(at + 1)? != own {
                    track.times.push(number(&times, at)?);
                    track.weights.push(own);
                }
            }
            Ok(track)
        });
        tracks.collect()
    }
}

/// How many shapes a mesh has. `offsets` counts what lists in the file name.
fn targets(file: &File, mesh: usize, offsets: &mut usize) -> Result<usize, Mistake> {
    let parts = &file.document.meshes[mesh].primitives;
    let count = parts.first().map_or(0, |part| part.targets.len());
    Skeleton::check_shapes(count)?;
    if parts.iter().any(|part| part.targets.len() != count) {
        return Err("has a mesh whose parts have different shape keys".into());
    }
    for target in parts.iter().flat_map(|part| &part.targets) {
        for accessor in [target.position, target.normal].into_iter().flatten() {
            *offsets = offsets.saturating_add(file.check_sparse(accessor)?);
            // Positions and normals count together.
            Model::check_offsets(*offsets / 2)?;
        }
    }
    Ok(count)
}

/// The shapes of a mesh, without their animations.
fn keys(file: &File, place: &Place, count: usize) -> Result<Vec<Found>, Mistake> {
    let mesh = get(&file.document.meshes, place.mesh, "a mesh")?;
    let node = &file.document.nodes[place.node];
    let rest = node.weights.as_ref().or(mesh.weights.as_ref());
    if rest.is_some_and(|rest| rest.len() != count) {
        return Err("has a mesh without a value for each shape key".into());
    }
    let names = mesh.extras.as_ref().and_then(|e| e.get("targetNames"));
    let mut seen: HashMap<String, usize> = HashMap::new();
    let keys = (0..count).map(|index| {
        let name = names.and_then(|names| names.get(index)?.as_str());
        let name = name_or(name, "shape", index);
        let seen = seen.entry(name.clone()).or_default();
        *seen += 1;
        Found {
            name,
            before: *seen - 1,
            rest: rest.map_or(0.0, |rest| rest[index]),
            tracks: Vec::new(),
        }
    });
    Ok(keys.collect())
}

/// `smile` becomes `smile_2` if another one has that name.
pub fn free_name(is_taken: impl Fn(&str) -> bool, name: &str) -> String {
    let names = (2..).map(|number| format!("{name}_{number}"));
    let mut names = std::iter::once(name.to_owned()).chain(names);
    let free = names.find(|name| !is_taken(name));
    free.expect("there are more numbers than shapes")
}
