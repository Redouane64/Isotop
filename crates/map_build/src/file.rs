// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Keeps finished levels in the cache for assets, so that the light of a map is
//! calculated only once.

use assets::{Asset, Assets, Mistake, Name};
use map_api::{
    Brush, Cone, Face, Light, MAX_BRUSHES, MAX_COORDINATE, MAX_FACES, Map, ModelShape, Mover,
    PlacedModel, Sun, Volume, VolumeKind,
};
use map_visibility::{Areas, Visibility};
use render_api::Vertex;

use crate::{
    Air, Layer, Level, MAX_PAGES, PAGE_SIZE, Part, Patch, Quality, Settings, Surface, calculate,
    models,
};

/// Raise the version whenever the same map would give another level.
const RECIPE: (&str, u32) = ("light", 14);
use crate::solve::MAX_LAYERS;
/// In all layers together. Small ones need many times more memory than in the file.
pub const MAX_PATCHES: usize = 1 << 20;
const PAGE_BYTES: usize = (PAGE_SIZE * PAGE_SIZE * 4) as usize;

/// Returns what `build` does, from the cache if it holds this map's with the
/// same surfaces and quality. A draft is never kept.
///
/// While it calculates, it reports the finished share, up to 1, and gives up if
/// `on_progress` returns false.
pub fn light(
    map: &Map,
    surfaces: &[Surface],
    settings: Settings,
    assets: &Assets,
    on_progress: impl FnMut(f32) -> bool,
) -> Result<Level, assets::Error> {
    let lamps = map.switched().len();
    let usable = |level: &Level| {
        let exists = |mover: usize| mover < map.movers.len();
        let is_water = |index: usize| {
            let volume = map.volumes.get(index);
            volume.is_some_and(|v| matches!(v.kind, VolumeKind::Water { .. }))
        };
        level.parts.iter().all(|p| {
            p.texture < map.textures.len()
                && p.mover.is_none_or(exists)
                && p.water.is_none_or(is_water)
        }) && level.layers.iter().all(|layer| {
            layer.blocker.is_none_or(exists) && layer.lamp.is_none_or(|lamp| lamp < lamps)
        })
    };
    if matches!(settings.quality, Quality::Draft) {
        // Every step of a change makes another one, which nobody needs again.
        return calculate(map, surfaces, settings, on_progress)
            .map_err(|e| Mistake::from(e).into());
    }
    assets.derive(RECIPE, &source(map, surfaces, settings), usable, || {
        tracing::info!("calculating the light of the map");
        Ok(calculate(map, surfaces, settings, on_progress)?)
    })
}

/// The file that spares `light` the work if a source of the assets has it, as an
/// exported game does. `level` is what `light` returned for the same input. What nobody can
/// ever see is left out.
pub fn light_file(
    map: &Map,
    surfaces: &[Surface],
    settings: Settings,
    level: &Level,
) -> (Name, Vec<u8>) {
    let level = level.clone().without_unseen();
    assets::derived_file(RECIPE, &source(map, surfaces, settings), &level)
}

/// Everything in a map that `calculate` uses. It is not the map's file, so that
/// a moved spawn changes nothing and a corrected map format does.
fn source(map: &Map, surfaces: &[Surface], settings: Settings) -> Vec<u8> {
    let mut bytes = map_visibility::reached(map);
    bytes.push(settings.quality as u8); // The number of threads changes nothing.
    bytes.extend(describe(map, surfaces));
    bytes
}

/// The same without the quality, and without where players can get.
pub fn describe(map: &Map, surfaces: &[Surface]) -> Vec<u8> {
    // Without `..`, so that whoever adds something has to decide about it.
    let Map {
        saves: _, // Only for saved games.
        ambient,
        sky,
        backdrop: _, // Lights up nothing.
        sun,
        brushes,
        movers,
        lights,
        textures: _, // Faces only hold their position in the list.
        spawns: _,   // Only where they lead to matters.
        entities: _,
        volumes,
        paths: _, // Nobody sees them.
        followers: _,
        models: _, // Those that cast shadows come at the end.
    } = map;
    let mut bytes = Vec::new();
    let count = |bytes: &mut Vec<u8>, n: usize| bytes.extend((n as u64).to_le_bytes());
    let numbers = |bytes: &mut Vec<u8>, numbers: &[f32]| {
        bytes.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
    };
    count(&mut bytes, surfaces.len());
    for surface in surfaces {
        numbers(&mut bytes, &surface.numbers());
    }
    numbers(&mut bytes, &ambient.to_array());
    numbers(&mut bytes, &sky.to_array());
    count(&mut bytes, usize::from(sun.is_some()));
    if let Some(Sun { direction, color }) = sun {
        numbers(&mut bytes, &direction.to_array());
        numbers(&mut bytes, &color.to_array());
    }
    count(&mut bytes, lights.len());
    let mut switched = Vec::new();
    for (i, light) in lights.iter().enumerate() {
        let Light {
            line: _,
            position,
            color,
            radius,
            size,
            cone,
            entity,
        } = light;
        numbers(&mut bytes, &position.to_array());
        numbers(&mut bytes, &color.to_array());
        numbers(&mut bytes, &[*radius, *size]);
        count(&mut bytes, usize::from(cone.is_some()));
        if let Some(cone) = cone {
            let Cone {
                direction,
                edge,
                full,
            } = cone;
            numbers(&mut bytes, &direction.to_array());
            numbers(&mut bytes, &[*edge, *full]);
        }
        switched.extend(entity.map(|entity| (i, entity)));
    }
    for (index, volume) in volumes.iter().enumerate() {
        let Volume {
            line: _,
            min,
            max,
            kind,
            // Neither a force nor a current changes the light.
            mover: _,
            switch: _,
        } = volume;
        let VolumeKind::Water {
            paint,
            liquid: _,  // How it looks is only up to the paint.
            drag: _,    // Only for whoever moves in it.
            current: _, // The same.
        } = kind
        else {
            continue; // Nobody sees it.
        };
        count(&mut bytes, index);
        numbers(&mut bytes, &min.to_array());
        numbers(&mut bytes, &max.to_array());
        count(&mut bytes, paint.texture);
        numbers(&mut bytes, &paint.u.to_array());
        numbers(&mut bytes, &paint.v.to_array());
    }
    count(&mut bytes, usize::MAX); // The end of the waters.
    count(&mut bytes, brushes.len());
    let mut all: Vec<&Brush> = brushes.iter().collect();
    for mover in movers {
        // What changes the light comes at the end.
        let Mover {
            entity: _,
            brushes,
            shadows: _,
        } = mover;
        count(&mut bytes, brushes.len());
        all.extend(brushes);
    }
    for brush in all {
        count(&mut bytes, brush.faces().len());
        for face in brush.faces() {
            let Face { plane, paint, .. } = face;
            count(&mut bytes, face.normals().len());
            for normal in face.normals() {
                numbers(&mut bytes, &normal.to_array());
            }
            numbers(&mut bytes, &plane.normal.to_array());
            numbers(&mut bytes, &[plane.distance]);
            count(&mut bytes, paint.texture);
            numbers(&mut bytes, &paint.u.to_array());
            numbers(&mut bytes, &paint.v.to_array());
            count(&mut bytes, face.corners().len());
            for corner in face.corners() {
                numbers(&mut bytes, &corner.to_array());
            }
        }
    }
    describe_models(map, &mut bytes);
    describe_changes(map, &switched, &mut bytes);
    describe_unseen(map, &mut bytes);
    bytes
}

/// Nothing at all without shapes that nobody sees, so that other maps keep the light that
/// they have in the cache. Those shapes get no light and hold none back.
fn describe_unseen(map: &Map, bytes: &mut Vec<u8>) {
    let moving = map.movers.iter().flat_map(|mover| &mover.brushes);
    let all = map.brushes.iter().chain(moving).enumerate();
    let unseen: Vec<usize> = (all.filter(|(_, brush)| brush.unseen))
        .map(|(i, _)| i)
        .collect();
    if unseen.is_empty() {
        return;
    }
    let mut count = |n: usize| bytes.extend((n as u64).to_le_bytes());
    count(usize::MAX - 1); // No other list starts like this.
    count(unseen.len());
    unseen.into_iter().for_each(count);
}

/// Nothing at all without light that can change, for the same reason as below. `switched`
/// are the lights that an entity can change, with that entity.
fn describe_changes(map: &Map, switched: &[(usize, usize)], bytes: &mut Vec<u8>) {
    let is_still = map.movers.iter().all(|mover| mover.shadows.is_empty());
    if switched.is_empty() && is_still {
        return;
    }
    let mut count = |n: usize| bytes.extend((n as u64).to_le_bytes());
    let entities = map.switched();
    let number = |entity: usize| entities.binary_search(&entity).ok();
    count(switched.len());
    for &(light, entity) in switched {
        count(light);
        count(number(entity).unwrap_or_default());
    }
    for mover in &map.movers {
        // Its shapes can shine, and are switched too.
        count(number(mover.entity).map_or(0, |number| number + 1));
        count(mover.shadows.len());
        mover.shadows.iter().for_each(|&shape| count(shape));
    }
}

/// Nothing at all without models that cast shadows, so that other maps keep the light
/// that they have in the cache.
fn describe_models(map: &Map, bytes: &mut Vec<u8>) {
    let (shapes, placed) = models::all(map);
    if placed.is_empty() {
        return;
    }
    let count = |bytes: &mut Vec<u8>, n: usize| bytes.extend((n as u64).to_le_bytes());
    let numbers = |bytes: &mut Vec<u8>, numbers: &[f32]| {
        bytes.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
    };
    count(bytes, placed.len());
    for (shape, model) in placed {
        let PlacedModel {
            line: _,
            name: _,
            position,
            rotation,
            scale,
            solid: _, // Only for players.
            plays: _, // The shadow is that at rest.
            mover: _, // None of these has one.
            shape: _, // Below, once for all models that share it.
            animations: _,
            brushes: _,
        } = model;
        count(bytes, shape);
        numbers(bytes, &position.to_array());
        numbers(bytes, &rotation.to_cols_array());
        numbers(bytes, &[*scale]);
    }
    for shape in shapes {
        let ModelShape { min, max, opaque } = &**shape;
        numbers(bytes, &min.to_array());
        numbers(bytes, &max.to_array());
        count(bytes, opaque.len());
        for corner in opaque.as_flattened() {
            numbers(bytes, &corner.to_array());
        }
    }
}

/// The number of pages and of parts; the visibility; for each part its mover,
/// counted from 1 or 0 for none, its water in the same way, its texture, page,
/// number of vertices and number of indices, then its areas and those; for each
/// layer its lamp and blocker, both counted as the mover, and its patches; the light in
/// the air; and at last the pages.
impl Asset for Level {
    const KIND: &'static str = "level";
    const FORMAT: u32 = 7;
    /// All pages, and more triangles than the largest map can have.
    const MAX_FILE_BYTES: usize = 2 * MAX_PAGES * PAGE_BYTES;

    fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        let count = |bytes: &mut Vec<u8>, n: usize| bytes.extend((n as u32).to_le_bytes());
        count(&mut bytes, self.pages.len());
        count(&mut bytes, self.parts.len());
        bytes.extend(self.visibility.encode());
        for part in &self.parts {
            count(&mut bytes, part.mover.map_or(0, |mover| mover + 1));
            count(&mut bytes, part.water.map_or(0, |water| water + 1));
            count(&mut bytes, part.texture);
            count(&mut bytes, part.page);
            count(&mut bytes, part.vertices.len());
            count(&mut bytes, part.indices.len());
            bytes.extend(part.areas.encode(self.visibility.areas()));
            for v in &part.vertices {
                let places = v.position.iter().chain(&v.normal);
                let numbers = places.chain(&v.uv).chain(&v.light_uv);
                bytes.extend(numbers.flat_map(|n| n.to_le_bytes()));
            }
            bytes.extend(part.indices.iter().flat_map(|i| i.to_le_bytes()));
        }
        count(&mut bytes, self.layers.len());
        for Layer {
            lamp,
            blocker,
            patches,
        } in &self.layers
        {
            count(&mut bytes, lamp.map_or(0, |lamp| lamp + 1));
            count(&mut bytes, blocker.map_or(0, |mover| mover + 1));
            count(&mut bytes, patches.len());
            for patch in patches {
                count(&mut bytes, patch.page);
                let height = patch.rgb.len() / (patch.width as usize * 3);
                for n in [patch.x, patch.y, patch.width, height as u32] {
                    bytes.extend(n.to_le_bytes());
                }
                bytes.extend(&patch.rgb);
            }
        }
        self.air.encode(&mut bytes);
        bytes.reserve_exact(self.pages.len() * PAGE_BYTES);
        bytes.extend(self.pages.iter().flatten());
        bytes
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut rest = Rest(bytes);
        let (page_count, part_count) = (rest.count()?, rest.count()?);
        if page_count > MAX_PAGES || part_count > MAX_BRUSHES * MAX_FACES {
            return Err("has too many pages or parts".into());
        }
        let (visibility, after) = Visibility::decode(rest.0)?;
        rest.0 = after;
        let mut parts = Vec::new();
        for _ in 0..part_count {
            let part = rest.part(visibility.areas())?;
            if part.page >= page_count {
                return Err("has a part without a page".into());
            }
            parts.push(part);
        }
        let layer_count = rest.count()?;
        if layer_count > MAX_LAYERS {
            return Err("has too many layers".into());
        }
        let mut layers = Vec::new();
        let mut patches_left = MAX_PATCHES;
        for _ in 0..layer_count {
            let layer = rest.layer(page_count, patches_left)?;
            patches_left -= layer.patches.len();
            layers.push(layer);
        }
        let air = Air::decode(layer_count, |count| {
            Ok(rest.take::<1>(count)?.as_flattened())
        })?;
        let (pages, wrong) = rest.0.as_chunks::<PAGE_BYTES>();
        if pages.len() != page_count || !wrong.is_empty() {
            return Err("has more or fewer pages than it says".into());
        }
        Ok(Self {
            parts,
            pages: pages.iter().map(|page| page.to_vec()).collect(),
            visibility,
            air,
            layers,
        })
    }

    /// Nothing at all. Never shown, because a map without light does not open.
    fn placeholder() -> Self {
        Self {
            parts: Vec::new(),
            pages: Vec::new(),
            visibility: Visibility::default(),
            air: Air::default(),
            layers: Vec::new(),
        }
    }
}

/// What is still to be read of a file.
struct Rest<'a>(&'a [u8]);

impl<'a> Rest<'a> {
    /// The next `count` groups of `N` bytes. Makes room for nothing before it
    /// knows that they are there.
    fn take<const N: usize>(&mut self, count: usize) -> Result<&'a [[u8; N]], String> {
        let split = count
            .checked_mul(N)
            .and_then(|size| self.0.split_at_checked(size));
        let (taken, rest) = split.ok_or("ends too early")?;
        self.0 = rest;
        Ok(taken.as_chunks().0)
    }

    fn count(&mut self) -> Result<usize, String> {
        Ok(u32::from_le_bytes(self.take(1)?[0]) as usize)
    }

    /// Of a level with this many pages, with up to so many patches.
    fn layer(&mut self, pages: usize, max_patches: usize) -> Result<Layer, String> {
        let lamp = self.count()?.checked_sub(1);
        let blocker = self.count()?.checked_sub(1);
        let patch_count = self.count()?;
        if patch_count > max_patches {
            return Err("has too many patches".into());
        }
        let mut patches = Vec::new();
        for _ in 0..patch_count {
            let page = self.count()?;
            let [x, y, width, height] = [(); 4].map(|()| self.count());
            let (x, y, width, height) = (x?, y?, width?, height?);
            let fits = |from: usize, size: usize| {
                let end = from.checked_add(size);
                size > 0 && end.is_some_and(|end| end <= PAGE_SIZE as usize)
            };
            if page >= pages || !fits(x, width) || !fits(y, height) {
                return Err("has a patch outside of its pages".into());
            }
            patches.push(Patch {
                page,
                x: x as u32,
                y: y as u32,
                width: width as u32,
                rgb: self.take::<3>(width * height)?.as_flattened().to_vec(),
            });
        }
        Ok(Layer {
            lamp,
            blocker,
            patches,
        })
    }

    /// Of a map with this many areas.
    fn part(&mut self, areas: usize) -> Result<Part, String> {
        let mover = self.count()?.checked_sub(1);
        let water = self.count()?.checked_sub(1);
        let (texture, page) = (self.count()?, self.count()?);
        let (vertex_count, index_count) = (self.count()?, self.count()?);
        let bits = self.take::<1>(areas.div_ceil(8))?.as_flattened();
        let areas = Areas::decode(bits, areas).ok_or("has a part in areas that do not exist")?;
        let mut vertices = Vec::new();
        for bytes in self.take::<{ 10 * 4 }>(vertex_count)? {
            let mut n = bytes.as_chunks().0.iter().map(|b| f32::from_le_bytes(*b));
            let [x, y, z, a, b, c, u, v, light_u, light_v] =
                std::array::from_fn(|_| n.next().unwrap());
            let vertex = Vertex {
                position: [x, y, z],
                normal: [a, b, c],
                uv: [u, v],
                light_uv: [light_u, light_v],
            };
            let inside = vertex.position.iter().all(|n| n.abs() <= MAX_COORDINATE);
            let straight = (glam::Vec3::from(vertex.normal).length() - 1.0).abs() < 0.01;
            let lit = vertex.light_uv.iter().all(|n| (0.0..=1.0).contains(n));
            if !inside || !straight || !lit || !u.is_finite() || !v.is_finite() {
                return Err("has a corner in an impossible place".into());
            }
            vertices.push(vertex);
        }
        let indices = self.take(index_count)?.iter().copied();
        let indices: Vec<u32> = indices.map(u32::from_le_bytes).collect();
        let exists = |i: &u32| (*i as usize) < vertices.len();
        if !indices.len().is_multiple_of(3) || !indices.iter().all(exists) {
            return Err("has a triangle without corners".into());
        }
        // Many of them would need more memory than the file.
        if indices.is_empty() {
            return Err("has a part without triangles".into());
        }
        Ok(Part {
            mover,
            water,
            texture,
            page,
            areas,
            vertices,
            indices,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use assets::Cache;
    use std::fs;
    use std::path::{Path, PathBuf};

    const SETTINGS: Settings = Settings {
        quality: crate::Quality::Preview,
        threads: 1,
    };

    const ROOM: &str = "isotope-map 1
        ambient 10 10 10
        light at 0 0 3 radius 10
        spawn at 0 0 0
        box min -2 -2 -1 max 2 2 0 texture floor
        box min -1 -1 0 max 1 1 1 texture crate";

    /// Returns the level, and whether it was calculated.
    fn open(map: &str, folder: &Path) -> (Vec<u8>, bool) {
        open_with(map, &[Surface::default(); 2], folder)
    }

    fn open_with(map: &str, surfaces: &[Surface], folder: &Path) -> (Vec<u8>, bool) {
        let map = map_text::parse(map.as_bytes()).unwrap();
        // As a program does that starts again.
        let cache = Cache::open(folder).unwrap();
        let assets = Assets::new(vec![], Default::default(), Some(cache));
        let mut calculated = false;
        let level = light(&map, surfaces, SETTINGS, &assets, |_| {
            calculated = true;
            true
        });
        (level.unwrap().encode(), calculated)
    }

    fn files(folder: &Path) -> Vec<PathBuf> {
        let entries = fs::read_dir(folder).unwrap();
        entries.map(|entry| entry.unwrap().path()).collect()
    }

    #[test]
    fn a_draft_is_not_kept() {
        let folder = std::env::temp_dir().join(format!("isotope-draft-{}", std::process::id()));
        let assets = Assets::new(vec![], Default::default(), Cache::open(&folder).ok());
        let map = map_text::parse(ROOM.as_bytes()).unwrap();
        let settings = Settings {
            quality: Quality::Draft,
            ..SETTINGS
        };
        light(&map, &[], settings, &assets, |_| true).unwrap();
        let kept = files(&folder).len();
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(kept, 0);
    }

    #[test]
    fn the_light_of_a_map_is_calculated_only_once() {
        let folder = std::env::temp_dir().join(format!("isotope-light-{}", std::process::id()));
        let (level, calculated) = open(ROOM, &folder);
        assert!(calculated);
        let built = crate::build(&map_text::parse(ROOM.as_bytes()).unwrap(), &[], SETTINGS);
        assert!(level == built.unwrap().encode());
        assert!(open(ROOM, &folder) == (level.clone(), false));

        // What the light does not depend on.
        let same = ROOM.replace("spawn at 0", "spawn at 1") + "\nentity door # new";
        assert!(open(&same, &folder) == (level.clone(), false));
        let same = ROOM.to_owned() + "\nsaves 2";
        assert!(open(&same, &folder) == (level.clone(), false));
        let same = ROOM.replace("texture crate", "texture metal");
        assert!(open(&same, &folder) == (level.clone(), false));

        // What it does.
        let [file] = &files(&folder)[..] else {
            panic!("one map has one file");
        };
        for (old, new) in [
            ("ambient 10", "ambient 11"),
            ("light at 0", "light at 1"),
            ("radius 10", "radius 11"),
            ("radius 10", "radius 10 size 0.3"),
            ("radius 10", "radius 10 toward 0 0 0"),
            ("spawn at 0 0 0", "spawn at 0 0 0\nsky"),
            ("spawn at 0 0 0", "spawn at 0 0 0\nsun direction 1 1 -1"),
            ("max 1 1 1", "max 1 1 1.5"),
            ("texture crate", "texture crate fit"),
            ("texture crate", "texture floor"),
        ] {
            let (other, calculated) = open(&ROOM.replace(old, new), &folder);
            assert!(calculated && other != level, "{new}");
        }
        let glass = Surface {
            transparency: assets::Transparency::Blended,
            ..Surface::default()
        };
        let (other, calculated) = open_with(ROOM, &[Surface::default(), glass], &folder);
        assert!(calculated && other != level);

        // Shapes that move are another part, and light passes them.
        let door = ROOM.to_owned() + " entity door\nentity door name door";
        let (other, calculated) = open(&door, &folder);
        assert!(calculated && other != level);
        let parts = Level::decode(&other).unwrap().parts;
        assert!(parts.iter().any(|part| part.mover == Some(0)));

        // So is water, but a ladder changes nothing.
        let ladder = ROOM.to_owned() + "\nladder min 0 0 0 max 1 1 1 facing 0";
        assert!(open(&ladder, &folder) == (level.clone(), false));
        let pool = ROOM.to_owned() + "\nwater min -2 -2 0 max 2 2 0.5 texture floor";
        let (other, calculated) = open(&pool, &folder);
        assert!(calculated && other != level);
        let parts = Level::decode(&other).unwrap().parts;
        assert!(parts.iter().any(|part| part.water == Some(0)));

        // A damaged file is replaced.
        let good = fs::read(file).unwrap();
        for bad in [&good[..good.len() - 1], b"", &[&good[..], b"0"].concat()] {
            fs::write(file, bad).unwrap();
            assert!(open(ROOM, &folder) == (level.clone(), true));
            assert!(fs::read(file).unwrap() == good);
        }
        // So is a whole one that belongs to a map with more textures or movers.
        type Damage = fn(&mut Part);
        let damages: [Damage; 3] = [
            |part| part.texture = 2,
            |part| part.mover = Some(0),
            |part| part.water = Some(0),
        ];
        for damage in damages {
            let mut forged = Level::decode(&level).unwrap();
            damage(&mut forged.parts[0]);
            fs::remove_file(file).unwrap();
            let map = map_text::parse(ROOM.as_bytes()).unwrap();
            let assets = Assets::new(
                vec![],
                Default::default(),
                Some(Cache::open(&folder).unwrap()),
            );
            let source = source(&map, &[Surface::default(); 2], SETTINGS);
            let written = assets.derive(RECIPE, &source, |_| true, || Ok(forged));
            assert!(written.is_ok() && file.exists());
            assert!(open(ROOM, &folder) == (level.clone(), true));
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_round_shape_is_not_a_sharp_one() {
        let key = |end: &str| {
            let text = format!("{ROOM}\ncylinder min 2 0 0 max 3 1 1 texture crate {end}");
            let map = map_text::parse(text.as_bytes()).unwrap();
            source(&map, &[], SETTINGS)
        };
        assert!(key("smooth") == key("") && key("sharp") != key(""));
    }

    /// Or the light of all maps would be calculated again.
    #[test]
    fn a_map_without_models_is_described_as_ever() {
        let map = map_text::parse(ROOM.as_bytes()).unwrap();
        // FNV-1a, a simple checksum.
        let bytes = describe(&map, &[Surface::default(); 2]);
        let sum = bytes.iter().fold(0xcbf29ce484222325, |sum: u64, byte| {
            (sum ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
        });
        assert_eq!((bytes.len(), sum), (1608, 0x257a81ba8c6baed5), "{sum:#x}");
    }

    #[test]
    fn models_that_cast_shadows_are_described() {
        let describe = |change: &dyn Fn(&mut Map)| {
            let text = ROOM.to_owned() + "\nmodel a at 0 0 2\nmodel a at 1 0 2";
            let mut map = map_text::parse(text.as_bytes()).unwrap();
            let shape = std::sync::Arc::new(models::tests::ball(4));
            map.models[0].shape = Some(shape.clone());
            map.models[1].shape = Some(shape);
            change(&mut map);
            describe(&map, &[])
        };
        fn shape(map: &mut Map) -> &mut ModelShape {
            std::sync::Arc::make_mut(map.models[1].shape.as_mut().unwrap())
        }
        let usual = describe(&|_| ());
        let changes: [&dyn Fn(&mut Map); 7] = [
            &|map| map.models[0].position.x += 0.1,
            &|map| map.models[0].rotation = glam::Mat3::from_diagonal([1.0, -1.0, -1.0].into()),
            &|map| map.models[0].scale = 2.0,
            &|map| map.models[1].shape = None,
            &|map| map.models[1].mover = Some(0),
            &|map| shape(map).opaque[3][1].z += 0.1,
            &|map| map.models.clear(),
        ];
        for (i, change) in changes.into_iter().enumerate() {
            assert!(describe(change) != usual, "change {i}");
        }
        let same = |map: &mut Map| {
            map.models[0].name = "b".into();
            map.models[0].solid = map_api::Solid::None;
            map.models[0].line = None;
            map.models[0].plays = map_api::Plays::Nothing;
        };
        assert!(describe(&same) == usual);

        // Those that cast none are as if they weren't there.
        let none = describe(&|map| map.models.clear());
        let missing = |map: &mut Map| map.models.iter_mut().for_each(|m| m.shape = None);
        assert!(describe(&missing) == none);
        // A shape is there only once.
        let triangles = 32 * 9 * 4;
        assert!((triangles..2 * triangles).contains(&(usual.len() - none.len())));
    }

    #[test]
    fn progress_grows_and_can_be_ended() {
        let map = map_text::parse(ROOM.as_bytes()).unwrap();
        let mut shares = Vec::new();
        calculate(&map, &[], SETTINGS, |share| {
            shares.push(share);
            true
        })
        .unwrap();
        assert!(shares.is_sorted());
        assert!(shares.len() > 12 && shares[0] < 0.2);
        assert!((shares[shares.len() - 1] - 1.0).abs() < 1e-3);

        let mut calls = 0;
        let ended = calculate(&map, &[], SETTINGS, |_| {
            calls += 1;
            calls < 3
        });
        assert!(ended.is_err());
        assert_eq!(calls, 3);
    }

    #[test]
    fn impossible_levels_are_refused() {
        type Damage = fn(&mut Level);
        let level =
            || crate::build(&map_text::parse(ROOM.as_bytes()).unwrap(), &[], SETTINGS).unwrap();
        assert!(Level::decode(&level().encode()).is_ok());
        let damages: [Damage; 10] = [
            |level| level.parts[0].indices.clear(),
            |level| level.parts[0].page = 1,
            |level| level.parts[0].indices[4] = 1000,
            |level| level.parts[0].indices.truncate(4),
            |level| level.parts[0].vertices[0].position[2] = f32::NAN,
            |level| level.parts[0].vertices[0].position[0] = 1e30,
            |level| level.parts[0].vertices[0].uv[1] = f32::INFINITY,
            |level| level.parts[0].vertices[0].light_uv[1] = 1.5,
            |level| level.pages[0].truncate(5),
            |level| level.pages = vec![level.pages[0].clone(); MAX_PAGES + 1],
        ];
        for (i, damage) in damages.iter().enumerate() {
            let mut level = level();
            damage(&mut level);
            assert!(Level::decode(&level.encode()).is_err(), "damage {i}");
        }
        // Its air, which comes right before the pages.
        let level_bytes = level().encode();
        let mut air = Vec::new();
        level().air.encode(&mut air);
        let start = level_bytes.len() - level().pages.len() * PAGE_BYTES - air.len();
        let huge = u32::MAX.to_le_bytes();
        for (at, wrong) in [(0, huge), (12, f32::NAN.to_le_bytes()), (24, [0; 4])] {
            let mut bytes = level_bytes.clone();
            bytes[start + at..][..4].copy_from_slice(&wrong);
            assert!(Level::decode(&bytes).is_err(), "air at {at}");
        }
        for len in [0, 7, 8, 30] {
            assert!(Level::decode(&level().encode()[..len]).is_err());
        }
        // Its layers, here without any air.
        let with_patch = |[page, x, y, width, height]: [u32; 5]| {
            let mut level = level();
            level.air = Air::default();
            level.layers = vec![Layer {
                lamp: None,
                blocker: None,
                patches: vec![Patch {
                    page: page as usize,
                    x,
                    y,
                    width,
                    rgb: vec![9; (width * height * 3) as usize],
                }],
            }];
            level
        };
        // An empty layer of the air comes before the pages.
        let decode = |level: Level| {
            let mut bytes = level.encode();
            let pages = bytes.len() - level.pages.len() * PAGE_BYTES;
            bytes.splice(pages..pages, [0; 4]);
            Level::decode(&bytes)
        };
        let good = [0, PAGE_SIZE - 2, PAGE_SIZE - 3, 2, 3];
        assert!(decode(with_patch(good)).is_ok());
        for (i, wrong) in [(0, 1), (1, PAGE_SIZE - 1), (2, PAGE_SIZE), (2, u32::MAX)] {
            let mut place = good;
            place[i] = wrong;
            assert!(decode(with_patch(place)).is_err(), "{place:?}");
        }
        let mut many = with_patch(good);
        many.layers = vec![many.layers[0].clone(); MAX_LAYERS + 1];
        assert_eq!(decode(many).err().unwrap(), "has too many layers");
        let many = Rest(&[[0; 4], [0; 4], [255; 4]].concat()).layer(1, MAX_PATCHES);
        assert_eq!(many.err().unwrap(), "has too many patches");
        // A count that would need 100 GB.
        let mut huge = level().encode();
        let vertex_count = 8 + level().visibility.encode().len() + 16;
        huge[vertex_count..][..4].copy_from_slice(&[255; 4]);
        assert_eq!(Level::decode(&huge).err().unwrap(), "ends too early");
    }
}
