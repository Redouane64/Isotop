// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Colors and glow of materials, and how animations change them, with the standard
//! extension `KHR_animation_pointer`.

use std::collections::{BTreeMap, HashMap, HashSet};

use assets::{Look, LookTrack, LookValues, Mistake, MovingLook, Skeleton};

use crate::Place;
use crate::file::{self, AlphaMode, Animation, Channel, F32, File, Material, TextureInfo, get};
use crate::shapes::free_name;
use crate::skeleton::sampler;

pub const POINTER: &str = "KHR_animation_pointer";
pub const STRENGTH: &str = "KHR_materials_emissive_strength";
/// Where animations find the parts of a material, after its number.
pub const COLOR_PATH: &str = "pbrMetallicRoughness/baseColorFactor";
pub const GLOW_PATH: &str = "emissiveFactor";
const STRENGTH_PATH: &str = "extensions/KHR_materials_emissive_strength/emissiveStrength";

/// The looks that animations change.
pub struct Looks {
    pub all: Vec<MovingLook>,
    /// By the numbers of their materials in the file.
    pub materials: HashMap<usize, Moving>,
    /// For each animation in the file.
    pub tracks: Vec<Vec<LookTrack>>,
    /// How many values all animations read so far have in the file.
    pub keys: usize,
}

pub struct Moving {
    /// A position in `Looks::all`.
    pub look: u8,
    /// Whether its color changes too. The texture is without the color then.
    pub has_color: bool,
}

/// What one animation changes of a material.
#[derive(Default)]
struct Channels<'a> {
    color: Option<&'a Channel>,
    glow: Option<&'a Channel>,
    strength: Option<&'a Channel>,
}

/// The values of a channel, with at least one and with times in order.
struct Values<const N: usize> {
    step: bool,
    times: Vec<f32>,
    values: Vec<[f32; N]>,
}

impl Looks {
    /// `keys` is how many values were read before.
    pub fn read(file: &File, places: &[Place], keys: usize) -> Result<Self, Mistake> {
        let animations = &file.document.animations;
        let mut new = Self {
            all: Vec::new(),
            materials: HashMap::new(),
            tracks: vec![Vec::new(); animations.len()],
            keys,
        };
        let changes = changes(file, places)?;
        Skeleton::check_looks(changes.len())?;
        for (index, channels) in changes {
            let material = &file.document.materials[index];
            let has_color = channels.values().any(|c| c.color.is_some());
            let look = new.all.len() as u8;
            new.materials.insert(index, Moving { look, has_color });
            let name = crate::name(material.name.as_deref());
            let is_taken = |name: &str| new.all.iter().any(|look| look.material == name);
            new.all.push(MovingLook {
                material: free_name(is_taken, &name),
                rest: Look {
                    color: if has_color {
                        moving(material, color(material))
                    } else {
                        [1.0; 4]
                    },
                    glow: glow(material),
                },
            });
            for (at, channels) in channels {
                for (step, times, values) in
                    new.values(file, &animations[at], material, &channels)?
                {
                    new.tracks[at].push(LookTrack {
                        look,
                        step,
                        times,
                        values,
                    });
                }
            }
        }
        Ok(new)
    }

    /// Whether an animation ever lets this one glow.
    pub fn glows(&self, look: u8) -> bool {
        let mut tracks = self.tracks.iter().flatten().filter(|t| t.look == look);
        tracks.any(|track| match &track.values {
            LookValues::Glow(values) => values.as_flattened().iter().any(|n| *n != 0.0),
            LookValues::Color(_) => false,
        })
    }

    fn values(
        &mut self,
        file: &File,
        animation: &Animation,
        material: &Material,
        channels: &Channels,
    ) -> Result<Vec<(bool, Vec<f32>, LookValues)>, Mistake> {
        let mut found = Vec::new();
        if let Some(channel) = channels.color {
            let color = Values::read(file, animation, channel, "VEC4", &mut self.keys)?;
            let values = color
                .values
                .into_iter()
                .map(|c| moving(material, shown(material, c)))
                .collect();
            found.push((color.step, color.times, LookValues::Color(values)));
        }
        let mut read = |channel: Option<_>| {
            let channel = channel.map(|c| Values::read(file, animation, c, "VEC3", &mut self.keys));
            channel.transpose()
        };
        let glow = read(channels.glow)?;
        let strength = channels.strength;
        let strength =
            strength.map(|c| Values::<1>::read(file, animation, c, "SCALAR", &mut self.keys));
        let (rest, rest_strength) = (material.emissive_factor, material.strength());
        let glow = match (glow, strength.transpose()?) {
            (None, None) => return Ok(found),
            (Some(glow), None) => glow.map(|glow| shining(glow, rest_strength)),
            (None, Some(strength)) => strength.map(|[strength]| shining(rest, strength)),
            (Some(glow), Some(strength)) => strength.beside(&glow),
        };
        found.push((glow.step, glow.times, LookValues::Glow(glow.values)));
        Ok(found)
    }
}

/// What animations change of the materials that something in the scene has: by their
/// numbers, and then by those of the animations.
fn changes<'a>(
    file: &'a File,
    places: &[Place],
) -> Result<BTreeMap<usize, BTreeMap<usize, Channels<'a>>>, Mistake> {
    let document = &file.document;
    let meshes: HashSet<usize> = places.iter().map(|place| place.mesh).collect();
    let parts = meshes
        .iter()
        .flat_map(|&mesh| &document.meshes[mesh].primitives);
    let shown: HashSet<usize> = parts.filter_map(|part| part.material).collect();
    let mut found: BTreeMap<usize, BTreeMap<usize, Channels>> = BTreeMap::new();
    for (index, animation) in document.animations.iter().enumerate() {
        for channel in animation.channels.iter().filter(|c| c.is_pointer()) {
            let pointer = channel.target.extensions.pointer.as_ref();
            let pointer = pointer.ok_or("has an animation of an unknown kind")?;
            let Some((material, path)) = pointer
                .pointer
                .strip_prefix("/materials/")
                .and_then(|rest| rest.split_once('/'))
            else {
                continue;
            };
            if ![COLOR_PATH, GLOW_PATH, STRENGTH_PATH].contains(&path) {
                continue;
            }
            // Whatever is no number names none either.
            let number = material.parse().unwrap_or(usize::MAX);
            let material = get(&document.materials, number, "a material")?;
            let is_left_out = match path {
                COLOR_PATH => material.extensions.older.is_some(),
                _ => !material.can_glow(),
            };
            if !shown.contains(&number) || is_left_out {
                continue;
            }
            let channels = found.entry(number).or_default().entry(index).or_default();
            let place = match path {
                COLOR_PATH => &mut channels.color,
                GLOW_PATH => &mut channels.glow,
                _ => &mut channels.strength,
            };
            if place.replace(channel).is_some() {
                return Err("has an animation that changes a material in two ways at once".into());
            }
        }
    }
    Ok(found)
}

impl<const N: usize> Values<N> {
    fn read(
        file: &File,
        animation: &Animation,
        channel: &Channel,
        shape: &str,
        keys: &mut usize,
    ) -> Result<Self, Mistake> {
        let (step, sampler) = sampler(animation, channel)?;
        let times = file.elements(sampler.input, "SCALAR", &[F32])?;
        let values = file.elements(sampler.output, shape, &[F32])?;
        let count = times.count;
        if count == 0 || values.count != count {
            return Err("has an animation without a time for each value".into());
        }
        *keys = keys.saturating_add(count);
        Skeleton::check_keys(*keys)?;
        let times = (0..count).map(|at| Ok(times.floats::<1>(at)?[0]));
        let times = times.collect::<Result<Vec<_>, Mistake>>()?;
        if !times[0].is_finite() || !times.is_sorted_by(|a, b| a < b) {
            return Err("has an animation whose times are out of order".into());
        }
        let values = (0..count).map(|at| values.floats(at));
        Ok(Self {
            step,
            times,
            values: values.collect::<Result<_, _>>()?,
        })
    }

    fn map<const M: usize>(self, change: impl Fn([f32; N]) -> [f32; M]) -> Values<M> {
        Values {
            step: self.step,
            times: self.times,
            values: self.values.into_iter().map(change).collect(),
        }
    }

    fn at(&self, seconds: f32) -> [f32; N] {
        let next = self.times.partition_point(|&time| time <= seconds);
        let from = next.saturating_sub(1);
        let to = next.min(self.times.len() - 1);
        if self.step || from == to {
            return self.values[from];
        }
        let share = (seconds - self.times[from]) / (self.times[to] - self.times[from]);
        let (from, to) = (self.values[from], self.values[to]);
        std::array::from_fn(|i| from[i] + (to[i] - from[i]) * share)
    }
}

impl Values<1> {
    /// The glow of another channel, as strong as these values say. It has the times of
    /// both, and changes in a straight line in between.
    fn beside(&self, glow: &Values<3>) -> Values<3> {
        let step = self.step && glow.step;
        let mut times = [&self.times[..], &glow.times].concat();
        if !step {
            // Beside the other one, which changes slowly, a step is as short as possible.
            for (step, own) in [(self.step, &self.times), (glow.step, &glow.times)] {
                let steps = own[1..].iter().filter(|_| step);
                times.extend(steps.map(|time| time.next_down()));
            }
        }
        times.sort_unstable_by(f32::total_cmp);
        times.dedup();
        let values = times
            .iter()
            .map(|&time| shining(glow.at(time), self.at(time)[0]));
        Values {
            step,
            values: values.collect(),
            times,
        }
    }
}

/// As the engine multiplies a texture with it.
pub fn color(material: &Material) -> [f32; 4] {
    shown(material, material.base().0.unwrap_or([1.0; 4]))
}

/// Before any picture of it. None if the engine has no place for that picture.
pub fn glow(material: &Material) -> [f32; 3] {
    match material.can_glow() {
        true => shining(material.emissive_factor, material.strength()),
        false => [0.0; 3],
    }
}

/// A color in proportion to light as pictures have it.
pub fn curved([r, g, b, a]: [f32; 4]) -> [u8; 4] {
    let byte = |n: f32| (n.clamp(0.0, 1.0) * 255.0).round() as u8;
    let curve = |n: f32| byte(libm::powf(n.clamp(0.0, 1.0), 1.0 / 2.2));
    [curve(r), curve(g), curve(b), byte(a)]
}

/// What `curved` makes this color of.
pub fn linear(color: [u8; 4]) -> [f32; 4] {
    let [r, g, b, a] = color.map(|n| f32::from(n) / 255.0);
    let line = |n: f32| libm::powf(n, 2.2);
    [line(r), line(g), line(b), a]
}

/// A color that an animation changes. The engine cuts out what has an alpha below a
/// half. The texture is then without the color, so this moves another limit there. A
/// limit below half of the alpha can only move as far as the alpha can grow.
fn moving(material: &Material, [r, g, b, a]: [f32; 4]) -> [f32; 4] {
    let by = match (material.alpha_mode, material.alpha_cutoff) {
        (AlphaMode::Mask, Some(cutoff)) => 0.5 / cutoff.max(0.001),
        _ => 1.0,
    };
    [r, g, b, (a * by).min(1.0)]
}

/// The engine has no light that goes through something. Glass is see-through instead.
fn shown(material: &Material, color: [f32; 4]) -> [f32; 4] {
    /// At most, so that people still see it.
    const CLEAR: f32 = 0.75;
    let [mut r, mut g, mut b, a] = color.map(|n| n.clamp(0.0, 1.0));
    let transmission = material.transmission();
    // Without glass, the alpha of such a material means nothing.
    let a = if transmission > 0.0 { 1.0 } else { a };
    let volume = material.extensions.volume.as_ref();
    if let (true, Some([red, green, blue])) =
        (transmission > 0.0, volume.and_then(|v| v.attenuation_color))
    {
        r *= red.clamp(0.0, 1.0);
        g *= green.clamp(0.0, 1.0);
        b *= blue.clamp(0.0, 1.0);
    }
    // Dark glass lets less light through.
    let light = transmission * r.max(g).max(b);
    [r, g, b, a * (1.0 - light * CLEAR)]
}

fn shining(glow: [f32; 3], strength: f32) -> [f32; 3] {
    glow.map(|n| (n * strength).clamp(0.0, Look::MAX_GLOW))
}

impl Channel {
    /// Whether it changes something other than an object.
    pub fn is_pointer(&self) -> bool {
        self.target.path == "pointer"
    }
}

impl Material {
    /// Its color, and the picture that is multiplied with it.
    pub fn base(&self) -> (Option<[f32; 4]>, Option<&TextureInfo>) {
        match &self.extensions.older {
            Some(older) => (older.diffuse_factor, older.diffuse_texture.as_ref()),
            None => {
                let colors = &self.pbr_metallic_roughness;
                (colors.base_color_factor, colors.base_color_texture.as_ref())
            }
        }
    }

    /// The picture that says where the others are at each point.
    pub fn placed(&self) -> Option<&TextureInfo> {
        self.base().1.or(self.emissive_texture.as_ref())
    }

    /// Points have a single place on all pictures. So there is no glow if its picture is
    /// elsewhere than that of the color.
    fn can_glow(&self) -> bool {
        match (self.base().1, &self.emissive_texture) {
            (Some(base), Some(glow)) => glow.is_where(base),
            _ => true,
        }
    }

    /// 0 with a picture of it, because parts of it are often not glass at all, and
    /// where its author already chose how much one sees through it.
    pub fn transmission(&self) -> f32 {
        match &self.extensions.transmission {
            Some(light)
                if light.transmission_texture.is_none()
                    && matches!(self.alpha_mode, AlphaMode::Opaque) =>
            {
                light.transmission_factor.clamp(0.0, 1.0)
            }
            _ => 0.0,
        }
    }

    fn strength(&self) -> f32 {
        let strength = self.extensions.strength.as_ref();
        strength.map_or(1.0, |strength| strength.emissive_strength)
    }
}

impl Animation {
    /// Whether it has channels, and none of them moves an object.
    pub fn is_only_pointers(&self) -> bool {
        !self.channels.is_empty() && self.channels.iter().all(file::Channel::is_pointer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_cut_out_keeps_its_limit_while_its_color_changes() {
        let material = r#"{ "alphaMode": "MASK", "alphaCutoff": 0.1 }"#;
        let material: Material = serde_json::from_str(material).unwrap();
        let alpha = |alpha| moving(&material, [1.0, 1.0, 1.0, alpha])[3];
        assert!(alpha(0.3) >= 0.5);
        assert!(alpha(0.09) < 0.5);
    }
}
