// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::importer::Importers;
use crate::source::{Source, Sources};
use crate::{Asset, Cache, Error, Mistake, Name, cache, engine_file};

/// Everything needed to load an asset, on any thread.
pub struct Loader {
    pub sources: Sources,
    pub importers: Importers,
    pub cache: Option<Cache>,
    /// Largest width and height of a picture.
    pub texture_size: u32,
}

impl Loader {
    /// Returns the asset and its engine file.
    pub fn load<T: Asset>(&self, name: &Name) -> Result<(T, Vec<u8>), Error> {
        let (mut asset, mut file): (T, _) = self.convert(name)?;
        if asset.limit(self.texture_size) {
            file = engine_file::write::<T>(&asset.encode());
        }
        Ok((asset, file))
    }

    /// As its importer made it, whatever the limits are, because the cache does
    /// not depend on them.
    fn convert<T: Asset>(&self, name: &Name) -> Result<(T, Vec<u8>), Error> {
        let file = self.sources.read(name, T::MAX_FILE_BYTES)?;
        if engine_file::is_engine_file(&file) {
            return Ok((engine_file::read(&file)?, file));
        }
        let importer = self
            .importers
            .find(T::KIND, name.ending())
            .ok_or_else(|| format!("this program can't make a {} from such a file", T::KIND))?;
        let recipe = (importer.name, importer.version);
        self.cached(
            name.as_str(),
            recipe,
            &file,
            |_| true,
            || {
                tracing::debug!(%name, importer = importer.name, "converting an asset");
                let encoded = (importer.import)(&file, &self.importers)?;
                Ok((T::decode(&encoded)?, encoded))
            },
        )
    }

    /// Returns the asset that a recipe makes from this source, and its engine
    /// file. Runs `make`, which returns what it made and that encoded, only if
    /// the cache has no `usable` one. `name` is for the log.
    pub fn cached<T: Asset>(
        &self,
        name: &str,
        recipe: (&str, u32),
        source: &[u8],
        usable: impl Fn(&T) -> bool,
        make: impl FnOnce() -> Result<(T, Vec<u8>), Mistake>,
    ) -> Result<(T, Vec<u8>), Error> {
        let cache = self.cache.as_ref();
        let cache = cache.map(|cache| (cache, cache::key::<T>(recipe, source)));
        if let Some((cache, key)) = &cache {
            match cache.read(key, T::MAX_FILE_BYTES) {
                Ok(kept) => match engine_file::read(&kept) {
                    Ok(asset) if usable(&asset) => return Ok((asset, kept)),
                    _ => tracing::warn!(name, "a converted asset is damaged; making it again"),
                },
                Err(Error::Missing) => {}
                Err(error) => {
                    tracing::warn!(name, %error, "a converted asset can't be read; making it again");
                }
            }
        }
        let (asset, encoded) = make()?;
        let made = engine_file::write::<T>(&encoded);
        if let Some((cache, key)) = &cache {
            cache.write(key, &made);
        }
        Ok((asset, made))
    }
}
