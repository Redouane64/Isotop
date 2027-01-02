// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Prepares a map on a thread of its own. Meanwhile frames go on, and with them
//! the connection, because a server drops a client that stays silent.

use crate::pictures::Room;
use crate::props::Props;
use crate::sky::Backdrop;
use assets::{Assets, Error, Live, Material, Name, Texture, Transparency};
use content::Found;
use hitboxes::Player;
use map_api::{Brush, Map, Volume};
use map_build::{Level, Lit, Quality, Settings};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::thread::JoinHandle;

/// For all textures of a map together, also after files have changed. A stranger's project could otherwise use
/// up the memory with small files that hold large pictures.
pub const MAX_TEXTURE_BYTES: usize = 512 * 1024 * 1024;
pub const TOO_MANY_TEXTURES: &str = "the textures of the map need more than 512 MiB of memory";
const NOT_NEEDED: &str = "the map is no longer needed";
/// The part of the progress that the textures and models take. The light takes the rest.
const TEXTURE_SHARE: f32 = 0.2;

/// Everything about a map that takes long to make, ready for a renderer.
pub struct Contents {
    /// In the order of `Map::textures`.
    pub(crate) surfaces: Vec<Surface>,
    /// Extra clamped pictures used by `Map::sprites` and `Map::marks`.
    pub(crate) extra_surfaces: Vec<(String, Surface)>,
    pub(crate) sprites: Vec<map_api::Sprite>,
    pub(crate) marks: Vec<map_api::Mark>,
    pub level: Level,
    pub(crate) props: Props,
    pub(crate) sky: Option<Backdrop>,
    /// The shapes that hide what is behind them.
    pub(crate) solid: Vec<Brush>,
    /// For each of `Map::movers`, its shapes that block light.
    pub(crate) shadows: Vec<Vec<Brush>>,
    /// For each of `Map::movers`, its position in `Map::switched` if it is a lamp.
    pub(crate) lamps: Vec<Option<usize>>,
    pub(crate) volumes: Vec<Volume>,
    pub(crate) player: Live<Player>,
    /// What the textures of all these need.
    pub(crate) room: Room,
}

pub(crate) struct Surface {
    pub material: Found<Material>,
    pub texture: Found<Texture>,
}

impl Contents {
    /// Reports the finished share, up to 1, and gives up if `on_progress`
    /// returns false.
    pub fn load(
        map: &Map,
        assets: &Assets,
        settings: Settings,
        on_progress: impl FnMut(f32) -> bool,
    ) -> Result<Self, String> {
        Self::load_with(map, assets, on_progress, |looks, on_progress| {
            let level = map_build::light(map, looks, settings, assets, on_progress);
            level.map_err(|error| error.to_string())
        })
    }

    /// Nearly the same in much less time, from the light before some lights moved.
    /// Fails if anything else is different, too.
    pub fn relight(
        map: &Map,
        assets: &Assets,
        before: &Lit,
        threads: usize,
        on_progress: impl FnMut(f32) -> bool,
    ) -> Result<Self, String> {
        Self::load_with(map, assets, on_progress, |looks, on_progress| {
            let level = before.relight(map, looks, threads, on_progress);
            level.map_err(String::from)
        })
    }

    /// What `relight` needs later. `map` and `quality` are those that were loaded.
    pub fn lit(&self, map: &Map, quality: Quality) -> Lit {
        Lit::new(map, &looks(&self.surfaces), quality, &self.level)
    }

    /// The file with the light, for an exported game. `map` and `settings` are those that
    /// were loaded.
    pub fn light_file(&self, map: &Map, settings: Settings) -> (Name, Vec<u8>) {
        map_build::light_file(map, &looks(&self.surfaces), settings, &self.level)
    }

    fn load_with(
        map: &Map,
        assets: &Assets,
        mut on_progress: impl FnMut(f32) -> bool,
        light: impl FnOnce(&[map_build::Surface], &mut dyn FnMut(f32) -> bool) -> Result<Level, String>,
    ) -> Result<Self, String> {
        let mut surfaces = Vec::new();
        let mut props = Props::new(map);
        let files = (map.textures.len() + props.files()) as f32;
        let mut on_loaded = |count: usize| match on_progress(count as f32 / files * TEXTURE_SHARE) {
            true => Ok(()),
            false => Err(NOT_NEEDED),
        };
        let mut room = Room::new();
        for name in &map.textures {
            let material = content::material(assets, name);
            let texture = content::texture(assets, material.get());
            let others = surfaces.iter().map(|other: &Surface| other.texture.get());
            room.take_picture(texture.get(), others)?;
            surfaces.push(Surface { material, texture });
            on_loaded(surfaces.len())?;
        }
        while let Some(more) = props.load_next(assets) {
            room.take(more)?;
            on_loaded(surfaces.len() + props.loaded())?;
        }
        let mut extra_surfaces: Vec<(String, Surface)> = Vec::new();
        let extra_names = map
            .sprites
            .iter()
            .map(|s| s.texture.as_str())
            .chain(map.marks.iter().map(|m| m.texture.as_str()));
        for name in extra_names {
            if extra_surfaces.iter().any(|(other, _)| other == name) {
                continue;
            }
            let material = content::material(assets, name);
            let texture = content::texture(assets, material.get());
            let others = surfaces
                .iter()
                .map(|other: &Surface| other.texture.get())
                .chain(extra_surfaces.iter().map(|(_, other)| other.texture.get()));
            room.take_picture(texture.get(), others)?;
            extra_surfaces.push((name.into(), Surface { material, texture }));
        }
        let sky = Backdrop::for_map(map, assets);
        room.take(sky.as_ref().map_or(0, Backdrop::bytes))?;
        let looks = looks(&surfaces);
        let see_through: Vec<bool> = looks.iter().map(|look| look.is_see_through()).collect();
        let level = light(&looks, &mut |share| {
            on_progress(TEXTURE_SHARE + share * (1.0 - TEXTURE_SHARE))
        })?;
        let solid = map.brushes.iter();
        let solid = solid.filter(|brush| map_visibility::hides(brush, &see_through));
        let shadows = map.movers.iter().map(|mover| {
            let shapes = mover.shadows.iter();
            shapes.map(|&shape| mover.brushes[shape].clone()).collect()
        });
        let switched = map.switched();
        let lamps = map.movers.iter();
        let lamps = lamps.map(|mover| switched.binary_search(&mover.entity).ok());
        Ok(Self {
            solid: solid.cloned().collect(),
            shadows: shadows.collect(),
            lamps: lamps.collect(),
            volumes: map.volumes.clone(),
            surfaces,
            extra_surfaces,
            sprites: map.sprites.clone(),
            marks: map.marks.clone(),
            props,
            player: Player::follow(assets),
            sky,
            level,
            room,
        })
    }

    /// For each of the map's textures, whether anything behind it can be seen.
    pub fn see_through(&self) -> Vec<bool> {
        let materials = self.surfaces.iter().map(|surface| surface.material.get());
        let see_through = materials.map(|m| m.transparency != Transparency::None);
        see_through.collect()
    }

    /// How many triangles each of `Map::models` has. The list ends early if the map uses
    /// too many files, because the game leaves out the others.
    pub fn model_triangles(&self) -> Vec<usize> {
        self.props.triangles().collect()
    }

    /// The files of materials, textures and models that have a problem, and what it is.
    /// No file comes twice.
    pub fn problems(&self) -> Vec<(&str, Error)> {
        let mut problems: Vec<(&str, Error)> = Vec::new();
        let extra = self.extra_surfaces.iter().map(|(_, surface)| surface);
        let sky = self.sky.iter().flat_map(|sky| &sky.panorama);
        for surface in self.surfaces.iter().chain(extra).chain(sky) {
            let both = [surface.material.problem(), surface.texture.problem()];
            for (file, error) in both.into_iter().flatten() {
                if problems.iter().all(|(other, _)| *other != file) {
                    problems.push((file, error));
                }
            }
        }
        problems.extend(self.props.problems());
        problems
    }
}

fn looks(surfaces: &[Surface]) -> Vec<map_build::Surface> {
    let looks = surfaces.iter();
    let looks = looks.map(|s| map_build::Surface::new(s.material.get(), s.texture.get()));
    looks.collect()
}

/// A map that is being prepared. The work stops soon after this is dropped.
pub(crate) struct Loading {
    thread: JoinHandle<Result<Contents, String>>,
    /// The finished share, as the bits of an `f32`.
    progress: Arc<AtomicU32>,
    /// What `new_percent` returned last.
    percent: Option<u32>,
}

impl Loading {
    pub fn start(map: Arc<Map>, assets: Arc<Assets>) -> std::io::Result<Self> {
        let progress = Arc::new(AtomicU32::new(0));
        let shown = Arc::downgrade(&progress);
        let on_progress = move |share: f32| {
            let shown = shown.upgrade();
            shown.map(|p| p.store(share.to_bits(), Relaxed)).is_some()
        };
        let settings = Settings::in_background(Quality::Full);
        let work = move || {
            let mut contents = Contents::load(&map, &assets, settings, on_progress)?;
            contents.level = contents.level.without_unseen();
            Ok(contents)
        };
        let thread = std::thread::Builder::new().name("loading".into());
        Ok(Self {
            thread: thread.spawn(work)?,
            progress,
            percent: None,
        })
    }

    pub fn progress(&self) -> f32 {
        f32::from_bits(self.progress.load(Relaxed))
    }

    /// The progress in percent, when it has changed since the last call.
    pub fn new_percent(&mut self) -> Option<u32> {
        let percent = Some((self.progress() * 100.0) as u32);
        (self.percent != percent).then(|| self.percent = percent)?;
        percent
    }

    pub fn is_finished(&self) -> bool {
        self.thread.is_finished()
    }

    /// Waits until it is finished.
    pub fn finish(self) -> Result<Contents, String> {
        let result = self.thread.join();
        result.unwrap_or_else(|_| Err("preparing the map failed".into()))
    }
}
