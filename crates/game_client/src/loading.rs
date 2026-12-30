// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Prepares a map on a thread of its own. Meanwhile frames go on, and with them
//! the connection, because a server drops a client that stays silent.

use assets::{Asset, Assets, Error, Material, Model, Texture};
use content::Found;
use map_api::{Brush, Map, Volume};
use map_build::{Level, Quality, Settings};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::thread::JoinHandle;

/// For all textures of a map together. A stranger's project could otherwise use
/// up the memory with small files that hold large pictures.
pub const MAX_TEXTURE_BYTES: usize = 512 * 1024 * 1024;
pub const TOO_MANY_TEXTURES: &str = "the textures of the map need more than 512 MiB of memory";
/// The part of the progress that the textures take. The light takes the rest.
const TEXTURE_SHARE: f32 = 0.2;

/// What other players look like, if the project has it.
const PLAYER_MODEL: &str = "models/player.glb";

/// Everything about a map that takes long to make, ready for a renderer.
pub struct Contents {
    /// In the order of `Map::textures`.
    pub(crate) surfaces: Vec<Surface>,
    pub level: Level,
    /// The color of the sky, as a screen shows it.
    pub(crate) sky: [f32; 3],
    /// The shapes that hide what is behind them.
    pub(crate) solid: Vec<Brush>,
    pub(crate) volumes: Vec<Volume>,
    pub(crate) player: Option<Arc<Model>>,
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
        mut on_progress: impl FnMut(f32) -> bool,
    ) -> Result<Self, String> {
        let mut surfaces = Vec::new();
        let mut bytes = 0;
        for name in &map.textures {
            let material = content::material(assets, name);
            let texture = content::texture(assets, material.get());
            bytes += texture.get().rgba.len();
            if bytes > MAX_TEXTURE_BYTES {
                return Err(TOO_MANY_TEXTURES.into());
            }
            surfaces.push(Surface { material, texture });
            let share = surfaces.len() as f32 / map.textures.len() as f32;
            if !on_progress(share * TEXTURE_SHARE) {
                return Err("the map is no longer needed".into());
            }
        }
        let looks = surfaces.iter();
        let looks = looks.map(|s| map_build::Surface::new(s.material.get(), s.texture.get()));
        let looks: Vec<_> = looks.collect();
        let see_through: Vec<bool> = looks.iter().map(|look| look.is_see_through()).collect();
        let level = map_build::light(map, &looks, settings, assets, |share| {
            on_progress(TEXTURE_SHARE + share * (1.0 - TEXTURE_SHARE))
        });
        let solid = map.brushes.iter();
        let solid = solid.filter(|brush| map_visibility::hides(brush, &see_through));
        Ok(Self {
            solid: solid.cloned().collect(),
            volumes: map.volumes.clone(),
            surfaces,
            player: player_model(assets),
            sky: map.sky.to_array().map(|light| light.sqrt().min(1.0)),
            level: level.map_err(|error| error.to_string())?,
        })
    }

    /// The files of materials and textures that have a problem, and what it is.
    /// No file comes twice.
    pub fn problems(&self) -> Vec<(&str, Error)> {
        let mut problems: Vec<(&str, Error)> = Vec::new();
        for surface in &self.surfaces {
            let both = [surface.material.problem(), surface.texture.problem()];
            for (file, error) in both.into_iter().flatten() {
                if problems.iter().all(|(other, _)| *other != file) {
                    problems.push((file, error));
                }
            }
        }
        problems
    }
}

/// `None` if there is none, or if it can't be loaded, which the log then says.
fn player_model(assets: &Assets) -> Option<Arc<Model>> {
    if assets.read(PLAYER_MODEL, Model::MAX_FILE_BYTES) == Err(Error::Missing) {
        return None;
    }
    let file = assets.load::<Model>(PLAYER_MODEL);
    let model = file.get();
    // Without a warning, a problem means that this is only the placeholder.
    let is_usable = file.problem().is_none() || model.warning().is_some();
    is_usable.then_some(model)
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
        let work = move || Contents::load(&map, &assets, settings, on_progress);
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
